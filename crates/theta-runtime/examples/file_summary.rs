//! The summary at the start of `.theta` files (`theta_runtime::stored::read_summary`), and how long a list of files takes to read by it.
//!
//!   cargo run --release -p theta-runtime --example file_summary -- [--quiet] FILE_OR_FOLDER...

fn main() {
    let (mut files, mut quiet) = (vec![], false);
    for a in std::env::args().skip(1) {
        let p = std::path::PathBuf::from(&a);
        if a == "--quiet" {
            quiet = true;
        } else if p.is_dir() {
            files.extend(std::fs::read_dir(&p).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "theta")));
        } else {
            files.push(p);
        }
    }
    let started = std::time::Instant::now();
    let (mut old, mut bad) = (0, 0);
    for p in &files {
        let read = std::fs::File::open(p).map_err(|e| e.to_string()).and_then(|mut f| theta_runtime::stored::read_summary(&mut f));
        match read {
            Ok(Some(s)) if !quiet => println!("{}\n{s:#}", p.display()),
            Ok(Some(_)) => {}
            Ok(None) => old += 1,
            Err(e) => {
                bad += 1;
                println!("{}: {e}", p.display());
            }
        }
    }
    println!("{} files in {:.2} ms ({old} without a summary, {bad} not read)", files.len(), started.elapsed().as_secs_f64() * 1e3);
}
