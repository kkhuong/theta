//! Viewer saves (`.hrcv`) and reading a save node by node through its index.

use theta_hrc::viewer::Viewer;
use theta_hrc::HrcSave;
use theta_save::{Body, Save};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A viewer save written by HRC's own code (McHarness with "saveViewer") for
/// a heads-up hand with betting after the flop: the tree down to the first
/// decisions of the turn, strategies for the preflop decisions only.
#[test]
fn reads_a_viewer_save_hrc_wrote() {
    let path = fixture("mc_hu_postflop_viewer.hrcv");
    let save = Save::read_file(&path).unwrap();
    assert!(!save.is_complete());
    assert_eq!(save.first_street(), 0);
    assert_eq!(save.nodes.len(), 103);
    let (mut with_data, mut cut) = (0, 0);
    for node in &save.nodes {
        match &node.body {
            Body::Decision {
                street,
                children,
                data,
                ..
            } => {
                // Strategies for the first street only; the tree ends with the decisions two streets on.
                assert_eq!(data.is_some(), *street == 0);
                assert_eq!(children.iter().any(Option::is_none), *street == 2);
                assert!(*street <= 2);
                with_data += usize::from(data.is_some());
                cut += usize::from(*street == 2);
            }
            Body::End { data, .. } => assert!(data.is_none()),
        }
    }
    assert_eq!((with_data, cut), (6, 15));
    assert!(save.tree().is_err(), "a cut-off tree cannot be solved");

    // What the port would write as a viewer save of this file is the file.
    assert_eq!(save.viewer().nodes, save.nodes);
    let mut bytes = std::io::Cursor::new(Vec::new());
    save.write(&mut bytes).unwrap();
    bytes.set_position(0);
    assert_eq!(Save::read(&mut bytes).unwrap().nodes, save.nodes);

    // Every node read through idx.dat, from HRC's file and from the port's.
    let mut viewer = Viewer::open(&path).unwrap();
    bytes.set_position(0);
    let mut ours = Viewer::new(bytes).unwrap();
    assert_eq!(viewer.len(), save.nodes.len());
    assert_eq!(viewer.settings, save.settings);
    for (id, node) in save.nodes.iter().enumerate() {
        assert_eq!(&viewer.node(id).unwrap(), node, "node {id} of HRC's file");
        assert_eq!(
            &ours.node(id).unwrap(),
            node,
            "node {id} of the port's file"
        );
    }
    assert!(viewer.node(save.nodes.len()).is_err());
}

/// The viewer save of a complete file. For a preflop-only hand every node
/// stays and the ends lose their equities; so for a calculation on the river.
#[test]
fn makes_a_viewer_save() {
    let save = Save::read_file(fixture("mc_hu_simple_tree.hrcz")).unwrap();
    assert!(save.is_complete());
    let viewer = save.viewer();
    assert!(!viewer.is_complete());
    assert_eq!(viewer.nodes.len(), save.nodes.len());
    for (a, b) in viewer.nodes.iter().zip(&save.nodes) {
        assert_eq!(a.actions, b.actions);
        match (&a.body, &b.body) {
            (Body::Decision { data: a, .. }, Body::Decision { data: b, .. }) => assert_eq!(a, b),
            (Body::End { data, .. }, Body::End { .. }) => assert!(data.is_none()),
            _ => panic!("node kinds differ"),
        }
    }
    let river = Save::read_file(fixture("subtree_hu_river.hrcz"))
        .unwrap()
        .viewer();
    assert_eq!(river.first_street(), 3);
    assert!(river.nodes.iter().all(|n| match &n.body {
        Body::Decision { data, children, .. } =>
            data.is_some() && children.iter().all(Option::is_some),
        Body::End { data, .. } => data.is_none(),
    }));

    // A complete file is read node by node just the same.
    let path = fixture("mc_hu_simple_tree.hrcz");
    let mut viewer = Viewer::open(&path).unwrap();
    for (id, node) in save.nodes.iter().enumerate() {
        assert_eq!(&viewer.node(id).unwrap(), node, "node {id}");
    }
}

/// The same file with `index.dat` (two offsets per node, the layout of older
/// HRC versions) in place of `idx.dat`.
fn with_legacy_index(path: &str) -> std::io::Cursor<Vec<u8>> {
    use std::io::{Read, Write};
    let mut source = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().unwrap().to_string();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "idx.dat" {
            let offsets: Vec<u8> = bytes
                .chunks(24)
                .flat_map(|e| [&e[0..8], &e[12..20]].concat())
                .collect();
            out.start_file("index.dat", options).unwrap();
            out.write_all(&offsets).unwrap();
        } else {
            out.start_file(name.as_str(), options).unwrap();
            out.write_all(&bytes).unwrap();
        }
    }
    let mut bytes = out.finish().unwrap();
    bytes.set_position(0);
    bytes
}

/// `index.dat` (`LegacyIndexedSaveReader`): every node of a complete file is
/// read as through `idx.dat`. HRC's own classes read the decisions of these
/// files the same through both (`re/harness/legacy_index.py --check`).
#[test]
fn reads_the_older_index() {
    for name in [
        "mc_hu_simple_tree.hrcz",
        "subtree_hu_river.hrcz",
        "selfplay_3way_pko.hrcz",
    ] {
        let path = fixture(name);
        let save = Save::read_file(&path).unwrap();
        let mut legacy = Viewer::new(with_legacy_index(&path)).unwrap();
        assert!(legacy.is_legacy());
        assert!(!Viewer::open(&path).unwrap().is_legacy());
        assert_eq!(legacy.len(), save.nodes.len());
        for (id, node) in save.nodes.iter().enumerate() {
            assert_eq!(&legacy.node(id).unwrap(), node, "{name}, node {id}");
        }
        assert!(legacy.node(save.nodes.len()).is_err());
    }
    // A viewer save in that layout: a node whose entry does not point at its own data has none.
    let path = fixture("mc_hu_postflop_viewer.hrcv");
    let save = Save::read_file(&path).unwrap();
    let mut legacy = Viewer::new(with_legacy_index(&path)).unwrap();
    for (id, node) in save.nodes.iter().enumerate() {
        assert_eq!(&legacy.node(id).unwrap(), node, "node {id}");
    }
    // Neither index: HRC's "Invalid save format".
    let mut empty = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for name in [
        "settings.json",
        "state.json",
        "gametree.dat",
        "nodedata.dat",
    ] {
        empty.start_file(name, options).unwrap();
        std::io::Write::write_all(&mut empty, b"{}").unwrap();
    }
    let mut bytes = empty.finish().unwrap();
    bytes.set_position(0);
    assert!(Viewer::new(bytes)
        .err()
        .unwrap()
        .to_string()
        .contains("Invalid save format"));
}

/// `idx.dat` is there but compressed: no single node can be read, and the older name is not tried. Without either, the format is not HRC's.
#[test]
fn a_compressed_index_is_named_and_a_missing_one_is_no_save() {
    use std::io::Write;
    let open = |entries: &[(&str, zip::CompressionMethod)]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, how) in entries {
            zip.start_file(
                *name,
                zip::write::SimpleFileOptions::default().compression_method(*how),
            )
            .unwrap();
            zip.write_all(b"{}").unwrap();
        }
        theta_hrc::viewer::Viewer::new(zip.finish().unwrap())
            .err()
            .unwrap()
            .to_string()
    };
    let (stored, packed) = (
        zip::CompressionMethod::Stored,
        zip::CompressionMethod::Deflated,
    );
    let head = [("settings.json", stored), ("state.json", stored)];
    let compressed = |name: &str| {
        format!(
            "{name} is compressed; HRC stores it as it is, and so it must be to read single nodes"
        )
    };
    assert_eq!(
        open(&[head[0], head[1], ("idx.dat", packed), ("index.dat", stored)]),
        compressed("idx.dat")
    );
    assert_eq!(
        open(&[head[0], head[1], ("index.dat", packed)]),
        compressed("index.dat")
    );
    assert_eq!(
        open(&head),
        "Invalid save format: the file has neither idx.dat nor index.dat"
    );
}
