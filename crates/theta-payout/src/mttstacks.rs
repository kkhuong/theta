//! The stacks at the other tables of a tournament, as HRC's wizard page
//! "MTT Stacks" makes them up (`jE`, its dialog "Generate MTT Stacks" `jF`
//! with the settings `hS`/`hT`) and the page's discrepancy warnings.
//!
//! The generator spreads the chips that are not on the active table over the
//! other players along a log-normal distribution: player `i` of `n` gets the
//! quantile `(i + 1) / (n + 1)` of `LogNormal(1, shape)`, and all are scaled
//! so that their mean is the average the settings imply. HRC takes the
//! quantiles from Commons Math, which has no closed form for them and solves
//! `cdf(x) = p` with Brent's method to an absolute accuracy of 1e-9; the same
//! steps are taken here, so the stacks are HRC's up to the last bits of
//! `exp` and `log` (Commons Math's `FastMath` rounds one case in ten
//! differently from fdlibm, which is what is used here).

use crate::jmath;

// ---------------------------------------------------------------------------
// Commons Math 3.6.1: `LogNormalDistribution`, `Erf`, `Gamma`, `BrentSolver`
// ---------------------------------------------------------------------------

/// `Gamma.logGamma(0.5)` as Commons Math computes it.
const LOG_GAMMA_HALF: f64 = f64::from_bits(4603330624632627645);

/// `ContinuedFraction.evaluate` for the fraction of `Gamma.regularizedGammaQ(a, x)`.
fn gamma_fraction(a: f64, x: f64, epsilon: f64, max_iterations: usize) -> Result<f64, String> {
    const SMALL: f64 = 1e-50;
    let get_a = |n: usize| 2.0 * n as f64 + 1.0 - a + x;
    let get_b = |n: usize| n as f64 * (a - n as f64);
    let mut h_prev = get_a(0);
    if h_prev.abs() <= SMALL {
        h_prev = SMALL;
    }
    let mut d_prev = 0.0;
    let mut c_prev = h_prev;
    let mut h_n = h_prev;
    let mut n = 1;
    while n < max_iterations {
        let (an, bn) = (get_a(n), get_b(n));
        let mut d_n = an + bn * d_prev;
        if d_n.abs() <= SMALL {
            d_n = SMALL;
        }
        let mut c_n = an + bn / c_prev;
        if c_n.abs() <= SMALL {
            c_n = SMALL;
        }
        d_n = 1.0 / d_n;
        let delta = c_n * d_n;
        h_n = h_prev * delta;
        if !h_n.is_finite() {
            return Err("the continued fraction diverges".into());
        }
        if (delta - 1.0).abs() < epsilon {
            break;
        }
        d_prev = d_n;
        c_prev = c_n;
        h_prev = h_n;
        n += 1;
    }
    if n >= max_iterations {
        return Err("the continued fraction does not converge".into());
    }
    Ok(h_n)
}

/// `Gamma.regularizedGammaP(0.5, x, 1e-15, 10000)`.
fn gamma_p_half(x: f64) -> Result<f64, String> {
    const A: f64 = 0.5;
    const EPSILON: f64 = 1e-15;
    const MAX: usize = 10000;
    if x.is_nan() || x < 0.0 {
        return Ok(f64::NAN);
    }
    if x == 0.0 {
        return Ok(0.0);
    }
    let factor = || jmath::exp(-x + A * jmath::ln(x) - LOG_GAMMA_HALF);
    if x >= A + 1.0 {
        // 1 - regularizedGammaQ.
        let fraction = 1.0 / gamma_fraction(A, x, EPSILON, MAX)?;
        return Ok(1.0 - factor() * fraction);
    }
    let mut n = 0.0;
    let mut an = 1.0 / A;
    let mut sum = an;
    while (an / sum).abs() > EPSILON && n < MAX as f64 && sum < f64::INFINITY {
        n += 1.0;
        an *= x / (A + n);
        sum += an;
    }
    if n >= MAX as f64 {
        return Err("the series does not converge".into());
    }
    Ok(if sum.is_infinite() { 1.0 } else { factor() * sum })
}

/// `Erf.erf`.
fn erf(x: f64) -> Result<f64, String> {
    if x.abs() > 40.0 {
        return Ok(if x > 0.0 { 1.0 } else { -1.0 });
    }
    let p = gamma_p_half(x * x)?;
    Ok(if x < 0.0 { -p } else { p })
}

/// `LogNormalDistribution(scale, shape)`.
struct LogNormal {
    scale: f64,
    shape: f64,
}

impl LogNormal {
    fn cdf(&self, x: f64) -> Result<f64, String> {
        if x <= 0.0 {
            return Ok(0.0);
        }
        let dev = jmath::ln(x) - self.scale;
        if dev.abs() > 40.0 * self.shape {
            return Ok(if dev < 0.0 { 0.0 } else { 1.0 });
        }
        Ok(0.5 + 0.5 * erf(dev / (self.shape * std::f64::consts::SQRT_2))?)
    }

    /// `AbstractRealDistribution.inverseCumulativeProbability`: the bracket
    /// from Chebyshev's inequality, then `BrentSolver` with an absolute
    /// accuracy of 1e-9.
    fn quantile(&self, p: f64) -> Result<f64, String> {
        if !(0.0..=1.0).contains(&p) {
            return Err(format!("{p} is not a probability"));
        }
        if p == 0.0 {
            return Ok(0.0);
        }
        if p == 1.0 {
            return Ok(f64::INFINITY);
        }
        let s2 = self.shape * self.shape;
        let mu = jmath::exp(self.scale + s2 / 2.0);
        let sig = (libm::expm1(s2) * jmath::exp(2.0 * self.scale + s2)).sqrt();
        let lower = 0.0;
        let upper = if mu.is_finite() && sig.is_finite() {
            mu + sig * (p / (1.0 - p)).sqrt()
        } else {
            let mut upper = 1.0;
            while self.cdf(upper)? < p {
                upper *= 2.0;
            }
            upper
        };
        brent(&|x| Ok(self.cdf(x)? - p), lower, upper, 1e-9)
    }
}

/// `BrentSolver(absoluteAccuracy).solve(Integer.MAX_VALUE, f, min, max)`:
/// relative accuracy 1e-14, function value accuracy 1e-15.
fn brent(f: &dyn Fn(f64) -> Result<f64, String>, min: f64, max: f64, absolute: f64) -> Result<f64, String> {
    const RELATIVE: f64 = 1e-14;
    const VALUE: f64 = 1e-15;
    let initial = min + 0.5 * (max - min);
    if !(min < initial && initial < max) {
        return Err("the solver's interval is empty".into());
    }
    let y_initial = f(initial)?;
    if y_initial.abs() <= VALUE {
        return Ok(initial);
    }
    let y_min = f(min)?;
    if y_min.abs() <= VALUE {
        return Ok(min);
    }
    let (lo, hi, f_lo, f_hi) = if y_initial * y_min < 0.0 {
        (min, initial, y_min, y_initial)
    } else {
        let y_max = f(max)?;
        if y_max.abs() <= VALUE {
            return Ok(max);
        }
        if y_initial * y_max < 0.0 {
            (initial, max, y_initial, y_max)
        } else {
            return Err("the solver's interval does not bracket a root".into());
        }
    };
    let (mut a, mut fa, mut b, mut fb) = (lo, f_lo, hi, f_hi);
    let (mut c, mut fc) = (a, fa);
    let mut d = b - a;
    let mut e = d;
    loop {
        if fc.abs() < fb.abs() {
            a = b;
            b = c;
            c = a;
            fa = fb;
            fb = fc;
            fc = fa;
        }
        let tol = 2.0 * RELATIVE * b.abs() + absolute;
        let m = 0.5 * (c - b);
        // `Precision.equals(fb, 0.0)`: within one unit in the last place of zero.
        if m.abs() <= tol || fb.abs() <= f64::from_bits(1) {
            return Ok(b);
        }
        if e.abs() < tol || fa.abs() <= fb.abs() {
            d = m;
            e = d;
        } else {
            let mut s = fb / fa;
            let (mut p, mut q);
            if a == c {
                p = 2.0 * m * s;
                q = 1.0 - s;
            } else {
                q = fa / fc;
                let r = fb / fc;
                p = s * (2.0 * m * q * (q - r) - (b - a) * (r - 1.0));
                q = (q - 1.0) * (r - 1.0) * (s - 1.0);
            }
            if p > 0.0 {
                q = -q;
            } else {
                p = -p;
            }
            s = e;
            e = d;
            if p >= 1.5 * m * q - (tol * q).abs() || p >= (0.5 * s * q).abs() {
                d = m;
                e = d;
            } else {
                d = p / q;
            }
        }
        a = b;
        fa = fb;
        if d.abs() > tol {
            b += d;
        } else if m > 0.0 {
            b += tol;
        } else {
            b -= tol;
        }
        fb = f(b)?;
        if (fb > 0.0 && fc > 0.0) || (fb <= 0.0 && fc <= 0.0) {
            c = a;
            fc = fa;
            d = b - a;
            e = d;
        }
    }
}

// ---------------------------------------------------------------------------
// The generator
// ---------------------------------------------------------------------------

/// `DoubleStream.sum()`: Kahan summation as the JDK does it (with the plain
/// sum as the answer when the compensated one is not a number).
fn stream_sum(values: &[f64]) -> f64 {
    let (mut sum, mut compensation, mut simple) = (0.0f64, 0.0f64, 0.0f64);
    for &v in values {
        simple += v;
        let y = v - compensation;
        let t = sum + y;
        compensation = (t - sum) - y;
        sum = t;
    }
    let total = sum - compensation;
    if total.is_nan() && simple.is_infinite() {
        simple
    } else {
        total
    }
}

/// `DoubleStream.average()`.
pub fn stream_average(values: &[f64]) -> f64 {
    stream_sum(values) / values.len() as f64
}

/// The settings of HRC's "Generate MTT Stacks" dialog (`hT`), chips in hundredths.
#[derive(Debug, Clone, PartialEq)]
pub struct Generator {
    /// "Remaining Players": everybody left in the tournament, the active table included.
    pub players: i64,
    /// "Total Chips" in hundredths, if that is what was entered ...
    pub total_chips: Option<i64>,
    /// ... or "Chip Avg." in chips. Entering one clears the other.
    pub average: Option<f64>,
    /// "Shape" of the log-normal distribution, 0 to 2; 0 gives every player the average.
    pub shape: f64,
    /// "Auto Shape": `shape` was estimated from the active table.
    pub auto_shape: bool,
    /// "Randomize": a random sample instead of the quantiles.
    pub randomize: bool,
}

/// What the user typed into the dialog (`Generator::new`'s input): every field left `None` is untouched
/// (the dialog's own default).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GeneratorSettings {
    /// The chips of the tournament structure, in hundredths, if it has any (the page opens with them).
    pub structure_chips: Option<i64>,
    /// "Total Chips" typed, in hundredths (clears `average`).
    pub total_chips: Option<i64>,
    /// "Chip Avg." typed, in chips (clears `total_chips`).
    pub average: Option<f64>,
    /// "Remaining Players" typed.
    pub players: Option<i64>,
    /// "Shape" typed (`None`: "Auto Shape").
    pub shape: Option<f64>,
    /// "Randomize".
    pub randomize: bool,
    /// HRC mode keeps HRC's automatic shape above 2.
    pub compat: crate::Compat,
}

/// Most players of a generated field.
pub const MOST_PLAYERS: i64 = 1_000_000;

impl Generator {
    /// `hT.a()`: the average stack of the tournament, in chips.
    pub fn average(&self) -> f64 {
        match self.average {
            Some(average) if average > 0.0 => average,
            _ => self.total() as f64 / self.players as f64 / 100.0,
        }
    }

    /// `hT.a()` returning a long: all chips of the tournament, in hundredths.
    pub fn total(&self) -> i64 {
        match self.total_chips {
            Some(total) if total > 0 => total,
            _ => jmath::round(100.0 * self.average() * self.players as f64),
        }
    }

    /// The settings of the dialog for an active table once the user has
    /// typed what is given, in the dialog's order: "Total Chips" or "Chip
    /// Avg." (entering one clears the other), "Remaining Players", "Shape"
    /// (`None`: "Auto Shape").
    ///
    /// The page opens with the chips of the tournament structure if it has
    /// any (`structure_chips`) and else with the active table's average
    /// (`jE.setVisible`); the dialog then derives the number of players
    /// (`hS`'s constructor), and so does typing a total (`hS.a(int, Object)`). `compat`: HRC mode keeps
    /// HRC's automatic shape above 2.
    pub fn new(active: &[i64], typed: &GeneratorSettings) -> Result<Self, String> {
        let GeneratorSettings { structure_chips, total_chips, average, players, shape, randomize, compat } = *typed;
        let n = active.len() as i64;
        if n == 0 {
            return Err("the active table has no stacks".into());
        }
        if total_chips.is_some() && average.is_some() {
            return Err("give the total chips or the chip average, not both (HRC's dialog keeps one of them)".into());
        }
        let sum: i64 = active.iter().sum();
        // `LongStream.average() / 100.0`.
        let active_average = sum as f64 / n as f64 / 100.0;
        let implied = |total: i64| jmath::round(total as f64 / 100.0 / active_average);
        let mut g = Generator { players: -1, total_chips: None, average: None, shape: -1.0, auto_shape: true, randomize };
        // The page, then the dialog's constructor.
        match structure_chips {
            Some(chips) => g.total_chips = Some(chips),
            None => g.average = Some(active_average),
        }
        match (g.average.filter(|&a| a > 0.0), g.total_chips) {
            (Some(_), _) => g.players = 2 * n,
            (None, Some(total)) if total >= sum => g.players = implied(total).max(n) as i32 as i64,
            _ => {
                // Fewer chips than the active table holds: twice its players at its average.
                g.players = 2 * n;
                g.total_chips = None;
                g.average = Some(active_average);
            }
        }
        // What the user types.
        if let Some(total) = total_chips {
            g.total_chips = Some(total);
            g.average = None;
            g.players = if total == sum { n } else { implied(total).max(n + 1) as i32 as i64 };
        }
        if let Some(average) = average {
            g.average = Some(average);
            g.total_chips = None;
        }
        if let Some(players) = players {
            g.players = players;
        }
        // Every player gets a stack in the answer: a total a thousand times too large must not ask for billions of them.
        if g.players > MOST_PLAYERS {
            return Err(format!("Remaining Players: {} are too many (at most {MOST_PLAYERS}); check the total chips", g.players));
        }
        // The dialog's checks (`hS.d()`).
        if g.players <= n {
            return Err(format!("Remaining Players must be more than the {n} players of the active table"));
        }
        if let Some(total) = g.total_chips {
            // HRC compares hundredths with a hundredth of the chips (`active_average / 100`), so it passes almost
            // any total, and fewer chips than the table holds gave the other tables negative stacks. Fixed: the
            // total must exceed the table's chips.
            let table = if compat.is_hrc() { active_average / 100.0 * n as f64 } else { sum as f64 };
            if (total as f64 - table).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return Err("Total Chips is too small".into());
            }
        }
        if let Some(average) = g.average {
            let table = if compat.is_hrc() { active_average / 100.0 * n as f64 } else { sum as f64 };
            if (100.0 * average * g.players as f64 - table).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return Err("Chip Avg. is too small".into());
            }
        }
        match shape {
            Some(shape) => {
                if !(0.0..=2.0).contains(&shape) {
                    return Err("Shape must be between 0 and 2".into());
                }
                g.shape = shape;
                g.auto_shape = false;
            }
            // HRC takes the estimate as it is, also above 2, the limit of a shape typed in; outside
            // HRC mode (`compat`) it is held to that limit.
            None => {
                let shape = auto_shape(active, g.average());
                g.shape = if compat.is_hrc() { shape } else { shape.min(2.0) };
            }
        }
        Ok(g)
    }

    /// The stacks of the players at the other tables in chips, largest first
    /// (the dialog's OK, `jE`): each gets the average of what the active
    /// table leaves, shaped by the distribution. With `randomize`, `gaussian`
    /// supplies standard normal numbers (HRC draws them from a generator it
    /// seeds from the clock).
    pub fn stacks(&self, active: &[i64], gaussian: &mut dyn FnMut() -> f64) -> Result<Vec<f64>, String> {
        let n = active.len();
        let chips: Vec<f64> = active.iter().map(|&s| s as f64 / 100.0).collect();
        let active_average = stream_average(&chips);
        let others = self.players - n as i64;
        if others <= 0 {
            return Err("no players at other tables".into());
        }
        let average = (self.total() as f64 / 100.0 - active_average * n as f64) / others as f64;
        let others = others as usize;
        if self.shape <= 0.0 {
            return Ok(vec![average; others]);
        }
        let distribution = LogNormal { scale: 1.0, shape: self.shape };
        let mut values = Vec::with_capacity(others);
        for i in 0..others {
            values.push(if self.randomize {
                jmath::exp(distribution.scale + distribution.shape * gaussian())
            } else {
                distribution.quantile((i as f64 + 1.0) / (others + 1) as f64)?
            });
        }
        let mean = stream_average(&values);
        let mut stacks: Vec<f64> = values.iter().map(|v| v / mean * average).collect();
        // `Double.compare`, descending; the sort is stable.
        stacks.sort_by(|a, b| b.total_cmp(a));
        Ok(stacks)
    }
}

/// "Auto Shape" (`hS.a()`): the root mean square of the active stacks' log
/// distance from the tournament's average stack.
pub fn auto_shape(active: &[i64], average: f64) -> f64 {
    let log_average = jmath::ln(average);
    let squares: Vec<f64> = active
        .iter()
        .map(|&s| {
            let d = jmath::ln(s as f64 / 100.0) - log_average;
            d * d
        })
        .collect();
    stream_average(&squares).sqrt()
}

/// What the page says about the stacks and bounties (`jE.b()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discrepancy {
    /// "Stacks: There is a big discrepancy between the global average stack and the active table. .."
    Stacks,
    /// "Bounties: There is a big discrepancy between the global average bounty and the active table. .."
    Bounties,
}

impl Discrepancy {
    pub fn message(self) -> &'static str {
        match self {
            Discrepancy::Stacks => {
                "Stacks: There is a big discrepancy between the global average stack and the active table. Make sure that this is intended."
            }
            Discrepancy::Bounties => {
                "Bounties: There is a big discrepancy between the global average bounty and the active table. Make sure that this is intended."
            }
        }
    }
}

/// The numbers of the page's summary table (`hU`): chips in chips.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// Average stack of the active table.
    pub active_average: f64,
    /// Average stack of the other tables (0 without any).
    pub other_average: f64,
    /// Average stack of the whole tournament.
    pub total_average: f64,
}

pub fn summary(active: &[i64], others: &[f64]) -> Summary {
    let sum: i64 = active.iter().sum();
    Summary {
        active_average: sum as f64 / active.len() as f64 / 100.0,
        other_average: if others.is_empty() { 0.0 } else { stream_average(others) },
        total_average: (stream_sum(others) + sum as f64 / 100.0) / (others.len() + active.len()) as f64,
    }
}

/// The page's warning, if any: the average stack of the tournament and of
/// the active table more than 30% apart; else, in a progressive knockout
/// with other tables, the average bounties more than 50% apart.
/// `bounties` are the active table's and the average at the other tables
/// (`None`: taken to be the active table's).
pub fn discrepancy(active: &[i64], others: &[f64], bounties: Option<(&[f64], Option<f64>)>) -> Option<Discrepancy> {
    let s = summary(active, others);
    let apart = |a: f64, b: f64| a.max(b) / a.min(b) - 1.0;
    if apart(s.active_average, s.total_average) > 0.3 {
        return Some(Discrepancy::Stacks);
    }
    if let Some((table, other)) = bounties {
        if !others.is_empty() && !table.is_empty() {
            let own = stream_average(table);
            if apart(own, other.unwrap_or(own)) > 0.5 {
                return Some(Discrepancy::Bounties);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_of_the_log_normal() {
        let d = LogNormal { scale: 1.0, shape: 0.5 };
        // The median is e.
        assert!((d.quantile(0.5).unwrap() - std::f64::consts::E).abs() < 2e-9);
        for p in [0.01, 0.2, 0.77, 0.999] {
            let x = d.quantile(p).unwrap();
            assert!((d.cdf(x).unwrap() - p).abs() < 1e-9, "{p}");
        }
        assert!((erf(0.5).unwrap() - 0.5204998778130465).abs() < 1e-15);
        assert!((erf(-2.0).unwrap() + 0.9953222650189527).abs() < 1e-15);
    }

    #[test]
    fn generator() {
        let active = [150_000, 90_000, 60_000];
        // 30 players and a million chips: the others share what the table leaves.
        let g = Generator::new(&active, &GeneratorSettings { total_chips: Some(100_000_000), players: Some(30), shape: Some(0.6), ..Default::default() }).unwrap();
        let stacks = g.stacks(&active, &mut || 0.0).unwrap();
        assert_eq!(stacks.len(), 27);
        let total: f64 = stacks.iter().sum();
        assert!((total - (1_000_000.0 - 3000.0)).abs() < 1e-6, "{total}");
        assert!(stacks.windows(2).all(|w| w[0] >= w[1]));
        // Shape 0: everybody the same.
        let flat = Generator::new(&active, &GeneratorSettings { average: Some(1500.0), players: Some(10), shape: Some(0.0), ..Default::default() }).unwrap();
        assert_eq!(flat.stacks(&active, &mut || 0.0).unwrap(), vec![(15000.0 - 3000.0) / 7.0; 7]);
        // Defaults: twice the table's players at the table's average, and the shape from the table.
        let auto = Generator::new(&active, &GeneratorSettings::default()).unwrap();
        assert_eq!((auto.players, auto.average(), auto.auto_shape), (6, 1000.0, true));
        assert!(auto.shape > 0.3 && auto.shape < 0.5, "{}", auto.shape);
        assert!(Generator::new(&active, &GeneratorSettings { players: Some(3), ..Default::default() }).is_err());
        assert!(Generator::new(&active, &GeneratorSettings { shape: Some(2.5), ..Default::default() }).is_err());
        // A structure with a million chips: 1000 players at the table's average.
        let preset = Generator::new(&active, &GeneratorSettings { structure_chips: Some(100_000_000), ..Default::default() }).unwrap();
        assert_eq!((preset.players, preset.total()), (1000, 100_000_000));
    }

    #[test]
    fn warnings() {
        let active = [100_000, 100_000];
        assert_eq!(discrepancy(&active, &[1000.0, 1100.0], None), None);
        assert_eq!(discrepancy(&active, &[5000.0, 5000.0], None), Some(Discrepancy::Stacks));
        assert_eq!(discrepancy(&active, &[1000.0], Some((&[10.0, 10.0], Some(20.0)))), Some(Discrepancy::Bounties));
        assert_eq!(discrepancy(&active, &[1000.0], Some((&[10.0, 10.0], None))), None);
        assert_eq!(discrepancy(&active, &[], Some((&[10.0, 10.0], Some(20.0)))), None);
    }
}
