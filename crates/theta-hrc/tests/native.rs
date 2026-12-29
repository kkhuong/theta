//! theta's `.theta` save format (theta_save::native): HRC's files converted to it and back hold
//! the same hand, number for number; nodes read one at a time agree with the whole file.

use theta_hrc::files::{convert, for_theta, settings_of_file};
use theta_save::inputs::without_ours;
use theta_hrc::viewer::Viewer;
use theta_hrc::HrcSave;
use theta_save::native::{self, Options, Precision};
use theta_save::{Body, Save};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn scratch(dir: &theta_runtime::tempdir::TempDir, name: &str) -> std::path::PathBuf {
    dir.join(name)
}

fn hrcz_bytes(save: &Save) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    save.write(&mut bytes).unwrap();
    bytes.into_inner()
}

#[test]
fn hrcz_to_theta_to_hrcz_is_identical() {
    for name in ["mc_hu_simple_tree.hrcz", "subtree_hu_river.hrcz"] {
        let hrc = Save::read_file(fixture(name)).unwrap();
        // What the hand is built from is added to HRC's words, which stay as they are.
        let save = for_theta(&hrc).unwrap().into_owned();
        assert_eq!(without_ours(&save.settings), hrc.settings);
        for chunk_bytes in [64, 1 << 20] {
            let mut theta = std::io::Cursor::new(Vec::new());
            save.write_theta(
                &mut theta,
                Options {
                    chunk_bytes,
                    ..Options::default()
                },
            )
            .unwrap();
            let theta = theta.into_inner();
            assert!(native::is_theta(&theta));
            let back = Save::read(std::io::Cursor::new(&theta)).unwrap();
            assert_eq!(back, save, "{name}");
            // Written as .hrcz again, byte for byte what the original gives.
            assert_eq!(hrcz_bytes(&back), hrcz_bytes(&save), "{name}");
            // One node at a time, through the viewer, as from the whole file.
            let mut viewer = Viewer::new(std::io::Cursor::new(&theta)).unwrap();
            assert_eq!(viewer.len(), save.nodes.len());
            assert_eq!(viewer.settings, save.settings);
            for id in (0..save.nodes.len()).rev() {
                assert_eq!(viewer.node(id).unwrap(), save.nodes[id], "{name} node {id}");
                let bare = viewer.tree_node(id).unwrap();
                assert_eq!(
                    (bare.parent, &bare.actions),
                    (save.nodes[id].parent, &save.nodes[id].actions)
                );
            }
        }
    }
}

#[test]
fn files_by_extension_and_content() {
    let td = theta_runtime::tempdir::TempDir::new("native");
    let save = Save::read_file(fixture("mc_hu_simple_tree.hrcz")).unwrap();
    let (theta, bare, hrcz) = (
        scratch(&td, "a.theta"),
        scratch(&td, "noext"),
        scratch(&td, "b.hrcz"),
    );
    save.write_file(&theta).unwrap();
    save.write_file(&bare).unwrap();
    save.write_file(&hrcz).unwrap();
    assert!(
        native::is_theta_file(&theta)
            && native::is_theta_file(&bare)
            && !native::is_theta_file(&hrcz)
    );
    for p in [&theta, &bare, &hrcz] {
        let mut back = Save::read_file(p).unwrap();
        // (A .theta file has the game in words besides, which an .hrcz has no place for.)
        assert_eq!(back.game.is_null(), p == &hrcz);
        (back.game, back.notes) = (save.game.clone(), save.notes.clone());
        assert_eq!(back.settings.get("inputs").is_none(), p == &hrcz);
        back.settings = without_ours(&back.settings);
        assert_eq!(back, save);
        assert_eq!(without_ours(&settings_of_file(p).unwrap()), save.settings);
    }
    // convert, both ways.
    let again = scratch(&td, "c.hrcz");
    convert(
        hrcz.to_str().unwrap(),
        scratch(&td, "d.theta").to_str().unwrap(),
        Options::default(),
    )
    .unwrap();
    convert(
        scratch(&td, "d.theta").to_str().unwrap(),
        again.to_str().unwrap(),
        Options::default(),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(&again).unwrap(),
        std::fs::read(&hrcz).unwrap()
    );
}

#[test]
fn strategy16_keeps_the_strategies() {
    for name in ["mc_hu_simple_tree.hrcz", "subtree_hu_river.hrcz"] {
        let save = for_theta(&Save::read_file(fixture(name)).unwrap()).unwrap().into_owned();
        let mut theta = std::io::Cursor::new(Vec::new());
        save.write_theta(
            &mut theta,
            Options {
                precision: Precision::Strategy16,
                ..Options::default()
            },
        )
        .unwrap();
        let small = Save::read(std::io::Cursor::new(theta.into_inner())).unwrap();
        assert_eq!(small.nodes.len(), save.nodes.len());
        for (a, b) in save.nodes.iter().zip(&small.nodes) {
            if let (
                Body::Decision {
                    data: Some(x),
                    children,
                    ..
                },
                Body::Decision { data: Some(y), .. },
            ) = (&a.body, &b.body)
            {
                let n = children.len();
                assert_eq!(x.buckets, y.buckets);
                assert_eq!(x.locked, y.locked);
                let (xv, yv): (Vec<f64>, Vec<f64>) = (
                    x.values.iter().map(|&v| v as f64).collect(),
                    y.values.iter().map(|&v| v as f64).collect(),
                );
                for bucket in 0..x.buckets {
                    let p = theta_preflop::mc::average_of(x.kind, n, &xv, bucket).unwrap();
                    let q = theta_preflop::mc::average_of(y.kind, n, &yv, bucket).unwrap();
                    for (p, q) in p.iter().zip(&q) {
                        assert!((p - q).abs() <= 2.0 / 65535.0, "{name}: {p} vs {q}");
                    }
                }
            }
            if let (Body::End { data: Some(x), .. }, Body::End { data: Some(y), .. }) = (&a.body, &b.body) {
                assert_eq!(x, y);
            }
        }
    }
}
