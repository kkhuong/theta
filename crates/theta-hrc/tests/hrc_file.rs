//! A file written by HRC's own save code (`re/harness`, McHarness with
//! "save") for the hand of the fixture `mc_hu_simple_tree.json`, which has
//! what HRC's solver held when it was saved.

use serde_json::Value;
use theta_hrc::HrcSave;
use theta_preflop::mc::{ClassBuckets, NodeKind, Rng, Sampling};
use theta_save::Save;

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A postflop calculation saved by HRC (SubtreeHarness with "save"), and
/// what HRC's own loader and sampling loop made of it after 1500 more deals
/// (`subtree_hu_river_continued.json`): the port, loading the same file and
/// dealing with the same generator state, must end with the same numbers.
#[test]
fn continues_a_postflop_calculation_hrc_saved() {
    use theta_preflop::abstraction::{build, Registry};
    let save = Save::read_file(fixture("subtree_hu_river.hrcz")).unwrap();
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture("subtree_hu_river_continued.json")).unwrap(),
    )
    .unwrap();
    let config = theta_hrc::settings::abstraction_config(&save.settings)
        .unwrap()
        .unwrap();
    let abstraction = build(&config, Registry::global()).unwrap();
    let mut solver = save
        .solver(
            Box::new(abstraction),
            Sampling::Pruned,
            Rng::new([8, 88, 888, 8888]),
        )
        .unwrap();
    let subtree = solver.subtree().expect("a subtree");
    assert_eq!(subtree.street(), 3);
    assert!(subtree.ranges.iter().all(Option::is_some));

    // Saving the loaded solver gives the same file contents.
    let again = Save::of_solver(&solver, save.settings.clone()).unwrap();
    assert_eq!(again.nodes, save.nodes);

    solver.run(1500);
    let nodes = expected["nodes"].as_array().unwrap();
    assert_eq!(solver.nodes.len(), nodes.len());
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0);
    for (node, want) in solver.nodes.iter().zip(nodes) {
        let path = node.path_string();
        assert_eq!(path, want["path"].as_str().unwrap());
        let NodeKind::Decision(d) = &node.kind else {
            continue;
        };
        assert_eq!(
            i64::from(d.store_kind()),
            want["store"].as_i64().unwrap(),
            "{path}: store type"
        );
        assert_eq!(
            d.buckets() as i64,
            want["buckets"].as_i64().unwrap(),
            "{path}: buckets"
        );
        let data: f64 = d
            .values()
            .iter()
            .enumerate()
            .map(|(i, &v)| f64::from(v as f32) * (1 + i % 97) as f64)
            .sum();
        assert!(
            near(data, want["data"].as_f64().unwrap()),
            "{path}: stored values"
        );
        assert_eq!(
            d.visits() as f64,
            want["visits"].as_f64().unwrap(),
            "{path}: visits"
        );
        let mut checksum = 0.0;
        for bucket in 0..d.buckets() {
            for (a, value) in d.average(bucket).into_iter().enumerate() {
                checksum += value * (1 + 31 * bucket + 7 * a) as f64;
            }
        }
        assert!(
            near(checksum, want["checksum"].as_f64().unwrap()),
            "{path}: strategy checksum"
        );
    }
    for (got, want) in solver
        .ev_sum()
        .iter()
        .zip(expected["ev_sum"].as_array().unwrap())
    {
        assert!(near(*got, want.as_f64().unwrap()), "sampled EV");
    }
}

#[test]
fn reads_what_hrc_wrote() {
    let save = Save::read_file(fixture("mc_hu_simple_tree.hrcz")).unwrap();
    let expected: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("mc_hu_simple_tree.json")).unwrap())
            .unwrap();
    let solver = save
        .solver(
            Box::new(ClassBuckets),
            Sampling::Pruned,
            Rng::new([1, 2, 3, 4]),
        )
        .unwrap();

    let nodes = expected["nodes"].as_array().unwrap();
    assert_eq!(solver.nodes.len(), nodes.len());
    for (node, want) in solver.nodes.iter().zip(nodes) {
        assert_eq!(node.path_string(), want["path"].as_str().unwrap());
        let NodeKind::Decision(d) = &node.kind else {
            continue;
        };
        assert_eq!(d.visits() as f64, want["visits"].as_f64().unwrap());
        for (class, row) in want["strategy"].as_array().unwrap().iter().enumerate() {
            for (got, want) in d.average(class).iter().zip(row.as_array().unwrap()) {
                // The file has single precision.
                assert!(
                    (got - want.as_f64().unwrap()).abs() < 1e-5,
                    "{}: class {class}",
                    node.path_string()
                );
            }
        }
    }
    let ev: Vec<f64> = expected["ev_sum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap() / 30000.0)
        .collect();
    assert_eq!(save.equities("eqpost"), ev);

    // Saving the loaded solver gives the same file contents.
    let again = Save::of_solver(&solver, save.settings.clone()).unwrap();
    assert_eq!(again.nodes, save.nodes);
    assert_eq!(again.equities("eqpre"), save.equities("eqpre"));
}
