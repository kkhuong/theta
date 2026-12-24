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
    let outer = SINK.with(|s| s.borrow_mut().replace(Vec::new()));
    let result = f();
    let mine = SINK.with(|s| std::mem::replace(&mut *s.borrow_mut(), outer)).unwrap_or_default();
    (result, mine)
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
    let Some(cleaned) = range::clean(input) else {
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
