//! What a device's double-float arithmetic must return, for every GPU backend (Metal `gpu_df.metal`, CubeCL
//! `gpu_df_cube`): the inputs, and why a result is wrong. A backend runs its own `df_add`, `df_mul`, `df_mulf` on
//! [`PRODUCT_INPUTS`] and passes the (hi, lo) pairs here.
//!
//! Products need their own case besides the sums: where the compiler may contract `*` with a later `-` (CubeCL's CUDA
//! backend; turning fast math off is not enough), the renormalisation `s - p` of a product `p = a * b` becomes
//! `s - (exact a * b)` and the product's error term is counted twice. Forming `p` with `fma(a, b, 0)` prevents it.


/// Factors whose f32 squares are inexact: 1 + 2^-12 (its square ties) and three ordinary values.
pub const PRODUCT_INPUTS: [f32; 4] = [1.000_244_1, 1.1, 0.7, 3.333_333_3];

/// One backend's results for a factor `y`: `df_mul(y, y)`, `df_mulf(y, y)` and `df_add(1, y * y)` with the product
/// taken in f32, each as (hi, lo).
#[derive(Clone, Copy, Debug)]
pub struct Products {
    pub mul: (f32, f32),
    pub mulf: (f32, f32),
    pub sum_of_product: (f32, f32),
}

fn exact((hi, lo): (f32, f32), want: f64) -> bool {
    hi as f64 + lo as f64 == want
}

/// Why the sum 1 + 1000 x 2^-30 came back wrong (`None`: it is exact).
pub fn sum_fault(s: (f32, f32)) -> Option<String> {
    (!exact(s, 1.0 + 1000.0 * (-30f64).exp2())).then(|| format!("the device's compiler breaks double-float sums ({} + {:e})", s.0, s.1))
}

/// Why the products of `y` came back wrong (`None`: they are right). `mul` and `mulf` must be exact (a 48-bit product
/// fits the pair). An f32 product fed to a sum may enter it rounded, or exact where the compiler contracts it;
/// anything else is a broken sum.
pub fn product_fault(y: f32, r: Products) -> Option<String> {
    let square = y as f64 * y as f64;
    if !exact(r.mul, square) || !exact(r.mulf, square) {
        return Some(format!("the device's compiler breaks double-float products ({y} squared: {:?}, {:?})", r.mul, r.mulf));
    }
    // A sum of 1 and a 48-bit product may need more bits than the pair holds: within 2^-46 of either.
    let s = r.sum_of_product.0 as f64 + r.sum_of_product.1 as f64;
    let near = |want: f64| (s - want).abs() <= want * (-46f64).exp2();
    if !near(1.0 + (y * y) as f64) && !near(1.0 + square) {
        return Some(format!("the device's compiler breaks double-float sums of products (1 + {y} squared: {:?})", r.sum_of_product));
    }
    None
}

/// Assert a backend's products on every input (`run`: the backend's results for one factor).
#[cfg(test)]
pub(crate) fn check_df_products(run: impl Fn(f32) -> Result<Products, theta_runtime::error::Error>) {
    for y in PRODUCT_INPUTS {
        assert_eq!(product_fault(y, run(y).unwrap()), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_sum(a: f32, b: f32) -> (f32, f32) {
        let s = a + b;
        let bb = s - a;
        (s, (a - (s - bb)) + (b - bb))
    }

    /// y * y in double-float; `contracted`: the renormalisation's `s - p` fused with the product, as a GPU compiler
    /// may do.
    fn square(y: f32, contracted: bool) -> (f32, f32) {
        let p = y * y;
        let e = y.mul_add(y, -p);
        let s = p + e;
        let back = if contracted { (-y).mul_add(y, s) } else { s - p };
        (s, e - back)
    }

    #[test]
    fn df_products_pass_and_a_contracted_product_fails() {
        check_df_products(|y| Ok(Products { mul: square(y, false), mulf: square(y, false), sum_of_product: two_sum(1.0, y * y) }));
        for y in PRODUCT_INPUTS {
            let good = Products { mul: square(y, false), mulf: square(y, false), sum_of_product: two_sum(1.0, y * y) };
            assert!(product_fault(y, Products { mul: square(y, true), ..good }).is_some(), "mul, {y}");
            assert!(product_fault(y, Products { mulf: square(y, true), ..good }).is_some(), "mulf, {y}");
            let lost = (1.0 + y * y, 0.0);
            if lost != good.sum_of_product {
                assert!(product_fault(y, Products { sum_of_product: lost, ..good }).is_some(), "sum of a product, {y}");
            }
        }
        assert!(sum_fault((1.0, 0.0)).is_some());
    }
}
