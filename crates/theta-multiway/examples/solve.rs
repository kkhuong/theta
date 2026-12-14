//! `cargo run --release -p theta-multiway --example solve -- spot.json` (or JSON text, or `-` for stdin).
fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "-".into());
    let text = if arg == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).unwrap();
        s
    } else if arg.trim_start().starts_with('{') {
        arg
    } else {
        std::fs::read_to_string(&arg).unwrap_or_else(|e| panic!("{arg}: {e}"))
    };
    let args: serde_json::Value = serde_json::from_str(&text).expect("bad JSON");
    match theta_multiway::solve(args) {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
