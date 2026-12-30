//! Where shards and status files go: a Hugging Face dataset (its HTTP API: tree listing, preupload, Git LFS batch
//! upload, commit), or a local folder for a dry run (the files plus a commit plan, nothing sent anywhere).
//!
//! The token comes only from the environment (HF_TOKEN). It is never printed, logged, written to a file, put in a
//! program's arguments or in a URL: requests go through `curl` with their whole configuration (URL, headers,
//! bodies) on its standard input (`curl -q --config -`), the token is sent only to the dataset's own endpoint
//! (never to the storage URLs the LFS batch hands back), and every error text is redacted before it leaves here.
//! HF_ENDPOINT overrides https://huggingface.co (the tests' mock server).

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// A file in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub path: String,
    pub size: u64,
}

/// Why records or a status did not get to their place, each with its text. The text is for this machine alone (it can hold its paths);
/// what the status file, which is uploaded, says of it is [`StoreError::code`].
#[derive(Clone, Debug, PartialEq)]
pub enum StoreError {
    /// The server answered with this HTTP status.
    Http(u16, String),
    /// A shard that our own check refuses, before anything of it is sent.
    Refused(String),
    Other(String),
}

impl StoreError {
    /// The step and, from a server, its HTTP status ("upload-http-503").
    pub fn code(&self, step: &str) -> String {
        match self {
            StoreError::Http(status, _) => format!("{step}-http-{status}"),
            StoreError::Refused(_) => format!("{step}-refused"),
            StoreError::Other(_) => format!("{step}-failed"),
        }
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (StoreError::Http(_, e) | StoreError::Refused(e) | StoreError::Other(e)) = self;
        f.write_str(e)
    }
}

impl From<String> for StoreError {
    fn from(e: String) -> StoreError {
        StoreError::Other(e)
    }
}

impl From<&str> for StoreError {
    fn from(e: &str) -> StoreError {
        StoreError::Other(e.into())
    }
}

impl From<StoreError> for String {
    fn from(e: StoreError) -> String {
        let (StoreError::Http(_, e) | StoreError::Refused(e) | StoreError::Other(e)) = e;
        e
    }
}

/// A place records go.
pub trait Store {
    /// Every file under `prefix` (a folder path, no trailing slash), recursively; none when it does not exist.
    fn list(&self, prefix: &str) -> Result<Vec<RemoteFile>, StoreError>;
    /// One commit: each (path in the store, local file).
    fn commit(&self, files: &[(String, PathBuf)], message: &str) -> Result<(), StoreError>;
    /// Downloads the file at `path` into `dest`.
    fn fetch(&self, path: &str, dest: &Path) -> Result<(), StoreError>;
    /// What it is, for logs.
    fn describe(&self) -> String;
    /// Whether records marked private may go there: a folder of this machine, never a dataset others can read.
    fn keeps_private(&self) -> bool {
        false
    }
}

/// Refuses shards whose header does not say that anyone may read them (the last gate before a file leaves the machine).
fn only_public(files: &[(String, PathBuf)]) -> Result<(), String> {
    for (path, local) in files.iter().filter(|f| f.0.starts_with("data/")) {
        let h = super::shard::read_header(local)?.ok_or_else(|| format!("{path}: a shard without a header does not leave this machine"))?;
        if h["tags"]["visibility"].as_str() != Some("public") {
            return Err(format!("{path}: its header does not say public (visibility {}): it does not leave this machine", h["tags"]["visibility"]));
        }
    }
    Ok(())
}

/// A path the stores accept: letters, digits, `-`, `_`, `.`, `/`, no `..`, no leading slash.
pub fn safe_path(p: &str) -> Result<(), String> {
    let ok = !p.is_empty() && !p.starts_with('/') && !p.contains("..") && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
    if ok {
        Ok(())
    } else {
        Err(format!("path {p:?}: only letters, digits, - _ . / and no .."))
    }
}

/// SHA-256 (hex) and size of a file, streamed.
pub fn file_sha256(path: &Path) -> Result<(String, u64), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let k = f.read(&mut buf).map_err(|e| e.to_string())?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        size += k as u64;
    }
    Ok((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), size))
}

// ---------------------------------------------------------------------------------------------------------------
// Dry run

/// A local folder standing in for the dataset: commits copy the files in and append to `.plan/commits.jsonl`.
pub struct DryRunStore {
    pub root: PathBuf,
}

impl Store for DryRunStore {
    fn list(&self, prefix: &str) -> Result<Vec<RemoteFile>, StoreError> {
        safe_path(prefix)?;
        let mut out = Vec::new();
        let mut stack = vec![self.root.join(prefix)];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(rel) = p.strip_prefix(&self.root) {
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    if !rel.starts_with(".plan/") {
                        out.push(RemoteFile { path: rel, size: e.metadata().map(|m| m.len()).unwrap_or(0) });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn commit(&self, files: &[(String, PathBuf)], message: &str) -> Result<(), StoreError> {
        let mut plan = Vec::new();
        for (path, local) in files {
            safe_path(path)?;
            let (sha, size) = file_sha256(local)?;
            let dst = self.root.join(path);
            std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| format!("{}: {e}", dst.display()))?;
            // Whole under its name or not there: a shard's name alone says what is done.
            let part = dst.with_extension("part");
            std::fs::copy(local, &part).map_err(|e| format!("{}: {e}", part.display()))?;
            theta_runtime::files::replace(&part, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            plan.push(serde_json::json!({"path": path, "size": size, "sha256": sha}));
        }
        std::fs::create_dir_all(self.root.join(".plan")).map_err(|e| e.to_string())?;
        let line = serde_json::json!({"message": message, "files": plan});
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join(".plan/commits.jsonl")).map_err(|e| e.to_string())?;
        Ok(writeln!(f, "{line}").map_err(|e| e.to_string())?)
    }

    fn fetch(&self, path: &str, dest: &Path) -> Result<(), StoreError> {
        safe_path(path)?;
        Ok(std::fs::copy(self.root.join(path), dest).map(|_| ()).map_err(|e| format!("{path}: {e}"))?)
    }

    fn describe(&self) -> String {
        format!("dry run into {}", self.root.display())
    }

    fn keeps_private(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Hugging Face

/// The token, from HF_TOKEN only. Its Debug and Display never show it.
pub struct HfToken(String);

impl std::fmt::Debug for HfToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HfToken([redacted])")
    }
}

impl HfToken {
    pub fn from_env() -> Result<HfToken, String> {
        let t = std::env::var("HF_TOKEN").map_err(|_| "HF_TOKEN is not set (the dataset token comes from the environment only)".to_string())?;
        HfToken::new(t.trim().to_string())
    }

    pub fn new(t: String) -> Result<HfToken, String> {
        if t.is_empty() {
            return Err("HF_TOKEN is empty (on Runpod: the pod env must be HF_TOKEN={{ RUNPOD_SECRET_<name> }} and the secret must exist)".into());
        }
        if t.contains("RUNPOD_SECRET") || t.contains("{{") {
            return Err("HF_TOKEN is still the unexpanded Runpod placeholder: no Runpod Secret of that name (check the secret name)".into());
        }
        // Hugging Face tokens are letters, digits and _ (hf_...): anything else could break the curl config.
        if t.len() < 8 || t.len() > 512 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err("HF_TOKEN does not look like a Hugging Face token (letters, digits, _ and -; 8-512 characters)".into());
        }
        Ok(HfToken(t))
    }

    /// `text` with every copy of the token replaced.
    pub fn redact(&self, text: &str) -> String {
        text.replace(&self.0, "[redacted]")
    }
}

/// A Hugging Face dataset over its HTTP API.
pub struct HubStore {
    /// e.g. https://huggingface.co (no trailing slash).
    pub endpoint: String,
    /// owner/name.
    pub repo: String,
    token: HfToken,
    /// Seconds before the n-th retry (tests: zeros).
    pub backoff: Vec<u64>,
    /// Requests and bodies are staged here (removed after each request).
    pub scratch: PathBuf,
}

/// A request body.
enum Body<'a> {
    None,
    Bytes(&'a [u8]),
    /// POST the file's bytes.
    File(&'a Path),
    /// PUT the file (streamed).
    Upload(&'a Path),
    /// A GET that follows redirects (downloads).
    Follow,
}

struct Response {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

impl Response {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> Option<String> {
        // The last block of headers (after redirects / 100 Continue).
        let block = self.headers.split("\r\n\r\n").filter(|b| !b.trim().is_empty()).last().unwrap_or("");
        block.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }
}

/// `s` as a quoted curl config value.
fn quote(s: &str) -> Result<String, String> {
    if s.contains('\n') || s.contains('\r') {
        return Err("a newline in a request value".into());
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

impl HubStore {
    /// HF_DATASET (owner/name), HF_ENDPOINT (default https://huggingface.co) and HF_TOKEN from the environment.
    pub fn from_env(scratch: PathBuf) -> Result<HubStore, String> {
        let repo = std::env::var("HF_DATASET").map_err(|_| "HF_DATASET is not set (owner/name of the dataset)".to_string())?;
        let endpoint = std::env::var("HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into());
        HubStore::new(endpoint, repo, HfToken::from_env()?, scratch)
    }

    pub fn new(endpoint: String, repo: String, token: HfToken, scratch: PathBuf) -> Result<HubStore, String> {
        let endpoint = endpoint.trim_end_matches('/').to_string();
        if !(endpoint.starts_with("https://") || endpoint.starts_with("http://127.0.0.1:") || endpoint.starts_with("http://localhost:")) {
            return Err(format!("HF_ENDPOINT {endpoint:?}: https, or http on this machine (tests)"));
        }
        let parts: Vec<&str> = repo.split('/').collect();
        if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || safe_path(p).is_err() || p.contains('.') && p.starts_with('.')) {
            return Err(format!("HF_DATASET {repo:?}: owner/name"));
        }
        std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
        Ok(HubStore { endpoint, repo, token, backoff: vec![2, 8, 30, 120], scratch })
    }

    /// Does this URL go to the dataset's own endpoint (the only place the token is sent)?
    fn ours(&self, url: &str) -> bool {
        url.strip_prefix(&self.endpoint).is_some_and(|rest| rest.starts_with('/'))
    }

    /// The curl configuration of one request (what goes on curl's standard input).
    fn config(&self, method: &str, url: &str, headers: &[(&str, String)], body: &Body, out: &Path, hdr: &Path) -> Result<String, String> {
        let mut c = String::new();
        if let Body::Follow = body {
            // Downloads follow the hub's redirect to its storage; curl never sends a custom Authorization header to
            // another host on a redirect (no location-trusted).
            c += "location\nmax-redirs = 5\n";
        }
        c += &format!("url = {}\nrequest = {}\n", quote(url)?, quote(method)?);
        c += "silent\nshow-error\nmax-time = 3600\nconnect-timeout = 30\n";
        c += "header = \"Expect:\"\nheader = \"User-Agent: theta-datagen\"\n";
        if self.ours(url) {
            c += &format!("header = {}\n", quote(&format!("Authorization: Bearer {}", self.token.0))?);
        }
        for (k, v) in headers {
            c += &format!("header = {}\n", quote(&format!("{k}: {v}"))?);
        }
        match body {
            Body::None | Body::Follow => {}
            Body::Bytes(_) | Body::File(_) => {}
            Body::Upload(p) => c += &format!("upload-file = {}\n", quote(&p.to_string_lossy())?),
        }
        if let Body::File(p) = body {
            c += &format!("data-binary = {}\n", quote(&format!("@{}", p.to_string_lossy()))?);
        }
        c += &format!("output = {}\ndump-header = {}\nwrite-out = \"%{{http_code}}\"\n", quote(&out.to_string_lossy())?, quote(&hdr.to_string_lossy())?);
        Ok(c)
    }

    /// One request, retried on network errors, 429 and 5xx.
    fn request(&self, method: &str, url: &str, headers: &[(&str, String)], body: Body) -> Result<Response, String> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = format!("{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let out = self.scratch.join(format!("body-{id}"));
        let hdr = self.scratch.join(format!("headers-{id}"));
        let staged = self.scratch.join(format!("send-{id}"));
        let body = match body {
            Body::Bytes(b) => {
                std::fs::write(&staged, b).map_err(|e| e.to_string())?;
                Body::File(&staged)
            }
            b => b,
        };
        let config = self.config(method, url, headers, &body, &out, &hdr)?;
        let mut attempt = 0;
        let result = loop {
            let r = self.run_curl(&config, &out, &hdr);
            let retry = match &r {
                Ok(resp) => resp.status == 429 || resp.status >= 500,
                Err(_) => true,
            };
            if !retry || attempt >= self.backoff.len() {
                break r;
            }
            let what = match &r {
                Ok(resp) => format!("HTTP {}", resp.status),
                Err(e) => e.clone(),
            };
            eprintln!("datagen: {method} {}: {what}; retrying in {} s", self.public_url(url), self.backoff[attempt]);
            std::thread::sleep(std::time::Duration::from_secs(self.backoff[attempt]));
            attempt += 1;
        };
        for p in [&out, &hdr, &staged] {
            std::fs::remove_file(p).ok();
        }
        result.map_err(|e| self.token.redact(&e))
    }

    /// The URL without its query (storage URLs carry signatures; never logged).
    fn public_url(&self, url: &str) -> String {
        url.split('?').next().unwrap_or("").to_string()
    }

    fn run_curl(&self, config: &str, out: &Path, hdr: &Path) -> Result<Response, String> {
        let mut child = std::process::Command::new("curl")
            .args(["-q", "--config", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("curl: {e}"))?;
        child.stdin.take().unwrap().write_all(config.as_bytes()).map_err(|e| format!("curl stdin: {e}"))?;
        let o = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
        let code = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !o.status.success() {
            return Err(format!("curl failed ({}): {}", o.status, self.token.redact(String::from_utf8_lossy(&o.stderr).trim())));
        }
        let status: u16 = code.parse().map_err(|_| format!("curl gave no status ({code:?})"))?;
        let body = std::fs::read(out).unwrap_or_default();
        let headers = std::fs::read_to_string(hdr).unwrap_or_default();
        Ok(Response { status, headers, body })
    }

    fn api(&self, what: &str) -> String {
        format!("{}/api/datasets/{}/{what}", self.endpoint, self.repo)
    }

    fn json_ok(&self, r: Response, what: &str) -> Result<serde_json::Value, StoreError> {
        if !(200..300).contains(&r.status) {
            // Redacted before it is cut, by characters: no half of the token, and no cut inside a character.
            let t: String = self.token.redact(&r.text()).chars().take(500).collect();
            return Err(StoreError::Http(r.status, format!("{what}: HTTP {}: {t}", r.status)));
        }
        serde_json::from_slice(&r.body).map_err(|e| format!("{what}: {e}").into())
    }

    fn upload_lfs(&self, objects: &[(String, PathBuf, String, u64)]) -> Result<(), StoreError> {
        let req = serde_json::json!({
            "operation": "upload", "transfers": ["basic", "multipart"], "hash_algo": "sha256", "ref": {"name": "refs/heads/main"},
            "objects": objects.iter().map(|(_, _, oid, size)| serde_json::json!({"oid": oid, "size": size})).collect::<Vec<_>>(),
        });
        let url = format!("{}/datasets/{}.git/info/lfs/objects/batch", self.endpoint, self.repo);
        let lfs = "application/vnd.git-lfs+json".to_string();
        let r = self.request("POST", &url, &[("Accept", lfs.clone()), ("Content-Type", lfs)], Body::Bytes(req.to_string().as_bytes()))?;
        let v = self.json_ok(r, "LFS batch")?;
        let transfer = v.get("transfer").and_then(|t| t.as_str()).unwrap_or("basic").to_string();
        for o in v.get("objects").and_then(|o| o.as_array()).ok_or("LFS batch: no objects")? {
            let oid = o.get("oid").and_then(|x| x.as_str()).unwrap_or("");
            let (_, local, _, size) = objects.iter().find(|x| x.2 == oid).ok_or("LFS batch: an object we did not send")?;
            if let Some(e) = o.get("error") {
                return Err(self.token.redact(&format!("LFS batch: {oid}: {e}")).into());
            }
            let Some(actions) = o.get("actions") else { continue }; // already stored
            if let Some(up) = actions.get("upload") {
                let href = up.get("href").and_then(|x| x.as_str()).ok_or("LFS upload without href")?;
                let header = up.get("header").and_then(|h| h.as_object()).cloned().unwrap_or_default();
                if header.contains_key("chunk_size") || transfer == "multipart" {
                    self.upload_multipart(href, &header, local, oid, *size)?;
                } else {
                    let hs: Vec<(&str, String)> = header.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?.to_string()))).collect();
                    let r = self.request("PUT", href, &hs, Body::Upload(local))?;
                    if !(200..300).contains(&r.status) {
                        return Err(StoreError::Http(r.status, format!("LFS upload {oid}: HTTP {}", r.status)));
                    }
                }
            }
            if let Some(verify) = actions.get("verify") {
                let href = verify.get("href").and_then(|x| x.as_str()).ok_or("LFS verify without href")?;
                let mut hs: Vec<(&str, String)> = verify.get("header").and_then(|h| h.as_object()).map(|h| h.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
                hs.push(("Content-Type", "application/vnd.git-lfs+json".into()));
                let body = serde_json::json!({"oid": oid, "size": size}).to_string();
                let r = self.request("POST", href, &hs, Body::Bytes(body.as_bytes()))?;
                if !(200..300).contains(&r.status) {
                    return Err(StoreError::Http(r.status, self.token.redact(&format!("LFS verify {oid}: HTTP {}: {}", r.status, r.text()))));
                }
            }
        }
        Ok(())
    }

    /// Hugging Face's multipart LFS upload: PUT each chunk to its numbered URL, then POST the parts' ETags.
    fn upload_multipart(&self, completion: &str, header: &serde_json::Map<String, serde_json::Value>, local: &Path, oid: &str, size: u64) -> Result<(), StoreError> {
        let chunk: u64 = header.get("chunk_size").and_then(|c| c.as_str().and_then(|s| s.parse().ok()).or(c.as_u64())).ok_or("multipart upload without chunk_size")?;
        let mut parts: Vec<(u64, &str)> = header.iter().filter_map(|(k, v)| Some((k.parse::<u64>().ok()?, v.as_str()?))).collect();
        parts.sort();
        if chunk == 0 || parts.len() as u64 != size.div_ceil(chunk) {
            return Err(format!("multipart upload: {} part URLs for {size} bytes in chunks of {chunk}", parts.len()).into());
        }
        let mut f = std::fs::File::open(local).map_err(|e| e.to_string())?;
        let mut etags = Vec::new();
        for (i, (number, url)) in parts.iter().enumerate() {
            let len = chunk.min(size - i as u64 * chunk);
            let mut buf = vec![0u8; len as usize];
            f.read_exact(&mut buf).map_err(|e| e.to_string())?;
            let part = self.scratch.join(format!("part-{}-{number}", std::process::id()));
            std::fs::write(&part, &buf).map_err(|e| e.to_string())?;
            let r = self.request("PUT", url, &[], Body::Upload(&part));
            std::fs::remove_file(&part).ok();
            let r = r?;
            if !(200..300).contains(&r.status) {
                return Err(StoreError::Http(r.status, format!("multipart part {number}: HTTP {}", r.status)));
            }
            etags.push(serde_json::json!({"partNumber": number, "etag": r.header("etag").ok_or("multipart part without an ETag")?}));
        }
        let body = serde_json::json!({"oid": oid, "parts": etags}).to_string();
        let lfs = "application/vnd.git-lfs+json".to_string();
        let r = self.request("POST", completion, &[("Accept", lfs.clone()), ("Content-Type", lfs)], Body::Bytes(body.as_bytes()))?;
        if !(200..300).contains(&r.status) {
            return Err(StoreError::Http(r.status, format!("multipart completion: HTTP {}", r.status)));
        }
        Ok(())
    }
}

impl Store for HubStore {
    fn list(&self, prefix: &str) -> Result<Vec<RemoteFile>, StoreError> {
        safe_path(prefix)?;
        let mut url = self.api(&format!("tree/main/{prefix}?recursive=true&expand=false"));
        let mut out = Vec::new();
        loop {
            let r = self.request("GET", &url, &[], Body::None)?;
            if r.status == 404 {
                return Ok(out);
            }
            let next = r.header("link").and_then(|l| l.split(',').find(|p| p.contains("rel=\"next\"")).and_then(|p| Some(p.split_once('<')?.1.split_once('>')?.0.to_string())));
            let v = self.json_ok(r, "list")?;
            for e in v.as_array().ok_or("list: not a list")? {
                if e.get("type").and_then(|t| t.as_str()) == Some("file") {
                    let path = e.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                    out.push(RemoteFile { path, size: e.get("size").and_then(|s| s.as_u64()).unwrap_or(0) });
                }
            }
            match next {
                Some(n) if self.ours(&n) => url = n,
                Some(_) => return Err("list: the next page is on another host".into()),
                None => return Ok(out),
            }
        }
    }

    fn commit(&self, files: &[(String, PathBuf)], message: &str) -> Result<(), StoreError> {
        only_public(files)?;
        let mut meta = Vec::new();
        for (path, local) in files {
            safe_path(path)?;
            let (sha, size) = file_sha256(local)?;
            let mut sample = vec![0u8; 512.min(size as usize)];
            std::fs::File::open(local).and_then(|mut f| f.read_exact(&mut sample)).map_err(|e| e.to_string())?;
            meta.push((path.clone(), local.clone(), sha, size, base64(&sample)));
        }
        let pre = serde_json::json!({"files": meta.iter().map(|m| serde_json::json!({"path": m.0, "size": m.3, "sample": m.4})).collect::<Vec<_>>()});
        let r = self.request("POST", &self.api("preupload/main"), &[("Content-Type", "application/json".into())], Body::Bytes(pre.to_string().as_bytes()))?;
        let v = self.json_ok(r, "preupload")?;
        let mode = |path: &str| -> String {
            v.get("files").and_then(|f| f.as_array()).and_then(|a| a.iter().find(|x| x.get("path").and_then(|p| p.as_str()) == Some(path))).and_then(|x| x.get("uploadMode")).and_then(|m| m.as_str()).unwrap_or("lfs").to_string()
        };
        let lfs: Vec<(String, PathBuf, String, u64)> = meta.iter().filter(|m| mode(&m.0) == "lfs").map(|m| (m.0.clone(), m.1.clone(), m.2.clone(), m.3)).collect();
        if !lfs.is_empty() {
            self.upload_lfs(&lfs)?;
        }
        let mut nd = serde_json::json!({"key": "header", "value": {"summary": message, "description": ""}}).to_string() + "\n";
        for (path, local, sha, size, _) in &meta {
            let line = if mode(path) == "lfs" {
                serde_json::json!({"key": "lfsFile", "value": {"path": path, "algo": "sha256", "oid": sha, "size": size}})
            } else {
                let bytes = std::fs::read(local).map_err(|e| e.to_string())?;
                serde_json::json!({"key": "file", "value": {"path": path, "encoding": "base64", "content": base64(&bytes)}})
            };
            nd += &(line.to_string() + "\n");
        }
        let r = self.request("POST", &self.api("commit/main"), &[("Content-Type", "application/x-ndjson".into())], Body::Bytes(nd.as_bytes()))?;
        self.json_ok(r, "commit").map(|_| ())
    }

    fn fetch(&self, path: &str, dest: &Path) -> Result<(), StoreError> {
        safe_path(path)?;
        let url = format!("{}/datasets/{}/resolve/main/{path}", self.endpoint, self.repo);
        let r = self.request("GET", &url, &[], Body::Follow)?;
        if r.status != 200 {
            return Err(StoreError::Http(r.status, format!("download {path}: HTTP {}", r.status)));
        }
        Ok(std::fs::write(dest, &r.body).map_err(|e| format!("{}: {e}", dest.display()))?)
    }

    fn describe(&self) -> String {
        format!("dataset {} at {}", self.repo, self.endpoint)
    }
}

/// What `theta datagen check-secret` asks the hub (each answer redacted; the token never appears).
impl HubStore {
    pub fn token_shape(&self) -> Result<(), String> {
        if self.token.0.starts_with("hf_") {
            Ok(())
        } else {
            Err("HF_TOKEN does not start with hf_".into())
        }
    }

    /// The account and, for a fine-grained token, the repos it is scoped to with their permissions.
    pub fn whoami(&self) -> Result<(String, Vec<String>), String> {
        let r = self.request("GET", &format!("{}/api/whoami-v2", self.endpoint), &[], Body::None)?;
        let v = self.json_ok(r, "whoami")?;
        let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("?").to_string();
        let scoped = v.pointer("/auth/accessToken/fineGrained/scoped").and_then(|s| s.as_array()).cloned().unwrap_or_default();
        let repos = scoped
            .iter()
            .map(|s| {
                let kind = s.pointer("/entity/type").and_then(|x| x.as_str()).unwrap_or("?");
                let name = s.pointer("/entity/name").and_then(|x| x.as_str()).unwrap_or("?");
                let perms: Vec<&str> = s.get("permissions").and_then(|p| p.as_array()).map(|p| p.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                format!("{kind} {name} [{}]", perms.join(", "))
            })
            .collect();
        Ok((name, repos))
    }

    /// The dataset's top-level file list (a read): how many entries.
    pub fn read_probe(&self) -> Result<usize, String> {
        let r = self.request("GET", &self.api("tree/main"), &[], Body::None)?;
        let v = self.json_ok(r, "read the file list")?;
        Ok(v.as_array().map(|a| a.len()).unwrap_or(0))
    }

    /// A write check that commits nothing: the preupload step of a commit for a probe path.
    pub fn write_probe(&self) -> Result<(), String> {
        let pre = serde_json::json!({"files": [{"path": "control/write-probe.txt", "size": 5, "sample": base64(b"probe")}]});
        let r = self.request("POST", &self.api("preupload/main"), &[("Content-Type", "application/json".into())], Body::Bytes(pre.to_string().as_bytes()))?;
        self.json_ok(r, "write probe (preupload)")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn the_token_is_redacted_and_never_shown_by_debug() {
        let t = HfToken::new("hf_abcdefghijklmnop".into()).unwrap();
        assert_eq!(format!("{t:?}"), "HfToken([redacted])");
        assert_eq!(t.redact("x hf_abcdefghijklmnop y"), "x [redacted] y");
        assert!(HfToken::new("bad\"token\nwith newline".into()).is_err());
    }

    #[test]
    fn the_token_goes_only_to_the_endpoint_and_never_into_arguments() {
        let dir = theta_runtime::tempdir::TempDir::new("datagen-hub");
        let s = HubStore::new("https://huggingface.co".into(), "o/d".into(), HfToken::new("hf_secret123456".into()).unwrap(), dir.path().to_path_buf()).unwrap();
        let (o, h) = (dir.path().join("o"), dir.path().join("h"));
        let ours = s.config("GET", "https://huggingface.co/api/datasets/o/d/tree/main/x", &[], &Body::None, &o, &h).unwrap();
        assert!(ours.contains("Bearer hf_secret123456"));
        for other in ["https://s3.amazonaws.com/bucket/x?sig=1", "https://huggingface.co.evil.example/x", "http://huggingface.co/x"] {
            let c = s.config("PUT", other, &[], &Body::None, &o, &h).unwrap();
            assert!(!c.contains("hf_secret123456"), "{other}");
        }
    }
}
