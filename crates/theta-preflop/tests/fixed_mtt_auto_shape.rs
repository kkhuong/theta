//! "Auto Shape" of the MTT stack generator (README "HRC bugs fixed"): HRC takes the estimate
//! from the active table as it is, also above 2, the limit of a shape typed in; the port holds
//! it to 2 unless HRC mode is on.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::compat::{self, Compat};
use theta_preflop::mttstacks::{auto_shape, Generator, GeneratorSettings};

#[test]
fn auto_shape_stays_within_the_typed_limit() {
    // One chip and 100000 chips against an average of 1000: the estimate is near 5.8.
    let active = [100, 10_000_000];
    let estimate = auto_shape(&active, 1000.0);
    assert!(estimate > 5.0, "{estimate}");

    compat::set(Compat::Hrc);
    let g = Generator::new(&active, &GeneratorSettings { average: Some(1000.0), players: Some(10), compat: theta_preflop::compat::mode(), ..Default::default() }).unwrap();
    assert_eq!((g.shape, g.auto_shape), (estimate, true));

    compat::set(Compat::Fixed);
    // Outside HRC mode the field's chips (average x players) must exceed the active table's (100,001 chips): 200
    // players at 1,000 each. The shape estimate depends on the average only.
    let g = Generator::new(&active, &GeneratorSettings { average: Some(1000.0), players: Some(200), compat: theta_preflop::compat::mode(), ..Default::default() }).unwrap();
    assert_eq!((g.shape, g.auto_shape), (2.0, true));
    let stacks = g.stacks(&active, &mut || 0.0).unwrap();
    let typed = Generator::new(&active, &GeneratorSettings { average: Some(1000.0), players: Some(200), shape: Some(2.0), compat: theta_preflop::compat::mode(), ..Default::default() }).unwrap();
    assert_eq!(stacks, typed.stacks(&active, &mut || 0.0).unwrap());
    // An estimate below the limit is kept as it is.
    let table = [150_000, 90_000, 60_000];
    let g = Generator::new(&table, &GeneratorSettings { compat: theta_preflop::compat::mode(), ..Default::default() }).unwrap();
    assert_eq!(g.shape, auto_shape(&table, 1000.0));
}
