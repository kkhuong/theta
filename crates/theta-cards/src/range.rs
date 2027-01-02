//! Preflop ranges: parsing and formatting.
//!
//! Ported from HRC classes `lP` (169-class parser), `lQ` (1326-combo parser)
//! and `lO` (formatters). A [`Range`] holds one frequency in `0..=1` per hand
//! class; a combo range holds one weight per hole-card combo.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::{said, Fault};

use crate::cards::{cards_to_string, rank_index, RANK_CHARS};
use crate::hands::{
    class_index, class_name, class_weight, combos, is_pair, is_suited, NUM_CLASSES, NUM_COMBOS,
};

pub type Range = [f32; NUM_CLASSES];

pub(crate) const ALLOWED: &str = "0123456789TJQKAsodchx.%-+,;: ][/@";

/// Shared input clean-up of both parsers. `None` if under 75% of the input
/// survives, which HRC treats as "not a range".
pub(crate) fn clean(input: &str) -> Option<String> {
    // Line breaks become separators; runs of commas collapse to one.
    let mut s = String::new();
    let mut in_fast = false;
    for c in input.chars() {
        if c == '\n' || c == '\r' {
            if !in_fast {
                s.push_str(", ");
            }
            in_fast = true;
        } else {
            in_fast = false;
            s.push(c);
        }
    }
    let mut t = String::new();
    for c in s.chars() {
        if !(c == ',' && t.ends_with(',')) {
            t.push(c);
        }
    }
    let kept: String = t.chars().filter(|c| ALLOWED.contains(*c)).collect();
    let (kept_len, input_len) = (kept.encode_utf16().count(), input.encode_utf16().count());
    if (kept_len as f32) / (input_len as f32) < 0.75 {
        return None;
    }
    // ": " -> ":" so a weight stays attached to its hand.
    let mut out = String::new();
    let mut after_colon = false;
    for c in kept.chars() {
        if c == ' ' && after_colon {
            continue;
        }
        after_colon = c == ':';
        out.push(c);
    }
    Some(out)
}

/// `AK-A8` as Pio reads it, suited and offsuit: `AKs-A8s,AKo-A8o`, a weight behind it on both; `AK@25` likewise.
pub(crate) fn both_suitings(text: String) -> String {
    let c: Vec<char> = text.chars().collect();
    let ends = |k: usize| k >= c.len() || ",; [".contains(c[k]);
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let starts = i == 0 || ",; ]".contains(c[i - 1]);
        let dash = starts
            && i + 5 <= c.len()
            && [0, 1, 3, 4].iter().all(|k| is_rank(c[i + k]))
            && c[i + 2] == '-'
            && c[i] == c[i + 3]
            && c[i + 1] != c[i]
            && c[i + 4] != c[i]
            && (ends(i + 5) || c[i + 5] == ':');
        // `AK@25`, as AK alone is both.
        let share = starts && i + 3 <= c.len() && is_rank(c[i]) && is_rank(c[i + 1]) && c[i] != c[i + 1] && c[i + 2] == '@';
        if share {
            let end = (i + 3..).find(|&k| ends(k)).unwrap_or(c.len());
            let (hand, weight): (String, String) = (c[i..i + 2].iter().collect(), c[i + 2..end].iter().collect());
            // A share that is no number stays as it was typed, for the message.
            if weight[1..].parse::<f32>().is_ok() {
                out.push_str(&format!("{hand}s{weight},{hand}o{weight}"));
                i = end;
                continue;
            }
        }
        if !dash {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let end = (i + 5..).find(|&k| ends(k)).unwrap_or(c.len());
        let weight: String = c[i + 5..end].iter().collect();
        let (high, from, to) = (c[i], c[i + 1], c[i + 4]);
        out.push_str(&format!("{high}{from}s-{high}{to}s{weight},{high}{from}o-{high}{to}o{weight}"));
        i = end;
    }
    out
}

/// Percentage of all 1326 combos in the range, as a fraction.
pub fn fraction(range: &Range) -> f32 {
    (0..NUM_CLASSES).map(|c| range[c] * class_weight(c)).sum::<f32>() / 1326.0
}

/// Parses HRC range notation, e.g. `"22+, A2s+, KTo+, [50]QJs, T9s[/50], 3x"`.
///
/// Supported tokens: `AKs`, `AK` (both suitings), `77+`, `ATs+`, `AT+`,
/// `99-66`, `A5s-A2s`, `Kx`, `Tx+`, `Kx-Tx`, single combos `AsKd`, per-token
/// weights `AKs:0.5`, percentage weights `AKs@50`, and weighted groups
/// `[50]...[/50]`.
///
/// What the parser ignores is listed by [`crate::range_warn::warnings`]. A text that is just a
/// percentage up to 100, with or without decimals, is that share of all hands, the best first in
/// the order of `sklansky.range` (as the range editor's percent field fills it).
pub fn parse_range(input: &str) -> Option<Range> {
    crate::range_warn::note(input);
    if input.starts_with("100.0%") || input.contains("Any Two") || input.contains("ATC") {
        return Some([1.0; NUM_CLASSES]);
    }
    if input.is_empty() {
        return None;
    }
    if let Some(share) = whole_percentage(input).filter(|s| *s <= 1.0) {
        return Some(if share >= 1.0 {
            [1.0; NUM_CLASSES]
        } else if share <= 0.0 {
            [0.0; NUM_CLASSES]
        } else {
            crate::ranked::RankedFiller::sklansky().top(share as f32).expect("a share below 1")
        });
    }
    let cleaned = both_suitings(clean(input)?);
    let mut range = [0.0f32; NUM_CLASSES];

    let mut rest = cleaned.clone();
    for (whole, weight, body) in weighted_groups(&cleaned) {
        apply_tokens(&mut range, &body, weight / 100.0);
        rest = rest.replace(&whole, "");
    }
    apply_tokens(&mut range, &rest, 1.0);
    for v in range.iter_mut() {
        *v = v.clamp(0.0, 1.0);
    }
    Some(range)
}

/// Why a text is no range for a solve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeError {
    /// A part of it is neither a hand nor a range.
    Part { part: String, range: String },
    Unread(String),
    /// The number behind the colon in a part.
    Weight { weight: String, part: String },
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RangeError::Part { part, range } => write!(f, "\"{part}\" in the range \"{range}\" is not a hand or a range"),
            RangeError::Unread(range) => write!(f, "\"{range}\" is not a valid range"),
            RangeError::Weight { weight, part } => write!(f, "the weight \"{weight}\" in \"{part}\" is not a number"),
        }
    }
}

impl std::error::Error for RangeError {}

impl Case for RangeError {
    fn fault(&self) -> Option<Fault> {
        match self {
            RangeError::Part { part, .. } => Some(said::range_part(part)),
            RangeError::Unread(_) | RangeError::Weight { .. } => None,
        }
    }
}

/// [`parse_range`] for a solve: a text with a part it cannot read is refused with that part, not read without it.
pub fn parse_whole(input: &str) -> Result<Range, RangeError> {
    if let Some(part) = crate::range_warn::unread(input) {
        return Err(RangeError::Part { part, range: input.into() });
    }
    parse_range(input).ok_or_else(|| RangeError::Unread(input.into()))
}

/// A text that is just a percentage (`"100%"`, `" 12.5 %"`), as a share of hands (1 for 100%).
pub(crate) fn whole_percentage(input: &str) -> Option<f64> {
    let number = input.trim().strip_suffix('%')?.trim_end();
    let mut parts = number.splitn(2, '.');
    let whole = parts.next()?;
    let ok = !whole.is_empty()
        && whole.chars().all(|c| c.is_ascii_digit())
        && parts.next().is_none_or(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
    if !ok {
        return None;
    }
    number.parse::<f64>().ok().map(|p| p / 100.0)
}

/// Finds `[w]body[/w]` groups: (matched text, opening weight, body).
pub(crate) fn weighted_groups(s: &str) -> Vec<(String, f32, String)> {
    let c: Vec<char> = s.chars().collect();
    let is_num = |ch: char| ch.is_ascii_digit() || ch == '.';
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if let Some((end, weight, body)) = match_group(&c, i, &is_num) {
            out.push((c[i..end].iter().collect(), weight, body));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn match_group(c: &[char], start: usize, is_num: &dyn Fn(char) -> bool) -> Option<(usize, f32, String)> {
    if c[start] != '[' {
        return None;
    }
    let mut i = start + 1;
    while i < c.len() && is_num(c[i]) {
        i += 1;
    }
    if i == start + 1 || i >= c.len() || c[i] != ']' {
        return None;
    }
    let weight: f32 = c[start + 1..i].iter().collect::<String>().parse().ok()?;
    let body_start = i + 1;
    // The body cannot contain '/', so the closing tag holds the first one.
    let slash = (body_start..c.len()).find(|&k| c[k] == '/')?;
    if slash == body_start || c[slash - 1] != '[' {
        return None;
    }
    let mut j = slash + 1;
    while j < c.len() && is_num(c[j]) {
        j += 1;
    }
    if j == slash + 1 || j >= c.len() || c[j] != ']' {
        return None;
    }
    Some((j + 1, weight, c[body_start..slash - 1].iter().collect()))
}

fn apply_tokens(range: &mut Range, text: &str, weight: f32) {
    for tok in text.split([',', ';', ' ']) {
        let tok = tok.trim();
        if tok.chars().count() >= 2 {
            apply_token(range, tok, weight);
        }
    }
}

fn is_rank(c: char) -> bool {
    RANK_CHARS.contains(&c)
}
fn is_x_rank(c: char) -> bool {
    c != '2' && is_rank(c)
}
fn is_suit(c: char) -> bool {
    "dchs".contains(c)
}
fn is_so(c: char) -> bool {
    c == 's' || c == 'o'
}

/// `RR` or `RRs`/`RRo`.
fn is_class(t: &[char]) -> bool {
    (t.len() == 2 || (t.len() == 3 && is_so(t[2]))) && is_rank(t[0]) && is_rank(t[1])
}
fn is_combo(t: &[char]) -> bool {
    t.len() == 4 && is_rank(t[0]) && is_suit(t[1]) && is_rank(t[2]) && is_suit(t[3])
}

/// Splits a trailing `:w` multiplier where `w` is `0.ddd`, `1` or `1.0`.
fn split_multiplier(tok: &str) -> Option<(&str, f32)> {
    let pos = tok.rfind(':')?;
    let (head, tail) = (&tok[..pos], &tok[pos + 1..]);
    if head.is_empty() {
        return None;
    }
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let ok = tail == "1"
        || tail.strip_prefix("0.").is_some_and(digits)
        || tail.strip_prefix("1.").is_some_and(|z| !z.is_empty() && z.chars().all(|c| c == '0'));
    if ok {
        Some((head, tail.parse().ok()?))
    } else {
        None
    }
}

pub(crate) fn apply_token(range: &mut Range, mut tok: &str, mut weight: f32) {
    while let Some((head, mult)) = split_multiplier(tok) {
        weight *= mult;
        tok = head;
    }
    let t: Vec<char> = tok.chars().collect();
    let n = t.len();
    let s = |a: usize, b: usize| -> String { t[a..b].iter().collect() };

    // The same card twice (`AsAs`) is no hand.
    if n >= 4 && is_combo(&t[..4]) && t[..2] == t[2..4] {
        return;
    }
    if is_class(&t) {
        if t[0] != t[1] && n < 3 {
            set_class(range, &format!("{tok}s"), weight);
            set_class(range, &format!("{tok}o"), weight);
        } else {
            set_class(range, tok, weight);
        }
    } else if n >= 3 && t[n - 1] == '+' && is_class(&t[..n - 1]) {
        if t[0] != t[1] && n == 3 {
            set_plus(range, &format!("{}o", s(0, 2)), weight);
            set_plus(range, &format!("{}s", s(0, 2)), weight);
        } else {
            set_plus(range, &s(0, n - 1), weight);
        }
    } else if let Some(d) = t.iter().position(|&c| c == '-').filter(|&d| is_class(&t[..d]) && is_class(&t[d + 1..])) {
        set_dash(range, &s(0, d), &s(d + 1, n), weight);
    } else if is_combo(&t) {
        add_combo(range, &t, weight);
    } else if n == 2 && is_x_rank(t[0]) && t[1] == 'x' {
        set_x(range, t[0], weight);
    } else if n == 3 && is_x_rank(t[0]) && t[1] == 'x' && t[2] == '+' {
        for r in rank_index(t[0]).unwrap() as usize..13 {
            set_x(range, RANK_CHARS[r], weight);
        }
    } else if n == 5 && is_x_rank(t[0]) && t[1] == 'x' && t[2] == '-' && is_x_rank(t[3]) && t[4] == 'x' {
        let (a, b) = (rank_index(t[0]).unwrap() as usize, rank_index(t[3]).unwrap() as usize);
        for r in a.min(b)..=a.max(b) {
            set_x(range, RANK_CHARS[r], weight);
        }
    } else if let Some(at) = t.iter().position(|&c| c == '@') {
        let pct: Option<f32> = Some(s(at + 1, n))
            .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == '.'))
            .and_then(|p| p.parse().ok());
        if let Some(pct) = pct {
            if is_combo(&t[..at]) {
                add_combo(range, &t[..at], weight / 100.0 * pct);
            } else if is_class(&t[..at]) {
                set_class(range, &s(0, at), weight / 100.0 * pct);
            }
        }
    }
}

fn set_class(range: &mut Range, class: &str, weight: f32) {
    if let Some(i) = class_index(class) {
        range[i] = weight;
    }
}

/// `Kx`: every hand with that high card, suited and offsuit.
fn set_x(range: &mut Range, rank: char, weight: f32) {
    set_plus(range, &format!("{rank}2o"), weight);
    set_plus(range, &format!("{rank}2s"), weight);
}

/// A specific combo adds its share of the class instead of replacing it.
fn add_combo(range: &mut Range, t: &[char], weight: f32) {
    let class = if t[0] == t[2] {
        format!("{}{}", t[0], t[0])
    } else if t[1] == t[3] {
        format!("{}{}s", t[0], t[2])
    } else {
        format!("{}{}o", t[0], t[2])
    };
    if let Some(i) = class_index(&class) {
        range[i] = (range[i] + weight / class_weight(i)).min(1.0);
    }
}

/// `77+`, `ATs+`, `ATo+`: the hand and everything above it with the same
/// high card (or every higher pair).
fn set_plus(range: &mut Range, class: &str, weight: f32) {
    let Some(i) = class_index(class) else { return };
    range[i] = weight;
    if is_pair(i) {
        for k in (i + 14..NUM_CLASSES).step_by(14) {
            range[k] = weight;
        }
    } else if is_suited(i) {
        let mut k = i + 1;
        while k / 13 == i / 13 {
            if is_suited(k) {
                range[k] = weight;
            }
            k += 1;
        }
    } else {
        for k in (i + 13..NUM_CLASSES).step_by(13) {
            if !is_suited(k) && !is_pair(k) {
                range[k] = weight;
            }
        }
    }
}

/// `99-66`, `A5s-A2s`, `KJo-K9o`.
fn set_dash(range: &mut Range, left: &str, right: &str, weight: f32) {
    let (Some(a), Some(b)) = (class_index(left), class_index(right)) else { return };
    let (a, b) = (a.min(b), a.max(b));
    range[a] = weight;
    if is_pair(a) {
        for k in (a + 14..=b).step_by(14) {
            range[k] = weight;
        }
    } else if is_suited(a) {
        let mut k = a + 1;
        while k / 13 == a / 13 && k <= b {
            if is_suited(k) {
                range[k] = weight;
            }
            k += 1;
        }
    } else {
        for k in (a + 13..=b).step_by(13) {
            if !is_suited(k) && !is_pair(k) {
                range[k] = weight;
            }
        }
    }
}

const EPS: f64 = 0.0005;

/// Compact notation as HRC writes it: `"22+, A2s+, K9s+, A8o+, KQo, QJs:0.500"`.
pub fn format_range(range: &Range) -> String {
    let mut out = String::new();
    format_run(range, 168, 14, 12, &mut out);
    for hi in (1..=12usize).rev() {
        format_run(range, hi * 13 + hi - 1, 1, hi - 1, &mut out);
        format_run(range, (hi - 1) * 13 + hi, 13, hi - 1, &mut out);
    }
    if out.len() >= 2 {
        out.truncate(out.len() - 2);
    }
    out
}

/// Java's `%.3f` of a single-precision weight: a value exactly between two
/// thousandths (0.0625) goes up, where Rust's formatting goes to the even one.
/// The weight times 1000 is exact in double precision, so the tie is too.
fn three_decimals(weight: f32) -> String {
    let scaled = f64::from(weight.abs()) * 1000.0;
    if scaled.fract() != 0.5 {
        return format!("{weight:.3}");
    }
    let thousandths = scaled.floor() as u64 + 1;
    format!("{}{}.{:03}", if weight < 0.0 { "-" } else { "" }, thousandths / 1000, thousandths % 1000)
}

/// One line of the grid, walked from its strongest hand downwards.
fn format_run(range: &Range, start: usize, step: usize, count: usize, out: &mut String) {
    let end = start - count * step;
    let (mut first, mut last) = (None::<usize>, None::<usize>);
    let mut i = start;
    loop {
        let v = range[i] as f64;
        let full = v >= 1.0 - EPS;
        if full {
            first.get_or_insert(i);
            last = Some(i);
        }
        if !full || i == end {
            match (first, last) {
                (Some(f), Some(l)) if f != l => {
                    if f == start {
                        out.push_str(&format!("{}+, ", class_name(l)));
                    } else {
                        out.push_str(&format!("{}-{}, ", class_name(f), class_name(l)));
                    }
                }
                (Some(f), _) => out.push_str(&format!("{}, ", class_name(f))),
                _ => {}
            }
            first = None;
            last = None;
            if v >= EPS && !full {
                out.push_str(&format!("{}:{}, ", class_name(i), three_decimals(range[i])));
            }
        }
        if i == end {
            break;
        }
        i -= step;
    }
}

/// `Double.parseDouble` for the texts that can stand after a colon in a
/// range: of the characters the clean-up leaves, Java reads an optional
/// sign, digits with at most one point, and a closing `d` (its suffix for
/// "double"); blanks around the number are ignored.
fn java_weight(text: &str) -> Option<f64> {
    let text = text.trim_matches(|c: char| c <= ' ');
    let digits = text.strip_suffix('d').unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-')) {
        return None;
    }
    digits.parse().ok()
}

/// Parses a combo range such as `"AsKs, AhKh:0.5"` into 1326 weights
/// (`ComboRangeParser.m1678_a`). Unknown hands are ignored; weights for a
/// repeated combo add up. `Ok(None)` for a text that is empty or not a
/// range at all (under 75% of it survives the clean-up).
///
/// A weight that is not a number is an error: HRC's parser throws there
/// (`NumberFormatException`) and the calculation cannot be created or loaded.
pub fn parse_combo_range_checked(input: &str) -> Result<Option<Vec<f64>>, RangeError> {
    if input.is_empty() {
        return Ok(None);
    }
    let Some(cleaned) = clean(input) else { return Ok(None) };
    let t = combos();
    let lookup = |name: &str| -> Option<usize> {
        let name = name.trim_matches(|c: char| c <= ' ').to_lowercase();
        (0..NUM_COMBOS).find(|&i| cards_to_string(t.cards[i]).to_lowercase() == name)
    };
    let mut out = vec![0.0f64; NUM_COMBOS];
    // Java's `split` drops the empty pieces at the end.
    let parts: Vec<&str> = cleaned.split(',').collect();
    let used = parts.iter().rposition(|p| !p.is_empty()).map_or(0, |i| i + 1);
    for part in &parts[..used] {
        if let Some(pos) = part.rfind(':') {
            let text = &part[pos + 1..];
            let w = java_weight(text).ok_or_else(|| RangeError::Weight { weight: text.into(), part: (*part).into() })?;
            if let Some(i) = lookup(&part[..pos]) {
                out[i] += w;
            }
        } else if let Some(i) = lookup(part) {
            out[i] = 1.0;
        }
    }
    Ok(Some(out))
}

/// [`parse_combo_range_checked`] for callers that take a range with a
/// malformed weight for no range.
pub fn parse_combo_range(input: &str) -> Option<Vec<f64>> {
    parse_combo_range_checked(input).ok().flatten()
}

/// Formats 1326 combo weights; weights that round to zero are omitted.
pub fn format_combo_range(weights: &[f64], decimals: usize) -> String {
    let eps = 0.5 * 10f64.powi(-(decimals as i32));
    let t = combos();
    (0..NUM_COMBOS)
        .filter(|&i| weights[i] >= eps)
        .map(|i| {
            let name = cards_to_string(t.cards[i]);
            if weights[i] >= 1.0 - eps {
                name
            } else {
                format!("{name}:{:.*}", decimals, weights[i])
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combos_in(r: &Range) -> f32 {
        (fraction(r) * 1326.0).round()
    }

    #[test]
    fn basic_tokens() {
        assert_eq!(combos_in(&parse_range("AA").unwrap()), 6.0);
        assert_eq!(combos_in(&parse_range("AK").unwrap()), 16.0);
        assert_eq!(combos_in(&parse_range("AKs").unwrap()), 4.0);
        assert_eq!(combos_in(&parse_range("TT+").unwrap()), 30.0);
        assert_eq!(combos_in(&parse_range("ATs+").unwrap()), 16.0);
        assert_eq!(combos_in(&parse_range("ATo+").unwrap()), 48.0);
        assert_eq!(combos_in(&parse_range("AT+").unwrap()), 64.0);
        assert_eq!(combos_in(&parse_range("99-66").unwrap()), 24.0);
        assert_eq!(combos_in(&parse_range("A5s-A2s").unwrap()), 16.0);
        assert_eq!(combos_in(&parse_range("KJo-K9o").unwrap()), 36.0);
        // Kx: K2..KQ suited and offsuit, no pair, no AK.
        assert_eq!(combos_in(&parse_range("Kx").unwrap()), 11.0 * 16.0);
        assert_eq!(combos_in(&parse_range("Kx+").unwrap()), 23.0 * 16.0);
        assert_eq!(combos_in(&parse_range("Kx-Qx").unwrap()), 21.0 * 16.0);
    }

    #[test]
    fn any_two_and_garbage() {
        assert_eq!(fraction(&parse_range("100.0%, Any two").unwrap()), 1.0);
        assert!((fraction(&parse_range("22+, 3x+").unwrap()) - 1.0).abs() < 1e-6);
        assert!(parse_range("hello world, this is not a range").is_none());
        assert!(parse_range("").is_none());
    }

    #[test]
    fn weights() {
        let r = parse_range("AKs:0.5, QQ@25, [50]JJ, TT[/50], AsKd, AsKh").unwrap();
        assert_eq!(r[class_index("AKs").unwrap()], 0.5);
        assert_eq!(r[class_index("QQ").unwrap()], 0.25);
        assert_eq!(r[class_index("JJ").unwrap()], 0.5);
        assert_eq!(r[class_index("TT").unwrap()], 0.5);
        assert!((r[class_index("AKo").unwrap()] - 2.0 / 12.0).abs() < 1e-6);
    }

    #[test]
    fn format_round_trips() {
        for s in [
            "22+, A2s+, A2o+",
            "77+, A9s+, ATo+, KTs+, KQo, QJs, JTs",
            "TT-77, A5s-A2s, KJo-KTo",
            "AA, AKs:0.500, 72o:0.250",
        ] {
            assert_eq!(format_range(&parse_range(s).unwrap()), s);
        }
    }

    #[test]
    fn combo_ranges() {
        let w = parse_combo_range("AsKs, AhKh:0.5, AsKd:0.25, AsKd:0.25").unwrap();
        assert_eq!(w.iter().filter(|&&x| x > 0.0).count(), 3);
        assert_eq!(format_combo_range(&w, 3), "AhKh:0.500, AsKd:0.500, AsKs");
    }
}
