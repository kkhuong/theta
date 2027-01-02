//! The app's modules do not import each other in a circle. In one, what a module holds may not be there yet when the other runs, and whether it is goes by which
//! page is opened first: the page is then empty, with an error only in the browser's console.

use std::collections::BTreeMap;
use std::path::Path;

#[path = "common/scripts.rs"]
mod scripts;
use scripts::scripts;
#[path = "common/module_path.rs"]
mod module_path;
use module_path::resolve;

/// Circles from before this test, whose modules only call each other once all are there.
const KNOWN: [&[&str]; 2] = [
    &["amounts.js", "payouts.js"],
    &["files.js", "spot.js", "treeform.js"],
];

type Modules = BTreeMap<String, Vec<String>>;

/// The module `spec` names in an import of `from` (both by their names below `app/js`).
fn named(from: &str, spec: &str) -> String {
    resolve(from, spec).trim_start_matches('/').to_string()
}

/// The modules of `folder`, each with those it imports at its head (one it loads on demand, `import(..)`, is there late anyway).
fn modules(folder: &Path) -> Modules {
    scripts(folder)
        .into_iter()
        .map(|(name, text)| {
            let from = text
                .split("from '.")
                .skip(1)
                .filter_map(|rest| rest.split_once('\''))
                .map(|(rest, _)| named(&name, &format!(".{rest}")))
                .collect();
            (name, from)
        })
        .collect()
}

/// Every circle, as its names sorted.
fn circles(all: &Modules) -> Vec<Vec<String>> {
    fn walk<'a>(
        all: &'a Modules,
        at: &'a str,
        path: &mut Vec<&'a str>,
        done: &mut Vec<&'a str>,
        found: &mut Vec<Vec<String>>,
    ) {
        if let Some(i) = path.iter().position(|x| *x == at) {
            let mut names: Vec<String> = path[i..].iter().map(|x| x.to_string()).collect();
            names.sort();
            found.push(names);
            return;
        }
        if done.contains(&at) {
            return;
        }
        path.push(at);
        for next in all.get(at).into_iter().flatten() {
            walk(all, next, path, done, found);
        }
        path.pop();
        done.push(at);
    }
    let (mut done, mut found) = (vec![], vec![]);
    for name in all.keys() {
        walk(all, name, &mut vec![], &mut done, &mut found);
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn no_module_of_the_app_imports_itself_through_others() {
    let all = modules(&Path::new(env!("CARGO_MANIFEST_DIR")).join("web/app/js"));
    assert!(all.len() > 100, "{} modules", all.len());
    let new: Vec<_> = circles(&all)
        .into_iter()
        .filter(|c| !KNOWN.iter().any(|k| c == k))
        .collect();
    assert!(
        new.is_empty(),
        "move what both need into a module of its own: {new:?}"
    );
}

#[test]
fn an_import_is_named_from_its_own_folder() {
    assert_eq!(named("a.js", "./b.js"), "b.js");
    assert_eq!(named("a.js", "./page/b.js"), "page/b.js");
    assert_eq!(named("page/a.js", "./b.js"), "page/b.js");
    assert_eq!(named("page/a.js", "../b.js"), "b.js");
}

#[test]
fn a_circle_is_found() {
    let all = [("a", "b"), ("b", "c"), ("c", "b"), ("d", "a")]
        .map(|(x, y)| (x.to_string(), vec![y.to_string()]));
    assert_eq!(circles(&Modules::from(all)), [["b", "c"]]);
}
