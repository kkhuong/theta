// Right: "0 5 0". rustc 1.97.0 makes "3 5 3" of it at opt-level 1, s and z, and at 3 with 64 codegen units and an incremental build: "the raised level does
// not say its ante" (Some(None)) is what it reads where there is no such level (None). It is `theta_study::spots::blinds::ante_is_said`, made small.
#[inline(never)]
fn said(a: f64, n: Option<Option<f64>>, needed: bool) -> u8 {
    if a < 0.0 && needed {
        return 2;
    }
    if n == Some(None) {
        return 3;
    }
    if a > 0.0 || n.flatten().is_some_and(|x| x > 0.0) {
        return std::hint::black_box(5);
    }
    0
}

#[inline(never)]
fn with(a: f64) -> u8 {
    said(a, None, false)
}

#[inline(never)]
fn next(a: f64, n: Option<Option<f64>>) -> u8 {
    said(a, n, true)
}

fn main() {
    let a = std::hint::black_box(0.0);
    println!("{} {} {}", with(a), next(a, Some(Some(3.0))), next(a, None));
}
