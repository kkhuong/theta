//! The app's modules do not import each other in a circle. In one, what a module holds may not be there yet when the other runs, and whether it is goes by which
//! page is opened first: the page is then empty, with an error only in the browser's console.

use std::collections::BTreeMap;
use std::path::Path;

/// Circles from before this test, whose modules only call each other once all are there.
const KNOWN: [&[&str]; 2] = [
    &["amounts.js", "payouts.js"],
    &["files.js", "spot.js", "treeform.js"],
];

type Modules = BTreeMap<String, Vec<String>>;

/// The modules of `folder`, each with those it imports at its head (one it loads on demand, `import(..)`, is there late anyway).
fn modules(folder: &Path) -> Modules {
    let files = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path());
    files
        .filter(|p| p.extension().is_some_and(|e| e == "js"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let from = text
                .split("from './")
                .skip(1)
                .filter_map(|rest| rest.split_once('\''))
                .map(|(name, _)| name.to_string());
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                from.collect(),
            )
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
fn a_circle_is_found() {
    let all = [("a", "b"), ("b", "c"), ("c", "b"), ("d", "a")]
        .map(|(x, y)| (x.to_string(), vec![y.to_string()]));
    assert_eq!(circles(&Modules::from(all)), [["b", "c"]]);
}
