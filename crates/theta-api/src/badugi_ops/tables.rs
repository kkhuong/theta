//! The trained strategies there are to fetch, and those this computer has.

use super::*;
use serde::Serialize;
use theta_library::fetched;

#[derive(Serialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Here {
    Yes,
    No,
    /// A file of that name, of another version.
    Other,
}

#[derive(Serialize)]
struct TableFile {
    file: String,
    players: Option<usize>,
    stack_bb: Option<u32>,
    passes: Option<u64>,
    bytes: Option<u64>,
    download_bytes: Option<u64>,
    here: Here,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiTablesArgs {
    #[serde(default = "yes")]
    online: bool,
}

fn tables_folder() -> Result<std::path::PathBuf, Error> {
    library::kept_in()
        .ok_or_else(|| err!("nothing is kept on this computer: the cache is switched off"))
}

pub(super) fn badugi_tables_op(a: BadugiTablesArgs) -> Result<Output, Error> {
    let folder = library::kept_in();
    let size = |name: &str| {
        std::fs::metadata(folder.as_ref()?.join(name))
            .ok()
            .map(|m| m.len())
    };
    let mut files = Vec::new();
    if a.online {
        let all = fetched::list(fetched::BADUGI)?;
        files.extend(
            all.into_iter()
                .filter(|f| library::reads(&f.file))
                .map(|f| {
                    let here = folder.as_ref().and_then(|d| fetched::is_here(d, &f));
                    let here = match here {
                        None => Here::No,
                        Some(true) => Here::Yes,
                        Some(false) => Here::Other,
                    };
                    TableFile {
                        here,
                        players: f.players,
                        stack_bb: f.stack_bb,
                        passes: f.passes,
                        bytes: Some(f.bytes),
                        download_bytes: Some(f.download_bytes),
                        file: f.file,
                    }
                }),
        );
    }
    // And what somebody trained here or put there.
    for t in library::tables() {
        let file = t.file();
        if files.iter().all(|f| f.file != file) {
            files.push(TableFile {
                here: Here::Yes,
                players: Some(t.players),
                stack_bb: Some(t.big_blinds),
                passes: None,
                bytes: size(&file),
                download_bytes: None,
                file,
            });
        }
    }
    let said = files.iter().map(|f| format!("{}: {:?}", f.file, f.here));
    let text = said.collect::<Vec<_>>().join("\n");
    Ok(Output {
        json: json!({"files": files, "folder": folder.as_ref().map(|f| f.display().to_string())}),
        text,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BadugiTableGetArgs {
    /// Not `file`: a server kept to one folder takes that for a place in it.
    table: String,
}

pub(super) fn badugi_table_get_op(a: BadugiTableGetArgs) -> Result<Output, Error> {
    if !library::reads(&a.table) {
        return Err(err!("table: {} is no name of badugi_tables", a.table));
    }
    let folder = tables_folder()?;
    let all = fetched::list(fetched::BADUGI)?;
    let file = all.iter().find(|f| f.file == a.table);
    let file = file.ok_or_else(|| err!("table: {} is not published", a.table))?;
    let progress = control::current().and_then(|c| c.progress);
    let say = |there: u64| {
        if let Some(progress) = &progress {
            let mb = |x: u64| x / 1_000_000;
            let status = format!("{} of {} MB", mb(there), mb(file.download_bytes));
            progress(
                &json!({"status": status, "fraction": there as f64 / file.download_bytes.max(1) as f64}),
            );
        }
    };
    let got = fetched::fetch(fetched::BADUGI, file, &folder, &say, &control::cancelled)?;
    let mut json = json!({"file": a.table, "here": got.is_some()});
    control::mark_stopped(&mut json, got.is_none());
    let text = if got.is_some() {
        "is here"
    } else {
        "was stopped; what came stays for the next time"
    };
    Ok(Output {
        text: format!("{} {text}", a.table),
        json,
    })
}
