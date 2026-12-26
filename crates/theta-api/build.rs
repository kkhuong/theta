//! Writes into the program what it is built from, for the leaf-net data fleet: the solver id (src/datagen/source_id.rs), the
//! target with its processor features, the cargo features and the compiler. Records carry them (`code`).

#[path = "src/datagen/source_id.rs"]
#[allow(dead_code)]
mod source_id;

fn main() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let root = source_id::theta_folder(&var("CARGO_MANIFEST_DIR"));
    let mut features: Vec<String> = std::env::vars().filter_map(|(k, _)| k.strip_prefix("CARGO_FEATURE_").map(|f| f.to_lowercase().replace('_', "-"))).collect();
    features.sort();
    let (id, files) = source_id::solver_id(&root, &features).unwrap_or_else(|e| {
        // The program still builds; it makes no records.
        println!("cargo:warning=no solver id: {e}");
        Default::default()
    });
    let mut folders: Vec<_> = files.iter().map(|f| root.join(f)).collect();
    // A new file in a folder that is hashed whole.
    folders.extend(files.iter().filter_map(|f| f.split_once("/src/")).map(|(c, _)| c).filter(|c| *c != "crates/theta-api").map(|c| root.join(c).join("src")));
    folders.push(root.join("crates/theta-api/src/postflop"));
    folders.sort();
    folders.dedup();
    for f in folders {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    let compiler = std::process::Command::new(var("RUSTC")).arg("-V").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    println!("cargo:rustc-env=THETA_SOLVER_ID={id}");
    println!("cargo:rustc-env=THETA_BUILD_FEATURES={}", features.join(" "));
    println!("cargo:rustc-env=THETA_BUILD_TARGET={}", var("TARGET"));
    println!("cargo:rustc-env=THETA_BUILD_CPU={}", var("CARGO_CFG_TARGET_FEATURE"));
    println!("cargo:rustc-env=THETA_BUILD_COMPILER={compiler}");
}
