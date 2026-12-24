//! Java's ways of writing numbers and JSON, as far as HRC's library files,
//! result units and exports use them: `Double.toString`, `String.format` with
//! `%.nf`, `DecimalFormat`, and Gson's pretty printer.

/// Shortest decimal digits of a positive finite number and the position of
/// the decimal point: the value is `0.d1d2d3.. * 10^exp`.
///
/// `shortest` is Rust's shortest form (`{:e}`) and `exact` the exact value
/// (`{:.N e}` with enough digits). Where the exact value lies midway between
/// two shortest forms that both read back as the number, Java takes the one
/// with the even last digit and Rust the upper one.
fn shortest_digits(
    shortest: &str,
    exact: &str,
    reads_back: impl Fn(&str) -> bool,
) -> (Vec<u8>, i32) {
    let (mantissa, exp) = shortest.split_once('e').expect("exponent");
    let mut d: Vec<u8> = mantissa
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    let all: Vec<u8> = exact
        .split_once('e')
        .expect("exponent")
        .0
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    let n = d.len();
    let midway = all.len() > n && all[n] == 5 && all[n + 1..].iter().all(|&b| b == 0);
    if midway && d[n - 1] % 2 == 1 && d[..n] != all[..n] {
        // Rust rounded up to an odd digit; the exact digits cut off are the even neighbour.
        let down: String = all[..n].iter().map(|&b| (b + b'0') as char).collect();
        if reads_back(&format!("{}.{}e{}", &down[..1], &down[1..], exp)) {
            d = all[..n].to_vec();
        }
    }
    (d, exp.parse::<i32>().expect("exponent") + 1)
}

fn digits(x: f64) -> (Vec<u8>, i32) {
    shortest_digits(&format!("{:e}", x), &format!("{:.780e}", x), |s| {
        s.parse::<f64>() == Ok(x)
    })
}

/// `Double.toString`: the shortest digits that identify the value, written
/// plainly from 0.001 up to 10^7 and as `d.dddE±n` elsewhere.
pub fn double_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x.is_infinite() {
        return format!("{sign}Infinity");
    }
    if x == 0.0 {
        return format!("{sign}0.0");
    }
    let (d, exp) = digits(x.abs());
    layout(sign, &d, exp)
}

/// `Float.toString`: the same with the shortest digits that identify the float.
pub fn float_to_string(x: f32) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x.is_infinite() {
        return format!("{sign}Infinity");
    }
    if x == 0.0 {
        return format!("{sign}0.0");
    }
    let a = x.abs();
    let (d, exp) = shortest_digits(&format!("{:e}", a), &format!("{:.120e}", a), |s| {
        s.parse::<f32>() == Ok(a)
    });
    layout(sign, &d, exp)
}

fn layout(sign: &str, d: &[u8], exp: i32) -> String {
    let text = |ds: &[u8]| ds.iter().map(|&b| (b + b'0') as char).collect::<String>();
    if (-2..=7).contains(&exp) {
        // 0.001 <= |x| < 10^7
        if exp <= 0 {
            format!("{sign}0.{}{}", "0".repeat((-exp) as usize), text(d))
        } else {
            let e = exp as usize;
            if d.len() <= e {
                format!("{sign}{}{}.0", text(d), "0".repeat(e - d.len()))
            } else {
                format!("{sign}{}.{}", text(&d[..e]), text(&d[e..]))
            }
        }
    } else {
        let frac = if d.len() > 1 {
            text(&d[1..])
        } else {
            "0".into()
        };
        format!("{sign}{}.{}E{}", d[0], frac, exp - 1)
    }
}

/// `String.format("%.{prec}f", x)` (with `plus`, `"%+.{prec}f"`).
///
/// Java rounds the shortest decimal form of the double half up, not its exact
/// value: 0.125 becomes "0.13" and 1.005 becomes "1.01".
pub fn fixed(x: f64, prec: usize, plus: bool) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    // Java: negative when Double.compare(x, 0.0) == -1, which includes -0.0.
    let sign = if x.is_sign_negative() {
        "-"
    } else if plus {
        "+"
    } else {
        ""
    };
    if x.is_infinite() {
        return format!("{sign}Infinity");
    }
    let (mut d, mut exp) = if x == 0.0 {
        (vec![0], 1)
    } else {
        digits(x.abs())
    };
    // Keep `exp + prec` digits, rounding half up on the next one.
    let keep = exp + prec as i32;
    if keep < 0 {
        d = vec![0];
        exp = 1;
    } else if (keep as usize) < d.len() {
        let up = d[keep as usize] >= 5;
        d.truncate(keep as usize);
        if up {
            let mut i = d.len();
            loop {
                if i == 0 {
                    d.insert(0, 1);
                    exp += 1;
                    break;
                }
                i -= 1;
                if d[i] == 9 {
                    d[i] = 0;
                } else {
                    d[i] += 1;
                    break;
                }
            }
        }
    }
    let mut int = String::new();
    let mut frac = String::new();
    for i in 0..exp.max(0) as usize {
        int.push((d.get(i).copied().unwrap_or(0) + b'0') as char);
    }
    if int.is_empty() {
        int.push('0');
    }
    for i in 0..prec {
        let at = exp + i as i32;
        let digit = if at < 0 {
            0
        } else {
            d.get(at as usize).copied().unwrap_or(0)
        };
        frac.push((digit + b'0') as char);
    }
    if prec == 0 {
        format!("{sign}{int}")
    } else {
        format!("{sign}{int}.{frac}")
    }
}

/// A `java.text.DecimalFormat` of the shapes HRC uses, with English symbols:
/// one integer digit, `min_frac..=max_frac` fraction digits, optionally a
/// percentage, and a prefix for positive numbers (`"+0.00;-0.00"`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecimalFormat {
    pub min_frac: usize,
    pub max_frac: usize,
    pub percent: bool,
    pub plus: bool,
}

impl DecimalFormat {
    /// Reads a pattern such as `"0.0#"`, `"0%"`, `"0.00000"` or `"+0.00;-0.00"`.
    pub fn new(pattern: &str) -> Self {
        let positive = pattern.split(';').next().unwrap_or("");
        let frac = positive.split_once('.').map(|(_, f)| f).unwrap_or("");
        DecimalFormat {
            min_frac: frac.bytes().filter(|&b| b == b'0').count(),
            max_frac: frac.bytes().filter(|&b| b == b'0' || b == b'#').count(),
            percent: positive.ends_with('%'),
            plus: positive.starts_with('+'),
        }
    }

    /// `format(double)`: rounds the exact value half to even.
    pub fn format(&self, x: f64) -> String {
        if x.is_nan() {
            return "NaN".into();
        }
        let suffix = if self.percent { "%" } else { "" };
        let x = if self.percent { x * 100.0 } else { x };
        let sign = if x.is_sign_negative() {
            "-"
        } else if self.plus {
            "+"
        } else {
            ""
        };
        if x.is_infinite() {
            return format!("{sign}\u{221e}{suffix}");
        }
        // The JDK's own slip: a number below 0.001 whose shortest form is a
        // single 5 right after the last kept digit (0.0005 to three places)
        // is treated as an exact tie and goes to zero, though the double is
        // above it. Everything else is rounded on its exact value. HRC mode
        // only ([`theta_preflop::compat`]); fixed, that number is rounded on its
        // exact value too.
        let lone_five = theta_preflop::compat::hrc() && x != 0.0 && x.abs() < 1e-3 && {
            let (d, exp) = digits(x.abs());
            d == [5] && -exp == self.max_frac as i32
        };
        let mut body = format!(
            "{:.*}",
            self.max_frac,
            if lone_five { 0.0 } else { x.abs() }
        );
        if self.max_frac > 0 {
            let dot = body.find('.').expect("fraction");
            while body.len() - dot - 1 > self.min_frac && body.ends_with('0') {
                body.pop();
            }
            if body.ends_with('.') {
                body.pop();
            }
        }
        format!("{sign}{body}{suffix}")
    }
}

/// A string as Gson writes it (HTML-safe, its default).
pub fn gson_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON tree as Gson holds it when it writes HRC's library files.
#[derive(Debug, Clone, PartialEq)]
pub enum Gson {
    Str(String),
    /// A `Double` field: written as `Double.toString` writes it ("60.0").
    Double(f64),
    /// An `Integer` or `Long`.
    Int(i64),
    /// A number or literal already spelled as Gson writes it: a `Float`, a
    /// number read from a file (Gson keeps its text), `true`, `null`.
    Raw(String),
    Arr(Vec<Gson>),
    /// Members in the order of the Java fields.
    Obj(Vec<(String, Gson)>),
}

impl Gson {
    /// Gson's pretty-printed form: two spaces, `"key": value`.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(0, true, &mut out);
        out
    }

    /// Gson's compact form.
    pub fn compact(&self) -> String {
        let mut out = String::new();
        self.write(0, false, &mut out);
        out
    }

    fn write(&self, depth: usize, pretty: bool, out: &mut String) {
        let indent = |n: usize, out: &mut String| {
            if pretty {
                out.push('\n');
                for _ in 0..n {
                    out.push_str("  ");
                }
            }
        };
        match self {
            Gson::Str(s) => out.push_str(&gson_string(s)),
            Gson::Double(x) => out.push_str(&double_to_string(*x)),
            Gson::Int(x) => out.push_str(&x.to_string()),
            Gson::Raw(text) => out.push_str(text),
            Gson::Arr(a) if a.is_empty() => out.push_str("[]"),
            Gson::Obj(o) if o.is_empty() => out.push_str("{}"),
            Gson::Arr(a) => {
                out.push('[');
                for (i, e) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    indent(depth + 1, out);
                    e.write(depth + 1, pretty, out);
                }
                indent(depth, out);
                out.push(']');
            }
            Gson::Obj(o) => {
                out.push('{');
                for (i, (k, e)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    indent(depth + 1, out);
                    out.push_str(&gson_string(k));
                    out.push_str(if pretty { ": " } else { ":" });
                    e.write(depth + 1, pretty, out);
                }
                indent(depth, out);
                out.push('}');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // The literal is the exact midpoint between two eight-digit forms, which is the case under test.
    #[allow(clippy::excessive_precision)]
    fn doubles() {
        assert_eq!(double_to_string(60.0), "60.0");
        assert_eq!(double_to_string(37.04), "37.04");
        assert_eq!(double_to_string(0.001), "0.001");
        assert_eq!(double_to_string(0.0001), "1.0E-4");
        assert_eq!(double_to_string(1.0e7), "1.0E7");
        assert_eq!(double_to_string(9999999.0), "9999999.0");
        assert_eq!(double_to_string(-1.25e-10), "-1.25E-10");
        assert_eq!(double_to_string(123456.789), "123456.789");
        // Midway between two eight-digit forms: Java writes the even one.
        assert_eq!(float_to_string(4437.65625), "4437.6562");
        assert_eq!(float_to_string(34.5), "34.5");
    }

    #[test]
    fn fixed_rounds_the_shortest_form_half_up() {
        assert_eq!(fixed(0.125, 2, false), "0.13");
        assert_eq!(fixed(1.005, 2, false), "1.01");
        assert_eq!(fixed(-0.004, 2, true), "-0.00");
        assert_eq!(fixed(99.995, 2, true), "+100.00");
        assert_eq!(fixed(0.5, 0, false), "1");
        assert_eq!(fixed(1234.5, 0, true), "+1235");
        assert_eq!(fixed(0.0, 3, false), "0.000");
        assert_eq!(fixed(0.00049, 3, false), "0.000");
    }

    #[test]
    fn decimal_formats() {
        assert_eq!(DecimalFormat::new("0.##").format(2.5), "2.5");
        assert_eq!(DecimalFormat::new("0.##").format(3.0), "3");
        assert_eq!(DecimalFormat::new("0.0#").format(3.0), "3.0");
        assert_eq!(DecimalFormat::new("0%").format(0.125), "12%");
        assert_eq!(DecimalFormat::new("0%").format(0.135), "14%");
        assert_eq!(DecimalFormat::new("+0.00;-0.00").format(0.125), "+0.12");
        assert_eq!(DecimalFormat::new("+0.00;-0.00").format(-1.0), "-1.00");
        assert_eq!(DecimalFormat::new("0.00").format(0.005), "0.01");
        assert_eq!(DecimalFormat::new("0.000").format(0.0005), "0.000");
        assert_eq!(DecimalFormat::new("0.000").format(0.0015), "0.002");
    }
}
