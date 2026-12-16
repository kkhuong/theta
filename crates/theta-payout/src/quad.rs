//! Numerical routines HRC takes from the open-source jquantlib 0.2.4
//! (a Java port of QuantLib): the non-adaptive Gauss-Kronrod integrator
//! (QUADPACK's QNG: 21, 43 and 87 point rules), the error function (fdlibm's
//! `erf`) and the cumulative normal distribution. Used by the MTT ICM model.
//!
//! The tables below are generated from the library's own constants.
#![allow(clippy::excessive_precision, clippy::approx_constant)]

use crate::jmath;

const EPSILON: f64 = f64::EPSILON;

const X1: [f64; 5] = [
    0.9739065285171717, 0.8650633666889845, 0.6794095682990244, 0.4333953941292472,
    0.14887433898163122,
];
const W10: [f64; 5] = [
    0.06667134430868814, 0.1494513491505806, 0.21908636251598204, 0.26926671930999635,
    0.29552422471475287,
];
const X2: [f64; 5] = [
    0.9956571630258081, 0.9301574913557082, 0.7808177265864169, 0.5627571346686047,
    0.2943928627014602,
];
const W21A: [f64; 5] = [
    0.032558162307964725, 0.07503967481091996, 0.10938715880229764, 0.13470921731147334,
    0.14773910490133849,
];
const W21B: [f64; 6] = [
    0.011694638867371874, 0.054755896574351995, 0.0931254545836976, 0.12349197626206584,
    0.14277593857706009, 0.1494455540029169,
];
const X3: [f64; 11] = [
    0.999333360901932, 0.9874334029080889, 0.9548079348142663, 0.9001486957483283,
    0.8251983149831141, 0.732148388989305, 0.6228479705377252, 0.4994795740710565,
    0.36490166134658075, 0.2222549197766013, 0.07465061746138332,
];
const W43A: [f64; 10] = [
    0.016296734289666565, 0.0375228761208695, 0.05469490205825544, 0.06735541460947808,
    0.07387019963239395, 0.005768556059769796, 0.027371890593248842, 0.04656082691042883,
    0.06174499520144257, 0.07138726726869339,
];
const W43B: [f64; 12] = [
    0.001844477640212414, 0.010798689585891651, 0.021895363867795427, 0.032597463975345686,
    0.04216313793519181, 0.050741939600184575, 0.05837939554261925, 0.06474640495144589,
    0.06956619791235648, 0.07282444147183322, 0.07450775101417512, 0.07472214751740301,
];
const X4: [f64; 22] = [
    0.9999029772627293, 0.9979898959866788, 0.9921754978606873, 0.9813581635727128,
    0.9650576238583847, 0.9431676131336706, 0.9158064146855072, 0.8832216577713164,
    0.8457107484624157, 0.8035576580352309, 0.7570057306854956, 0.7062732097873218,
    0.6515894665011779, 0.5932233740579611, 0.531493605970832, 0.46676362304202285,
    0.3994248478592188, 0.3298748771061883, 0.25850355920216156, 0.18569539656834666,
    0.11184221317990747, 0.03735212339461987,
];
const W87A: [f64; 21] = [
    0.008148377384149173, 0.018761438201562824, 0.027347451050052287, 0.03367770731163793,
    0.036935099820427905, 0.0028848724302115306, 0.013685946022712702, 0.02328041350288831,
    0.03087249761171336, 0.03569363363941877, 9.152833452022414e-4, 0.005399280219300471,
    0.01094767960111893, 0.016298731696787336, 0.021081568889203834, 0.025370969769253827,
    0.029189697756475754, 0.03237320246720279, 0.034783098950365146, 0.03641222073135179,
    0.037253875503047706,
];
const W87B: [f64; 23] = [
    2.7414556376207234e-4, 0.0018071241550579428, 0.0040968692827591646, 0.006758290051847379,
    0.009549957672201646, 0.012329447652244854, 0.015010447346388952, 0.01754896798624319,
    0.019938037786440887, 0.022194935961012286, 0.024339147126000805, 0.026374505414839208,
    0.0282869107887712, 0.030052581128092695, 0.03164675137143993, 0.033050413419978504,
    0.034255099704226064, 0.03526241266015668, 0.0360769896228887, 0.03669860449845609,
    0.037120549269832576, 0.03733422875193504, 0.037361073762679026,
];

fn rescale_error(err: f64, result_abs: f64, result_asc: f64) -> f64 {
    let mut err = err.abs();
    if result_asc != 0.0 && err != 0.0 {
        let scale = jmath::pow(200.0 * err / result_asc, 1.5);
        err = if scale < 1.0 { result_asc * scale } else { result_asc };
    }
    if result_abs > f64::from_bits(1) / (50.0 * EPSILON) {
        let min_err = 50.0 * EPSILON * result_abs;
        if min_err > err {
            err = min_err;
        }
    }
    err
}

/// Integral of `f` over `[a, b]` by nested Gauss-Kronrod rules, stopping at
/// the first whose error estimate is below either accuracy
/// (`GaussKronrodNonAdaptive.op`).
pub fn integrate(f: &dyn Fn(f64) -> f64, a: f64, b: f64, absolute_accuracy: f64, relative_accuracy: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    if b < a {
        return -integrate(f, b, a, absolute_accuracy, relative_accuracy);
    }
    let (mut fv1, mut fv2, mut fv3, mut fv4) = ([0.0; 5], [0.0; 5], [0.0; 5], [0.0; 5]);
    let mut savfun = [0.0; 21];
    let half_length = 0.5 * (b - a);
    let center = 0.5 * (b + a);
    let f_center = f(center);
    let mut res10 = 0.0;
    let mut res21 = W21B[5] * f_center;
    let mut res_abs = W21B[5] * f_center.abs();
    for k in 0..5 {
        let abscissa = half_length * X1[k];
        let fval1 = f(center + abscissa);
        let fval2 = f(center - abscissa);
        let fval = fval1 + fval2;
        res10 += W10[k] * fval;
        res21 += W21A[k] * fval;
        res_abs += W21A[k] * (fval1.abs() + fval2.abs());
        savfun[k] = fval;
        fv1[k] = fval1;
        fv2[k] = fval2;
    }
    for k in 0..5 {
        let abscissa = half_length * X2[k];
        let fval1 = f(center + abscissa);
        let fval2 = f(center - abscissa);
        let fval = fval1 + fval2;
        res21 += W21B[k] * fval;
        res_abs += W21B[k] * (fval1.abs() + fval2.abs());
        savfun[k + 5] = fval;
        fv3[k] = fval1;
        fv4[k] = fval2;
    }
    let mut result = res21 * half_length;
    res_abs *= half_length;
    let mean = 0.5 * res21;
    let mut resasc = W21B[5] * (f_center - mean).abs();
    for k in 0..5 {
        resasc += W21A[k] * ((fv1[k] - mean).abs() + (fv2[k] - mean).abs())
            + W21B[k] * ((fv3[k] - mean).abs() + (fv4[k] - mean).abs());
    }
    let mut err = rescale_error((res21 - res10) * half_length, res_abs, resasc);
    resasc *= half_length;
    let done = |err: f64, result: f64| err < absolute_accuracy || err < relative_accuracy * result.abs();
    if done(err, result) {
        return result;
    }
    let mut res43 = W43B[11] * f_center;
    for k in 0..10 {
        res43 += savfun[k] * W43A[k];
    }
    for k in 0..11 {
        let abscissa = half_length * X3[k];
        let fval = f(center + abscissa) + f(center - abscissa);
        res43 += fval * W43B[k];
        savfun[k + 10] = fval;
    }
    result = res43 * half_length;
    err = rescale_error((res43 - res21) * half_length, res_abs, resasc);
    if done(err, result) {
        return result;
    }
    let mut res87 = W87B[22] * f_center;
    for k in 0..21 {
        res87 += savfun[k] * W87A[k];
    }
    for k in 0..22 {
        let abscissa = half_length * X4[k];
        res87 += W87B[k] * (f(center + abscissa) + f(center - abscissa));
    }
    res87 * half_length
}

/// fdlibm's `erf`, as in `org.jquantlib.math.ErrorFunction`.
pub fn erf(x: f64) -> f64 {
    const ERX: f64 = 0.8450629f32 as f64;
    let ax = x.abs();
    if ax < 0.84375 {
        if ax < 3.7252902984e-9 {
            return if ax < 8.0e-323 { 0.125 * (8.0 * x + 1.0270333367641007 * x) } else { x + 0.1283791670955126 * x };
        }
        let z = x * x;
        let r = 0.12837916709551256 + z * (-0.3250421072470015 + z * (-0.02848174957559851 + z * (-0.005770270296489442 + z * (-2.3763016656650163e-5))));
        let s = 1.0 + z * (0.39791722395915535 + z * (0.0650222499887673 + z * (0.005081306281875766 + z * (1.3249473800432164e-4 + z * (-3.960228278775368e-6)))));
        let y = r / s;
        return x + x * y;
    }
    if ax < 1.25 {
        let s = ax - 1.0;
        let p = -0.0023621185607526594 + s * (0.41485611868374833 + s * (-0.3722078760357013 + s * (0.31834661990116175 + s * (-0.11089469428239668 + s * (0.035478304325618236 + s * (-0.002166375594868791))))));
        let q = 1.0 + s * (0.10642088040084423 + s * (0.540397917702171 + s * (0.07182865441419627 + s * (0.12617121980876164 + s * (0.01363708391202905 + s * (0.011984499846799107))))));
        return if x >= 0.0 { ERX + p / q } else { -ERX - p / q };
    }
    if ax >= 6.0 {
        return if x >= 0.0 { 1.0 - EPSILON } else { EPSILON - 1.0 };
    }
    let s = 1.0 / (ax * ax);
    let (r, big_s) = if ax < 2.85714285714285 {
        (
            -0.009864944034847148 + s * (-0.6938585727071818 + s * (-10.558626225323291 + s * (-62.375332450326006 + s * (-162.39666946257347 + s * (-184.60509290671104 + s * (-81.2874355063066 + s * (-9.814329344169145))))))),
            1.0 + s * (19.651271667439257 + s * (137.65775414351904 + s * (434.56587747522923 + s * (645.3872717332679 + s * (429.00814002756783 + s * (108.63500554177944 + s * (6.570249770319282 + s * (-0.0604244152148581)))))))),
        )
    } else {
        (
            -0.0098649429247001 + s * (-0.799283237680523 + s * (-17.757954917754752 + s * (-160.63638485582192 + s * (-637.5664433683896 + s * (-1025.0951316110772 + s * (-483.5191916086514)))))),
            1.0 + s * (30.33806074348246 + s * (325.7925129965739 + s * (1536.729586084437 + s * (3199.8582195085955 + s * (2553.0504064331644 + s * (474.52854120695537 + s * (-22.44095244658582))))))),
        )
    };
    let r = jmath::exp(-ax * ax - 0.5625 + r / big_s);
    if x >= 0.0 { 1.0 - r / ax } else { r / ax - 1.0 }
}

/// Standard normal density (`NormalDistribution.op`).
pub fn normal_density(x: f64) -> f64 {
    let exponent = -0.5 * x * x;
    if exponent <= -690.0 { 0.0 } else { 0.3989422804014327 * jmath::exp(exponent) }
}

/// Standard normal distribution function, with an asymptotic expansion in
/// the far left tail (`CumulativeNormalDistribution.op`).
pub fn normal_cdf(z: f64) -> f64 {
    let mut result = 0.5 * (1.0 + erf(z * 0.7071067811865476));
    if result <= 1.0e-8 {
        let mut sum = 1.0;
        let zsqr = z * z;
        let (mut i, mut g, mut a) = (1.0, 1.0, f64::MAX);
        loop {
            let last = a;
            let x = (4.0 * i - 3.0) / zsqr;
            let y = x * ((4.0 * i - 1.0) / zsqr);
            a = g * (x - y);
            sum -= a;
            g *= y;
            i += 1.0;
            a = a.abs();
            if !(last > a && a >= (sum * EPSILON).abs()) {
                break;
            }
        }
        result = -normal_density(z) / z * sum;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrates_smooth_functions() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-10;
        assert!(close(integrate(&|x| x * x, 0.0, 3.0, 1e-10, 1e-10), 9.0));
        assert!(close(integrate(&|x: f64| x.sin(), 0.0, std::f64::consts::PI, 1e-10, 1e-10), 2.0));
        assert!(close(integrate(&|x: f64| x.exp(), 1.0, 0.0, 1e-10, 1e-10), 1.0 - std::f64::consts::E));
        assert_eq!(integrate(&|x| x, 2.0, 2.0, 1e-10, 1e-10), 0.0);
    }

    #[test]
    fn normal_distribution() {
        assert!((normal_cdf(0.0) - 0.5).abs() < 1e-15);
        assert!((normal_cdf(1.959963984540054) - 0.975).abs() < 1e-12);
        assert!((normal_cdf(-1.0) + normal_cdf(1.0) - 1.0).abs() < 1e-15);
        // Far tail uses the asymptotic series.
        assert!((normal_cdf(-8.0) / 6.220960574271785e-16 - 1.0).abs() < 1e-9);
        assert!((erf(0.5) - 0.5204998778130465).abs() < 1e-15);
        assert!((erf(1.0) - 0.8427007929497149).abs() < 1e-15);
        assert!((erf(-3.0) + 0.9999779095030014).abs() < 1e-15);
    }
}
