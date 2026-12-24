//! Payout ladders: a standard ladder for a field (when the real one is not known yet) and the
//! reader of a pasted lobby payout table (the owner, 2026-12-17; ROADMAP "GTO Wizard-style ICM setup").
//!
//! **Real ladders always win.** A lobby's or a results page's ladder is exact; the standard one is
//! for a field whose ladder is not published yet, and for a Day 1 flight (below).
//!
//! **Standard ladder** ([`standard`]): `round(entries x paid_share)` places paid ([`DEFAULT_PAID_SHARE`]
//! 12.5 %, WSOP events [`WSOP_PAID_SHARE`] 15 %), the whole prize pool paid out. Its shape was fitted to
//! three real ladders (2025 WSOP Paradise $25K Super Main, 2,891 entries; 2026 WSOP Paradise $10K
//! GGMillion$, 1,866; a CoinPoker 6-max, 717 entries; `fixtures/gtow/icm/`), in log error per place:
//! - the final table (places 1-9) in fixed ratios to 9th place, [`FINAL_TABLE`] (the three ladders'
//!   mean: 1st is about 11 times 9th, 2nd 7 times);
//! - from 10th on, `min + (p9 - min) x ((9/i)^a - (9/n)^a) / (1 - (9/n)^a)` with `a` = [`TAIL_POWER`],
//!   which falls to the min cash at the last place paid;
//! - the min cash is twice the average buy-in (prize pool / entries), as all three ladders pay, but at
//!   most half of an even share (`pool / paid / 2`) so a field that pays many places stays decreasing, and
//!   where that would still pay more than the 9th place the pool leaves (few entries, many paid) every place from
//!   9th on pays the same;
//! - 9th place is what makes the sum the prize pool (the sum is linear in it);
//! - places from 10th on are paid in bands as lobbies do (10-11, 12-15, then bands of 8 up to 79th,
//!   then bands of about a quarter of the first place of the band), each band the mean of the curve
//!   over its places, so the band keeps its share of the pool;
//! - every prize but 1st is rounded to a unit of 1/100 of the min cash's leading power of ten
//!   (a $21,600 min cash: $100 steps), and 1st takes what rounding left so the sum is the pool.
//!
//! With 9 or fewer paid, the ladder is the first places of [`FINAL_TABLE`] scaled to the pool (3 paid:
//! 48 / 31 / 21 %).
//!
//! **Multi-flight events** (the owner's rule): a Day 1 flight is its own tournament: that flight's entries
//! and a standard ladder of that flight's prize pool, whether or not making Day 2 is a cash. From Day 2
//! on the field is all flights together, with the combined prize pool and the real ladder.
//!
//! **Pasted ladders** ([`parse_lobby`]): one place or a range of places per line, then the prize:
//! `1  $1,234,567`, `10-12  $40,000`, `13 - 15: €12.500,00`, `1st  1,000 USDT`, `4th-6th\t$900`,
//! `7,250` (comma as the separator), `1 | 25%` (a share of the prize pool, which must then be given).
//! Lines without a place first (headers, notes) are skipped. Any currency sign or code; thousands
//! separators `,` `.` `'` or a space; the decimal separator is the last `.` or `,` when both appear,
//! or a lone one followed by other than 3 digits (`12,50`, `1234.5`); a lone separator followed by
//! exactly 3 digits is a thousands separator (`1.234` = 1234, `1,234` = 1234). The places must run
//! from 1 without gaps or overlaps; lines may come in any order.

/// The owner's default share of the field paid (2026-12-17).
pub const DEFAULT_PAID_SHARE: f64 = 0.125;
/// WSOP events pay 15 % of the field.
pub const WSOP_PAID_SHARE: f64 = 0.15;
/// Final-table prizes as multiples of 9th place (the mean of the three fitted real ladders).
pub const FINAL_TABLE: [f64; 9] = [11.3, 7.2, 5.05, 3.7, 2.77, 2.07, 1.57, 1.19, 1.0];
/// Power of the curve from 10th place to the min cash.
pub const TAIL_POWER: f64 = 1.15;
/// Min cash in average buy-ins (prize pool / entries).
pub const MIN_CASH_BUYINS: f64 = 2.0;

/// Most entries a standard ladder is made for: it has one prize per place.
pub const MOST_ENTRIES: usize = 10_000_000;

/// Places paid for `entries` at `paid_share`: the share rounded to the nearest place, at least 1, at
/// most `entries`.
pub fn places_paid(entries: usize, paid_share: f64) -> usize {
    ((entries as f64 * paid_share).round() as usize).clamp(1, entries.max(1))
}

/// The smooth curve (before bands and rounding): `paid` prizes summing to `pool`.
fn curve(entries: usize, pool: f64, paid: usize) -> Vec<f64> {
    if paid <= FINAL_TABLE.len() {
        let w = &FINAL_TABLE[..paid];
        let sum: f64 = w.iter().sum();
        return w.iter().map(|x| pool * x / sum).collect();
    }
    let min = (MIN_CASH_BUYINS * pool / entries as f64).min(0.5 * pool / paid as f64);
    let z = libm::pow(9.0 / paid as f64, TAIL_POWER);
    let tail: Vec<f64> = (10..=paid).map(|i| (libm::pow(9.0 / i as f64, TAIL_POWER) - z) / (1.0 - z)).collect();
    // pool = p9 * (sum FT + sum tail) + min * sum (1 - tail)
    let p9 = (pool - min * tail.iter().map(|t| 1.0 - t).sum::<f64>()) / (FINAL_TABLE.iter().sum::<f64>() + tail.iter().sum::<f64>());
    if p9 < min {
        // Few entries paying many places (WSOP's 15 % with 64 to 77 entries): two buy-ins from 10th on would pay more
        // than the 9th place the pool leaves. Every place from 9th on then pays the same.
        let p9 = pool / (FINAL_TABLE.iter().sum::<f64>() + (paid - 9) as f64);
        return FINAL_TABLE.iter().map(|r| p9 * r).chain(std::iter::repeat_n(p9, paid - 9)).collect();
    }
    FINAL_TABLE.iter().map(|r| p9 * r).chain(tail.iter().map(|t| min + (p9 - min) * t)).collect()
}

/// The bands of a standard ladder from 10th place on: (first place, last place), 1-based.
fn standard_bands(paid: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 10;
    while start <= paid {
        let size = match start {
            s if s < 12 => 2,
            s if s < 16 => 4,
            s if s < 80 => 8,
            s => ((s as f64 / 4.0 / 5.0).round() as usize * 5).max(5),
        };
        let end = (start + size - 1).min(paid);
        out.push((start, end));
        start = end + 1;
    }
    out
}

/// A standard ladder: `places_paid(entries, paid_share)` prizes from 1st down, summing to `prize_pool`
/// (module docs).
pub fn standard(entries: usize, prize_pool: f64, paid_share: f64) -> Result<Vec<f64>, String> {
    if entries == 0 {
        return Err("entries must be at least 1".into());
    }
    if entries > MOST_ENTRIES {
        return Err(format!("{entries} entries are too many (at most {MOST_ENTRIES})"));
    }
    if !(prize_pool.is_finite() && prize_pool > 0.0) {
        return Err("the prize pool must be a positive number".into());
    }
    if !(paid_share.is_finite() && paid_share > 0.0 && paid_share <= 1.0) {
        return Err("the share paid must be above 0 and at most 1 (0.125 = 12.5 %)".into());
    }
    let paid = places_paid(entries, paid_share);
    let mut p = curve(entries, prize_pool, paid);
    for (a, b) in standard_bands(paid) {
        let mean = p[a - 1..b].iter().sum::<f64>() / (b + 1 - a) as f64;
        p[a - 1..b].iter_mut().for_each(|x| *x = mean);
    }
    if paid > 1 {
        let min = p[paid - 1];
        // Steps of 10^k; below 1 by multiplying with 10^-k (0.1 is not exact in binary: 21.2, not 21.200000000000003).
        let k = libm::log10(min).floor() as i32 - 2;
        for x in p.iter_mut().skip(1) {
            *x = if k >= 0 { (*x / 10f64.powi(k)).round() * 10f64.powi(k) } else { (*x * 10f64.powi(-k)).round() / 10f64.powi(-k) };
        }
        let rest: f64 = p[1..].iter().sum();
        p[0] = prize_pool - rest;
    } else {
        p[0] = prize_pool;
    }
    Ok(p)
}

/// Runs of equal prizes from 1st down: (first place, last place, prize), 1-based.
pub fn bands(payouts: &[f64]) -> Vec<(usize, usize, f64)> {
    let mut out: Vec<(usize, usize, f64)> = Vec::new();
    for (i, &p) in payouts.iter().enumerate() {
        match out.last_mut() {
            Some(last) if last.2 == p => last.1 = i + 1,
            _ => out.push((i + 1, i + 1, p)),
        }
    }
    out
}

/// Reads an amount in any lobby notation (module docs); `None` if there is no number.
fn amount(text: &str) -> Option<(f64, bool)> {
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '|' || c == ':' || c == '=' || c == '\t');
    let start = t.find(|c: char| c.is_ascii_digit())?;
    // Digits with their separators: a space separates thousands only between digit groups.
    let bytes: Vec<char> = t[start..].chars().collect();
    let mut raw = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_digit() || c == '.' || c == ',' || c == '\'' || c == '’' {
            raw.push(c);
        } else if (c == ' ' || c == '\u{a0}' || c == '\u{202f}')
            && raw.chars().last().is_some_and(|d| d.is_ascii_digit())
            && bytes.len() >= i + 4
            && bytes[i + 1..i + 4].iter().all(|d| d.is_ascii_digit())
            && bytes.get(i + 4).is_none_or(|d| !d.is_ascii_digit())
        {
            // "1 234 567": a space between groups of three
        } else {
            break;
        }
        i += 1;
    }
    let rest: String = bytes[i..].iter().collect();
    let percent = rest.trim_start().starts_with('%');
    let raw = raw.trim_end_matches(['.', ',', '\'', '’']).replace(['\'', '’'], "");
    let last_dot = raw.rfind('.');
    let last_comma = raw.rfind(',');
    let number = match (last_dot, last_comma) {
        (Some(d), Some(c)) => {
            let (dec, thou) = if d > c { ('.', ',') } else { (',', '.') };
            raw.replace(thou, "").replace(dec, ".")
        }
        (Some(p), None) | (None, Some(p)) => {
            let sep = raw.as_bytes()[p] as char;
            let after = raw.len() - p - 1;
            let count = raw.matches(sep).count();
            if count > 1 || (after == 3 && !raw.starts_with('0')) {
                raw.replace(sep, "")
            } else {
                raw.replace(sep, ".")
            }
        }
        (None, None) => raw,
    };
    number.parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| (x, percent))
}

/// A place at the start of a line: "1", "1st", "1.", "#1", "10-12", "10 – 12", "4th-6th", "10 to 12".
/// Returns (first, last, rest of the line).
fn places(line: &str) -> Option<(usize, usize, &str)> {
    let t = line.trim_start().trim_start_matches('#');
    let num = |s: &str| -> Option<(usize, usize)> {
        let n = s.chars().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 || n > 6 {
            return None;
        }
        let v: usize = s[..n].parse().ok()?;
        let mut used = n;
        for suf in ["st", "nd", "rd", "th", "ST", "ND", "RD", "TH"] {
            if s[used..].starts_with(suf) {
                used += 2;
                break;
            }
        }
        Some((v, used))
    };
    let (a, mut used) = num(t)?;
    // A thousands group right after the place ("1,234" alone on a line) is no place: a number in groups of three with
    // no other digits on the line (a count of entries, a prize pool).
    {
        let mut r = &t[used..];
        let mut groups = 0;
        while let Some(sep) = r.chars().next().filter(|c| matches!(c, ',' | '.' | '\'' | '’')) {
            let digits = r[sep.len_utf8()..].chars().take_while(char::is_ascii_digit).count();
            if digits != 3 {
                break;
            }
            r = &r[sep.len_utf8() + 3..];
            groups += 1;
        }
        if groups > 0 && !r.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let mut b = a;
    let after = &t[used..];
    let trimmed = after.trim_start();
    let skip = after.len() - trimmed.len();
    for dash in ["-", "–", "—", "to "] {
        if let Some(r) = trimmed.strip_prefix(dash) {
            let r2 = r.trim_start();
            if let Some((v, u)) = num(r2) {
                b = v;
                used += skip + dash.len() + (r.len() - r2.len()) + u;
            }
            break;
        }
    }
    let mut rest = &t[used..];
    // "1." / "1)" / "1:" after the place
    rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')).unwrap_or(rest);
    let word = rest.trim_start();
    for w in ["place", "Place", "PLACE", "places", "Places"] {
        if let Some(r) = word.strip_prefix(w) {
            rest = r;
            break;
        }
    }
    // The prize must be separated from the place (a digit right after it is part of a number).
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some((a, b, rest))
}

/// Reads a pasted lobby payout table into one prize per place, 1st first (module docs). `prize_pool`
/// turns percentages into amounts.
pub fn parse_lobby(text: &str, prize_pool: Option<f64>) -> Result<Vec<f64>, String> {
    let mut rows: Vec<(usize, usize, f64)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let Some((a, b, rest)) = places(line) else { continue };
        let Some((value, percent)) = amount(rest) else { continue };
        if a == 0 || b < a {
            continue; // not a place range (a date, a note)
        }
        let value = if percent {
            let pool = prize_pool.ok_or_else(|| format!("line {}: a percentage needs the prize pool", n + 1))?;
            pool * value / 100.0
        } else {
            value
        };
        rows.push((a, b, value));
    }
    if rows.is_empty() {
        return Err("no payout lines: each line needs the place (1, 1st, 10-12) and then the prize".into());
    }
    rows.sort_by_key(|r| r.0);
    let mut out = Vec::new();
    for &(a, b, v) in &rows {
        if a != out.len() + 1 {
            return Err(if a <= out.len() {
                format!("place {a} appears twice")
            } else {
                format!("places {} to {} are missing", out.len() + 1, a - 1)
            });
        }
        out.extend(std::iter::repeat_n(v, b + 1 - a));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn standard_pays_the_share_and_the_pool() {
        for &(entries, pool, share) in &[
            (2891usize, 70_106_750.0, WSOP_PAID_SHARE),
            (1866, 18_978_000.0, WSOP_PAID_SHARE),
            (717, 7499.45, DEFAULT_PAID_SHARE),
            (1000, 100_000.0, DEFAULT_PAID_SHARE),
            (45, 4500.0, DEFAULT_PAID_SHARE),
            (9, 900.0, DEFAULT_PAID_SHARE),
            (8000, 8_000_000.0, DEFAULT_PAID_SHARE),
            (100, 1000.0, 0.5),
            (3, 30.0, 1.0),
        ] {
            let p = standard(entries, pool, share).unwrap();
            assert_eq!(p.len(), places_paid(entries, share), "{entries}");
            assert_eq!(p.len(), ((entries as f64 * share).round() as usize).max(1));
            assert!(close(p.iter().sum::<f64>(), pool), "{entries}: {} vs {pool}", p.iter().sum::<f64>());
            assert!(p.windows(2).all(|w| w[0] >= w[1]), "{entries}: not decreasing {:?}", &p[..p.len().min(20)]);
            assert!(p.iter().all(|&x| x > 0.0));
        }
        assert_eq!(places_paid(1000, DEFAULT_PAID_SHARE), 125);
        assert_eq!(places_paid(1000, WSOP_PAID_SHARE), 150);
        assert_eq!(places_paid(4, DEFAULT_PAID_SHARE), 1);
        assert_eq!(standard(4, 400.0, DEFAULT_PAID_SHARE).unwrap(), vec![400.0]);
    }

    #[test]
    fn standard_is_close_to_real_ladders() {
        // 2026 WSOP Paradise $10K GGMillion$ (1,866 entries, 281 paid): 1st $5,038,000, 9th $447,900, min $41,000.
        let p = standard(1866, 18_978_000.0, WSOP_PAID_SHARE).unwrap();
        assert_eq!(p.len(), 280);
        let avg = 18_978_000.0 / 1866.0;
        assert!((p[0] / avg - 265.5).abs() < 30.0, "1st {}", p[0] / avg);
        assert!((p[8] / avg - 23.6).abs() < 3.0, "9th {}", p[8] / avg);
        assert!((p[p.len() - 1] / avg - 2.0).abs() < 0.3, "min {}", p[p.len() - 1] / avg);
        // banded from 10th: 10-11, 12-15, 16-23
        assert_eq!(p[9], p[10]);
        assert_ne!(p[10], p[11]);
        assert_eq!(p[11], p[14]);
        assert_eq!(p[15], p[22]);
        let b = bands(&p);
        assert_eq!(&b[9..11].iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), &[(10, 11), (12, 15)]);
    }

    #[test]
    fn standard_rejects_bad_input() {
        assert!(standard(0, 100.0, 0.125).is_err());
        assert!(standard(10, 0.0, 0.125).is_err());
        assert!(standard(10, 100.0, 0.0).is_err());
        assert!(standard(10, 100.0, 1.5).is_err());
    }

    #[test]
    fn parses_lobby_formats() {
        let ladder = |t: &str| parse_lobby(t, None).unwrap();
        assert_eq!(ladder("1  $1,234,567\n2  $800,000\n3-4  $500,000"), vec![1_234_567.0, 800_000.0, 500_000.0, 500_000.0]);
        assert_eq!(ladder("Place\tPrize\n1\t$10,000\n2\t$6,000\n3\t$4,000"), vec![10_000.0, 6_000.0, 4_000.0]);
        assert_eq!(ladder("1,1234567\n2,765432.10\n"), vec![1_234_567.0, 765_432.1]);
        assert_eq!(ladder("1st Place: €12.500,00\n2nd Place: €7.250,50\n3rd - 4th: €1.000"), vec![12_500.0, 7_250.5, 1_000.0, 1_000.0]);
        assert_eq!(ladder("1. 1 234 567 ₽\n2. 600 000 ₽"), vec![1_234_567.0, 600_000.0]);
        assert_eq!(ladder("#1 | 1,282.00 USDT\n#2 | 921.28 USDT\n#3 to 4 | 662.03 USDT"), vec![1282.0, 921.28, 662.03, 662.03]);
        assert_eq!(ladder("1 CHF 1'234'000\n2 CHF 600'000"), vec![1_234_000.0, 600_000.0]);
        assert_eq!(ladder("10-12  $40,000\n1  $100,000\n2 - 9  $50,000"), [vec![100_000.0], vec![50_000.0; 8], vec![40_000.0; 3]].concat());
        assert_eq!(ladder("1 – 2\t£1,000.50\n3—3 £500"), vec![1000.5, 1000.5, 500.0]);
        assert_eq!(ladder("1 12,50\n2 7.5"), vec![12.5, 7.5]);
        assert_eq!(ladder("1) 5000 (50%)\n2) 3000\n3) 2000"), vec![5000.0, 3000.0, 2000.0]);
        assert_eq!(ladder("1\t1.234\n2\t0.567"), vec![1234.0, 0.567]);
        // percentages of a given prize pool
        assert_eq!(parse_lobby("1 50%\n2 30 %\n3 20%", Some(1000.0)).unwrap(), vec![500.0, 300.0, 200.0]);
        assert!(parse_lobby("1 50%", None).unwrap_err().contains("prize pool"));
        // gaps, overlaps, nothing
        assert!(parse_lobby("1 100\n3 50", None).unwrap_err().contains("missing"));
        assert!(parse_lobby("1 100\n1 50", None).unwrap_err().contains("twice"));
        assert!(parse_lobby("Prize pool $1,000\nno places here", None).is_err());
    }
}
