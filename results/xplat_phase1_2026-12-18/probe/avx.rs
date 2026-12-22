#[inline(never)]
fn axpy(a: f32, x: &[f32], y: &mut [f32]) { for (y, &x) in y.iter_mut().zip(x) { *y = a.mul_add(x, *y); } }
#[inline(never)]
fn sum8(x: &[f32], y: &mut [f32]) { for (y, &x) in y.iter_mut().zip(x) { *y = *y * 0.5 + x; } }
fn main() {
    let x: Vec<f32> = (0..1024).map(|i| i as f32 * 0.37).collect();
    let mut y: Vec<f32> = (0..1024).map(|i| i as f32 * 0.11).collect();
    axpy(1.0001, &x, &mut y);
    sum8(&x, &mut y);
    let h = y.iter().fold(0u64, |h, v| h.wrapping_mul(31).wrapping_add(v.to_bits() as u64));
    println!("hash {h:x}");
}
