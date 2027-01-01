//! SHA-256 (FIPS 180-4) as text: the sums of files, the keys of answers, fingerprints. The `sha2` crate does the work: it uses the processor's SHA
//! instructions where there are some, which makes loading a card abstraction several times faster than the plain implementation this replaced.

use sha2::Digest;

pub struct Sha256(sha2::Sha256);

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Sha256(sha2::Sha256::new())
    }

    pub fn update(&mut self, data: impl AsRef<[u8]>) {
        self.0.update(data);
    }

    pub fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }

    pub fn finish_hex(self) -> String {
        self.finish().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The sum of `data`.
pub fn hex(data: impl AsRef<[u8]>) -> String {
    let mut sum = Sha256::new();
    sum.update(data);
    sum.finish_hex()
}

/// The sum of a file and its length, read in pieces: a solved flop is gigabytes.
pub fn hex_of_file(path: &std::path::Path) -> std::io::Result<(String, u64)> {
    let mut sum = Sha256::new();
    let size = std::io::copy(&mut std::fs::File::open(path)?, &mut sum.0)?;
    Ok((sum.finish_hex(), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_the_sum_of_its_bytes() {
        let dir = crate::tempdir::TempDir::new("sha256");
        let path = dir.path().join("x");
        let bytes = vec![b'a'; 1_000_000];
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(hex_of_file(&path).unwrap(), (hex(&bytes), 1_000_000));
    }

    #[test]
    fn known_digests() {
        assert_eq!(hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Fed in uneven pieces, across block boundaries.
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        let mut h = Sha256::new();
        for piece in data.chunks(37) {
            h.update(piece);
        }
        assert_eq!(h.finish_hex(), hex(&data));
        let million = vec![b'a'; 1_000_000];
        assert_eq!(hex(&million), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
}
