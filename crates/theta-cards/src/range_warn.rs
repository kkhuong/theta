//! What the range parser ignored or misread.
//!
//! [`crate::range::parse_range`] is a faithful port of HRC's parser, which reads what it can
//! and drops the rest without a word: an unknown token, a weight it cannot read, a character
//! outside its alphabet, `"100%"` (HRC knows only `"100.0%"`). [`warnings`] lists all of that
//! for one range text, without changing what the parser reads: it runs the parser's own steps
//! token by token on a scratch range and reports the tokens that set nothing, the classes set
//! twice, the weights above 1 and so on.
//!
//! [`collect`] gathers the warnings of every range parsed on this thread while a closure runs,
//! so that an operation can return them with its result whatever path read its ranges.

use std::cell::RefCell;

use crate::hands::{class_name, NUM_CLASSES};
use crate::range;
use theta_runtime::compat::Compat;

/// One remark on a range text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeWarning {
    /// The whole text the remark is about.
    pub range: String,
    /// What was ignored or misread, in a sentence.
    pub message: String,
}

thread_local! {
    static SINK: RefCell<Option<Vec<RangeWarning>>> = const { RefCell::new(None) };
}

/// Runs `f` and returns, beside its result, the warnings of every range text the parser read
/// on this thread meanwhile (each text once). Calls nest: an inner call keeps its own.
pub fn collect<T>(f: impl FnOnce() -> T) -> (T, Vec<RangeWarning>) {
    let _for_now = theta_runtime::scoped::for_now(&SINK, Some(Vec::new()));
    let result = f();
    (result, SINK.take().unwrap_or_default())
}

/// Called by the parser for each text it reads: records its warnings while [`collect`] runs.
pub(crate) fn note(input: &str, compat: Compat) {
    let active = SINK.with(|s| s.borrow().as_ref().is_some_and(|v| !v.iter().any(|w| w.range == input)));
    if !active || internal(input) {
        return;
    }
    let found = warnings(input, compat);
    if found.is_empty() {
        return;
    }
    SINK.with(|s| {
        if let Some(v) = s.borrow_mut().as_mut() {
            v.extend(found.into_iter().map(|message| RangeWarning { range: input.to_string(), message }));
        }
    });
}

/// Texts the program itself writes for "all hands" and the like: nothing to say about them.
fn internal(input: &str) -> bool {
    input == "100.0%"
}

/// Everything the parser ignores or misreads in `input`, one sentence each; empty if it reads
/// the whole text as written.
pub fn warnings(input: &str, compat: Compat) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(rest) = input.strip_prefix("100.0%") {
        if rest.chars().any(|c| !matches!(c, ',' | ';' | ' ' | '\n' | '\r' | '\t')) {
            out.push(format!("the text starts with \"100.0%\", so it is all hands: \"{}\" is ignored", rest.trim_matches([',', ';', ' '])));
        }
        return out;
    }
    for all in ["Any Two", "ATC"] {
        if input.contains(all) {
            if input.trim() != all {
                out.push(format!("the text contains \"{all}\", so it is all hands: everything else in it is ignored"));
            }
            return out;
        }
    }
    if input.is_empty() {
        return out;
    }
    if !compat.is_hrc() {
        match range::whole_percentage(input) {
            Some(share) if share <= 1.0 => return out,
            Some(_) => {
                out.push(format!("\"{}\" is above 100% of hands and is read as nothing", input.trim()));
                return out;
            }
            None => {}
        }
    }
    let Some(cleaned) = range::clean(input).map(|t| range::both_suitings(t, compat)) else {
        out.push("this is not read as a range: under three quarters of the text is range notation".into());
        return out;
    };

    // Characters the clean-up drops.
    let mut dropped: Vec<char> = Vec::new();
    for c in input.chars() {
        if c != '\n' && c != '\r' && !range::ALLOWED.contains(c) && !dropped.contains(&c) {
            dropped.push(c);
        }
    }
    if !dropped.is_empty() {
        let list: Vec<String> = dropped.iter().take(12).map(|c| format!("\"{}\"", c.escape_default())).collect();
        out.push(format!("characters that are not range notation are dropped: {}", list.join(" ")));
    }

    // The weighted groups first, then the rest, as the parser applies them.
    let mut pieces: Vec<(String, f32, Option<f32>)> = Vec::new();
    let mut rest = cleaned.clone();
    for (whole, weight, body) in range::weighted_groups(&cleaned) {
        let closing = whole.rsplit_once("[/").and_then(|(_, t)| t.trim_end_matches(']').parse::<f32>().ok());
        if closing.is_some_and(|c| c != weight) {
            out.push(format!(
                "the group \"{}\" closes with a different weight: only the opening [{}] counts",
                abbreviate(&whole),
                trim_float(weight)
            ));
        }
        pieces.push((body, weight / 100.0, Some(weight)));
        rest = rest.replace(&whole, "");
    }
    pieces.push((rest, 1.0, None));

    // Which token set each class so far, and whether it was a combo.
    let mut owner: Vec<Option<(String, bool)>> = vec![None; NUM_CLASSES];
    let mut repeats: Vec<(String, String, bool, Vec<usize>)> = Vec::new();
    for (text, weight, group) in &pieces {
        for tok in text.split([',', ';', ' ']) {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            if tok.chars().count() < 2 {
                out.push(unknown(tok, compat));
                continue;
            }
            let mut scratch = [f32::NAN; NUM_CLASSES];
            range::apply_token(&mut scratch, tok, *weight, compat);
            let touched: Vec<usize> = (0..NUM_CLASSES).filter(|&c| !scratch[c].is_nan()).collect();
            if touched.is_empty() {
                out.push(unknown(tok, compat));
                continue;
            }
            if let Some(&c) = touched.iter().find(|&&c| scratch[c] > 1.0) {
                let given = match group {
                    Some(g) if *g > 100.0 => format!("the group's weight [{}]", trim_float(*g)),
                    _ => format!("\"{tok}\""),
                };
                out.push(format!(
                    "{given} gives a weight above 1 ({}); it counts as 1",
                    trim_float(scratch[c])
                ));
            }
            let combo = is_combo_token(tok);
            for &c in &touched {
                // Different combos of one class add up, as they should.
                if let Some((prev, prev_combo)) = owner[c].as_ref().filter(|(prev, prev_combo)| !(combo && *prev_combo && prev != tok)) {
                    let key = (prev.clone(), tok.to_string());
                    match repeats.iter_mut().find(|r| (r.0.clone(), r.1.clone()) == key) {
                        Some(r) => r.3.push(c),
                        None => repeats.push((prev.clone(), tok.to_string(), combo && *prev_combo, vec![c])),
                    }
                }
                owner[c] = Some((tok.to_string(), combo));
            }
        }
    }
    for (prev, tok, both_combos, classes) in repeats {
        let names: Vec<String> = classes.iter().take(6).map(|&c| class_name(c)).collect();
        let more = if classes.len() > 6 { format!(" and {} more", classes.len() - 6) } else { String::new() };
        let what = format!("{}{more}", names.join(", "));
        if both_combos && prev == tok {
            out.push(format!("\"{tok}\" is given twice: the weights add up"));
        } else if prev == tok {
            out.push(format!("\"{tok}\" is given twice"));
        } else if is_combo_token(&tok) {
            out.push(format!("\"{tok}\" adds to {what}, already given by \"{prev}\""));
        } else {
            out.push(format!("{what} given by \"{prev}\" and again by \"{tok}\": the later one counts"));
        }
    }
    out.dedup();
    out
}

/// The first part of a range text the parser would leave out or misread, as written: a piece that is no hand, a weight that
/// is none, a character it drops ("AKS" is read as AK). None when it reads all of it. A hand of weight 0 is read, and so are
/// quotes around the text. In HRC mode nothing is unread: HRC solves with what it could read, and so does theta there.
pub fn unread(input: &str, compat: Compat) -> Option<String> {
    let all = input.starts_with("100.0%") || input.contains("Any Two") || input.contains("ATC");
    let share = range::whole_percentage(input).is_some_and(|s| s <= 1.0);
    if compat.is_hrc() || input.trim().is_empty() || all || share {
        return None;
    }
    let quote = |c: char| matches!(c, '"' | '\'');
    let known = |c: char| quote(c) || c.is_whitespace() || range::ALLOWED.contains(c);
    let mut parts = input.split(|c: char| matches!(c, ',' | ';') || c.is_whitespace());
    if let Some(part) = parts.find(|p| !p.chars().all(known)) {
        return Some(part.to_string());
    }
    let text: String = input.chars().filter(|c| !quote(*c)).collect();
    let Some(cleaned) = range::clean(&text).map(|t| range::both_suitings(t, compat)) else {
        return Some(input.trim().to_string());
    };
    let mut rest = cleaned.clone();
    let mut bodies = Vec::new();
    for (whole, _, body) in range::weighted_groups(&cleaned) {
        bodies.push(body);
        rest = rest.replace(&whole, "");
    }
    bodies.push(rest);
    let read = |tok: &str| {
        let mut scratch = [f32::NAN; NUM_CLASSES];
        range::apply_token(&mut scratch, tok, 1.0, compat);
        scratch.iter().any(|x| !x.is_nan())
    };
    let zero = |tok: &str| {
        tok.rsplit_once(':')
            .is_some_and(|(hand, w)| w.parse::<f32>() == Ok(0.0) && read(hand))
    };
    bodies
        .iter()
        .flat_map(|b| b.split([',', ';', ' ']))
        .map(str::trim)
        .find(|t| !t.is_empty() && !read(t) && !zero(t))
        .map(str::to_string)
}

/// A token that is a single combo such as `AsKd`, `AsKd:0.5` or `AsKd@50`.
fn is_combo_token(tok: &str) -> bool {
    let head = tok.split([':', '@']).next().unwrap_or(tok);
    let c: Vec<char> = head.chars().collect();
    c.len() == 4 && "dchs".contains(c[1]) && "dchs".contains(c[3])
}

/// Why a token that sets nothing was not read.
fn unknown(tok: &str, compat: Compat) -> String {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    if let Some(number) = tok.strip_suffix('%').filter(|n| digits(n)) {
        return if compat.is_hrc() {
            if number.contains('.') {
                format!("\"{tok}\" is read as nothing: only a text that starts with \"100.0%\" is read as a share of hands (all of them)")
            } else {
                format!("\"{tok}\" is read as nothing: a percentage needs a decimal point (\"100.0%\" is all hands)")
            }
        } else {
            format!("\"{tok}\" is ignored: a share of hands must be the whole text")
        };
    }
    let cards: Vec<char> = tok.chars().take(4).collect();
    if is_combo_token(tok) && cards[..2] == cards[2..] {
        return format!("\"{tok}\" has the same card twice: it is ignored");
    }
    if let Some((head, tail)) = tok.rsplit_once(':') {
        if !head.is_empty() && digits(tail) {
            return format!("the weight in \"{tok}\" must be between 0 and 1, written 0.x or 1: the token is ignored");
        }
    }
    if let Some((head, tail)) = tok.split_once('@') {
        if !head.is_empty() && !digits(tail) {
            return format!("the percentage in \"{tok}\" is not a number: the token is ignored");
        }
    }
    format!("\"{tok}\" is not a hand or range: it is ignored")
}

fn abbreviate(s: &str) -> String {
    if s.chars().count() <= 40 {
        s.to_string()
    } else {
        format!("{}..", s.chars().take(38).collect::<String>())
    }
}

fn trim_float(x: f32) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reading that panics does not leave the thread collecting.
    #[test]
    fn collecting_ends_however_the_reading_does() {
        assert!(std::panic::catch_unwind(|| collect(|| panic!("for the test"))).is_err());
        assert!(SINK.with(|s| s.borrow().is_none()));
    }

    /// The same card twice is no hand (it was read as a combo of the pair, without a word); HRC's reading stays.
    #[test]
    fn the_same_card_twice() {
        for text in ["AsAs", "AsAs:0.5", "AsAs@50", "KK, AsAs"] {
            let aces = range::parse_range(text, Compat::Fixed).unwrap()[crate::hands::class_index("AA").unwrap()];
            assert_eq!(aces, 0.0, "{text}");
            let said = warnings(text, Compat::Fixed);
            assert!(said.iter().any(|w| w.contains("same card twice")), "{text}: {said:?}");
        }
        assert!(range::parse_range("AsAs", Compat::Hrc).unwrap().iter().any(|&w| w > 0.0));
        assert!(range::parse_range("AsAh", Compat::Fixed).unwrap().iter().any(|&w| w > 0.0));
    }

    #[test]
    fn clean_ranges_say_nothing() {
        for s in ["22+, A2s+, KTo+", "AKs:0.5, QQ@25, [50]JJ, TT[/50], AsKd", "100.0%", "Kx-Qx"] {
            assert!(warnings(s, Compat::Hrc).is_empty(), "{s}: {:?}", warnings(s, Compat::Hrc));
        }
    }

    #[test]
    fn what_is_not_read() {
        let part = |s: &str| unread(s, Compat::Fixed);
        for s in [
            "", "100%", "12.5 %", "100.0%, Any two", "22+, A2s+, KTo+", "AKs:0.5, QQ@25, [50]JJ, TT[/50], AsKd", "Kx-Qx, 3x+",
            "AA: 1.0;KK:0.25", "\"AA,KK\"", "AA:0,KK", "AA:0.0,KK", "AA\nKK\r\nQQ", "AA,,KK, ", "99-66,A5s-A2s", "AK-A8", "QQ,[50]KQ-K9[/50],AK-A8:0.5",
        ] {
            assert_eq!(part(s), None, "{s}");
        }
        for (s, want) in [
            ("AK,QQ,8zz", "8zz"),
            ("AA,8zz", "8zz"),
            ("AA, KQx", "KQx"),
            ("22+, J", "J"),
            ("AKS,QQ", "AKS"),
            ("AA,A\u{2660}K\u{2660}", "A\u{2660}K\u{2660}"),
            ("AKs:1.5,QQ", "AKs:1.5"),
            ("QQ+, AKs:2", "AKs:2"),
            ("99 - 66", "-"),
            ("top 20%", "top"),
            ("AA,20%", "20%"),
            ("150%", "150%"),
            ("QQ,AK-A8@50", "AK-A8@50"),
            ("QQ,AK@x", "AK@x"),
        ] {
            assert_eq!(part(s).as_deref(), Some(want), "{s}");
            assert_eq!(unread(s, Compat::Hrc), None, "{s}");
        }
        let read = |s: &str, c| range::parse_range(s, c).unwrap();
        for (short, long) in [
            ("QQ, AK-A8", "QQ, AKs-A8s, AKo-A8o"),
            ("AK-A8:0.5,AK", "AKs-A8s:0.5,AKo-A8o:0.5,AK"),
            ("[25]KQ-K9, 55[/25]", "[25]KQs-K9s, KQo-K9o, 55[/25]"),
            ("K9-KQ:0.5", "K9s-KQs:0.5,K9o-KQo:0.5"),
            ("AK@25, 77", "AKs@25, AKo@25, 77"),
        ] {
            assert_eq!(read(short, Compat::Fixed), read(long, Compat::Fixed), "{short}");
            assert_ne!(read(short, Compat::Fixed), read(short, Compat::Hrc), "{short}");
            assert_eq!(part(short), None, "{short}");
        }
        assert_eq!(read("QQ, AK-A8", Compat::Hrc), read("QQ", Compat::Hrc));
        // What the program writes itself.
        let mut r = [0.0f32; NUM_CLASSES];
        for (i, w) in r.iter_mut().enumerate() {
            *w = [0.0, 1.0, 0.5, 0.0004, 0.9996][i * 7 % 5];
        }
        assert_eq!(part(&range::format_range(&r)), None);
    }

    #[test]
    fn remarks() {
        let w = warnings("AA, KQx, AKs:1.5, AK, AKs, AsKd, AsKd", Compat::Hrc);
        assert!(w.iter().any(|m| m.contains("\"KQx\" is not a hand")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("AKs:1.5")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("given by \"AK\" and again by \"AKs\"")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("\"AsKd\" is given twice")), "{w:?}");
        let w = warnings("QQ@150, [50]JJ[/40]", Compat::Hrc);
        assert!(w.iter().any(|m| m.contains("above 1")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("different weight")), "{w:?}");
    }

    #[test]
    fn collect_gathers_each_text_once() {
        let (_, w) = collect(|| {
            range::parse_range("AA, junk1", Compat::Hrc);
            range::parse_range("AA, junk1", Compat::Hrc);
            range::parse_range("KK", Compat::Hrc);
        });
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(w[0].range, "AA, junk1");
        // Outside collect nothing is kept.
        range::parse_range("AA, junk2", Compat::Hrc);
        let (_, w) = collect(|| ());
        assert!(w.is_empty());
    }
}
