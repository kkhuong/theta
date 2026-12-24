//! The product brand (docs/design/brand/README.md): web/app/js/brand.js's `BRAND` is the one switch; the desktop
//! app's file-type names in theta-desktop's tauri.conf.json must name the same brand
//! (`docs/design/brand/tools/switch.sh` keeps them in step), and the app's name stays "theta".

use std::path::Path;

fn read(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn desktop_file_types_name_the_selected_brand() {
    let js = read("web/app/js/brand.js");
    let brand = js
        .lines()
        .find_map(|l| l.strip_prefix("export const BRAND = '")?.strip_suffix("';"))
        .expect("brand.js has `export const BRAND = '...';`");
    let (name, other) = match brand {
        "solver" => ("Theta Solver", "Theta Poker"),
        "poker" => ("Theta Poker", "Theta Solver"),
        b => panic!("brand.js: unknown BRAND {b:?}"),
    };
    assert!(
        js.contains(&format!("name: '{name}'")),
        "brand.js lists {name}"
    );
    let conf = read("../theta-desktop/tauri.conf.json");
    let v: serde_json::Value = serde_json::from_str(&conf).expect("tauri.conf.json is JSON");
    assert_eq!(
        v["productName"], "theta",
        "the app's name stays theta whatever the brand"
    );
    assert!(
        conf.contains(&format!("{name} sim")) && !conf.contains(other),
        "tauri.conf.json's file types must name {name} (BRAND = '{brand}'): run docs/design/brand/tools/switch.sh"
    );
}
