//! `java.util.regex` as HRC's parsers use it, on top of the `regex` crate.
//!
//! The parsers are regular expressions plus the way `Matcher` is driven
//! (`find` in a loop, `lookingAt` after `region`, ...), and both differ between
//! Java and Rust. [`Pattern::new`] takes the pattern exactly as it is written
//! in HRC and translates it; [`Matcher`] reproduces the state machine of
//! `java.util.regex.Matcher`.
//!
//! What the translation takes care of:
//! - `\d`, `\w`, `\s` are ASCII in Java (Unicode in Rust), `\v` is Java's
//!   vertical whitespace;
//! - `.` excludes `\n`, `\r`, U+0085, U+2028 and U+2029 unless DOTALL is set;
//! - `^` and `$` under MULTILINE treat `\r\n`, `\n` and `\r` as line ends;
//!   without it `$` also matches before a final line terminator;
//! - escaped punctuation (`\<`, `\'`, `\ `, ...) is a literal in Java, while
//!   `\<` and `\>` are word boundaries in Rust.
//!
//! Both engines return the match a backtracking search finds first, so groups
//! agree. Not supported (HRC's patterns do not use them): backreferences,
//! lookaround, possessive quantifiers, class intersections.
//!
//! Known differences, none reachable through the parsers' patterns: U+0085,
//! U+2028 and U+2029 are not line ends for `^`/`$`, and a MULTILINE `^` can
//! match at the very end of the input after a line terminator.
//!
//! Offsets are byte offsets into the UTF-8 text (Java's are UTF-16 units);
//! they are only ever fed back into the same matcher or used to slice the text.

use std::fmt;

use regex::Regex;

/// `Pattern.MULTILINE`.
pub const MULTILINE: u32 = 8;
/// `Pattern.DOTALL`.
pub const DOTALL: u32 = 32;

/// What a pattern has that the translation does not cover. All patterns are constants of this crate: only who writes one meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PatternError {
    Flags(u32),
    DanglingBackslash,
    ShortHex,
    BadHex,
    Escape(char),
    UnclosedClass,
    NestedClasses,
    ClassIntersection,
    Range(char, char),
    Group,
    PossessiveQuantifier,
    UnclosedRepetition,
    Repetition,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use PatternError::*;
        match self {
            Flags(flags) => write!(f, "flags {flags} are not supported"),
            DanglingBackslash => f.write_str("dangling backslash"),
            ShortHex => f.write_str("short \\x"),
            BadHex => f.write_str("bad \\x"),
            Escape(letter) => write!(f, "escape \\{letter} is not supported"),
            UnclosedClass => f.write_str("unclosed character class"),
            NestedClasses => f.write_str("nested character classes are not supported"),
            ClassIntersection => f.write_str("class intersections are not supported"),
            Range(low, high) => write!(f, "illegal range {low}-{high}"),
            Group => f.write_str("only (?: groups are supported"),
            PossessiveQuantifier => f.write_str("possessive quantifiers are not supported"),
            UnclosedRepetition => f.write_str("unclosed {"),
            Repetition => f.write_str("bad repetition"),
        }
    }
}

/// A compiled Java pattern.
pub struct Pattern {
    /// For `find`.
    search: Regex,
    /// Anchored at the start of the region, for `lookingAt`.
    prefix: Regex,
    /// Anchored at both ends of the region, for `matches`.
    whole: Regex,
}

impl Pattern {
    /// Compiles a pattern written in Java syntax with Java's flag bits.
    ///
    /// Panics if the pattern uses something the translation does not cover;
    /// all patterns are constants of this crate, and a test compiles them all.
    pub fn new(java: &str, flags: u32) -> Pattern {
        let body = translate(java, flags).unwrap_or_else(|e| panic!("pattern {java:?}: {e}"));
        let compile =
            |s: String| Regex::new(&s).unwrap_or_else(|e| panic!("pattern {java:?} as {s:?}: {e}"));
        Pattern {
            search: compile(body.clone()),
            prefix: compile(format!(r"\A(?:{body})")),
            whole: compile(format!(r"\A(?:{body})\z")),
        }
    }

    pub fn matcher<'p, 't>(&'p self, text: &'t str) -> Matcher<'p, 't> {
        Matcher {
            pattern: self,
            text,
            from: 0,
            to: text.len(),
            first: None,
            last: 0,
            groups: Vec::new(),
        }
    }

    /// `text.replaceAll(pattern, replacement)` for a replacement without group references.
    pub fn replace_all(&self, text: &str, replacement: &str) -> String {
        self.search
            .replace_all(text, regex::NoExpand(replacement))
            .into_owned()
    }

    /// `matcher(text).find()`.
    pub fn is_found(&self, text: &str) -> bool {
        self.search.is_match(text)
    }
}

const LINE_END: &str = r"\n\r\x{85}\x{2028}\x{2029}";

fn hex(c: char) -> String {
    format!(r"\x{{{:X}}}", c as u32)
}

/// One element of a character class: text to put between the brackets, and
/// the character if it is a single one (so it can start or end a range).
fn class_escape(chars: &[char], i: &mut usize) -> Result<(String, Option<char>), PatternError> {
    let c = *chars.get(*i).ok_or(PatternError::DanglingBackslash)?;
    *i += 1;
    Ok(match c {
        'd' => ("0-9".into(), None),
        'w' => ("a-zA-Z0-9_".into(), None),
        's' => (r" \t\n\x{B}\x{C}\r".into(), None),
        'v' => (r"\n\x{B}\x{C}\r\x{85}\x{2028}\x{2029}".into(), None),
        't' => (hex('\t'), Some('\t')),
        'n' => (hex('\n'), Some('\n')),
        'r' => (hex('\r'), Some('\r')),
        'f' => (hex('\x0C'), Some('\x0C')),
        'x' => {
            let digits: String = chars.get(*i..*i + 2).ok_or(PatternError::ShortHex)?.iter().collect();
            *i += 2;
            let v = u32::from_str_radix(&digits, 16).map_err(|_| PatternError::BadHex)?;
            let ch = char::from_u32(v).ok_or(PatternError::BadHex)?;
            (hex(ch), Some(ch))
        }
        c if c.is_ascii_alphanumeric() => return Err(PatternError::Escape(c)),
        c => (hex(c), Some(c)),
    })
}

fn translate(java: &str, flags: u32) -> Result<String, PatternError> {
    let chars: Vec<char> = java.chars().collect();
    let multiline = flags & MULTILINE != 0;
    let dotall = flags & DOTALL != 0;
    if flags & !(MULTILINE | DOTALL) != 0 {
        return Err(PatternError::Flags(flags));
    }
    let mut out = String::new();
    let mut i = 0;
    // True right after a quantifier, where a `+` would make it possessive.
    let mut after_quantifier = false;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        let mut quantifier = false;
        match c {
            '\\' => {
                let (text, single) = class_escape(&chars, &mut i)?;
                match single {
                    Some(ch) => out.push_str(&hex(ch)),
                    None => {
                        out.push('[');
                        out.push_str(&text);
                        out.push(']');
                    }
                }
            }
            '.' => {
                if dotall {
                    out.push_str("(?s:.)");
                } else {
                    out.push_str(&format!("[^{LINE_END}]"));
                }
            }
            '^' => out.push_str(if multiline { "(?mR:^)" } else { r"\A" }),
            '$' => {
                if multiline {
                    out.push_str("(?mR:$)");
                } else {
                    out.push_str(&format!(r"(?:\r\n|[{LINE_END}])?\z"));
                }
            }
            '[' => {
                out.push('[');
                if chars.get(i) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
                // (text, the character if it is a single one, whether it is an unescaped `-`)
                let mut items: Vec<(String, Option<char>, bool)> = Vec::new();
                loop {
                    let c = *chars.get(i).ok_or(PatternError::UnclosedClass)?;
                    i += 1;
                    match c {
                        ']' if !items.is_empty() => break,
                        '[' => return Err(PatternError::NestedClasses),
                        '&' if chars.get(i) == Some(&'&') => {
                            return Err(PatternError::ClassIntersection)
                        }
                        '\\' => {
                            let (text, single) = class_escape(&chars, &mut i)?;
                            items.push((text, single, false));
                        }
                        c => items.push((hex(c), Some(c), c == '-')),
                    }
                }
                let mut k = 0;
                while k < items.len() {
                    // `a-b` is a range when both ends are single characters; otherwise `-` is itself.
                    if k + 2 < items.len() && items[k + 1].2 {
                        if let (Some(lo), Some(hi)) = (items[k].1, items[k + 2].1) {
                            if lo > hi {
                                return Err(PatternError::Range(lo, hi));
                            }
                            out.push_str(&format!("{}-{}", hex(lo), hex(hi)));
                            k += 3;
                            continue;
                        }
                    }
                    out.push_str(&items[k].0);
                    k += 1;
                }
                out.push(']');
            }
            '(' => {
                out.push('(');
                if chars.get(i) == Some(&'?') {
                    if chars.get(i + 1) != Some(&':') {
                        return Err(PatternError::Group);
                    }
                    out.push_str("?:");
                    i += 2;
                }
            }
            ')' | '|' => out.push(c),
            '*' | '?' => {
                out.push(c);
                quantifier = !after_quantifier;
            }
            '+' => {
                if after_quantifier {
                    return Err(PatternError::PossessiveQuantifier);
                }
                out.push(c);
                quantifier = true;
            }
            '{' => {
                out.push('{');
                loop {
                    let c = *chars.get(i).ok_or(PatternError::UnclosedRepetition)?;
                    i += 1;
                    if !(c.is_ascii_digit() || c == ',' || c == '}') {
                        return Err(PatternError::Repetition);
                    }
                    out.push(c);
                    if c == '}' {
                        break;
                    }
                }
                quantifier = true;
            }
            c if c.is_ascii_alphanumeric() => out.push(c),
            c => out.push_str(&hex(c)),
        }
        after_quantifier = quantifier;
    }
    Ok(out)
}

/// `java.util.regex.Matcher`: the region, the position of the last match and its groups.
pub struct Matcher<'p, 't> {
    pattern: &'p Pattern,
    text: &'t str,
    from: usize,
    to: usize,
    /// Start of the last match, `None` if the last attempt failed.
    first: Option<usize>,
    /// End of the last successful match.
    last: usize,
    groups: Vec<Option<(usize, usize)>>,
}

impl<'p, 't> Matcher<'p, 't> {
    fn record(&mut self, caps: Option<regex::Captures<'t>>) -> bool {
        self.groups.clear();
        match caps {
            Some(c) => {
                for g in c.iter() {
                    self.groups
                        .push(g.map(|m| (m.start() + self.from, m.end() + self.from)));
                }
                let (s, e) = self.groups[0].unwrap();
                self.first = Some(s);
                self.last = e;
                true
            }
            None => {
                self.first = None;
                false
            }
        }
    }

    /// `Matcher.find()`: the next match after the previous one, inside the region.
    pub fn find(&mut self) -> bool {
        let mut next = self.last;
        if self.first == Some(next) {
            // The previous match was empty: step over one character.
            next += self.text[next..].chars().next().map_or(1, |c| c.len_utf8());
        }
        if next < self.from {
            next = self.from;
        }
        if next > self.to {
            self.groups.clear();
            return false;
        }
        let caps = self
            .pattern
            .search
            .captures_at(&self.text[self.from..self.to], next - self.from);
        self.record(caps)
    }

    /// `Matcher.lookingAt()`: a match starting at the start of the region.
    pub fn looking_at(&mut self) -> bool {
        let caps = self.pattern.prefix.captures(&self.text[self.from..self.to]);
        self.record(caps)
    }

    /// `Matcher.matches()`: a match of the whole region.
    pub fn matches(&mut self) -> bool {
        let caps = self.pattern.whole.captures(&self.text[self.from..self.to]);
        self.record(caps)
    }

    /// `Matcher.region(start, end)`: resets the matcher and limits it to a part of the text.
    /// Anchors match at the region's bounds, as with Java's default anchoring bounds.
    pub fn region(&mut self, start: usize, end: usize) {
        self.from = start;
        self.to = end;
        self.first = None;
        self.last = 0;
        self.groups.clear();
    }

    /// `Matcher.group(i)`, `None` for a group that did not take part (Java's `null`).
    pub fn group(&self, i: usize) -> Option<&'t str> {
        self.groups
            .get(i)
            .copied()
            .flatten()
            .map(|(s, e)| &self.text[s..e])
    }

    /// `Matcher.start()` of the last match.
    pub fn start(&self) -> usize {
        self.groups.first().copied().flatten().map_or(0, |g| g.0)
    }

    /// `Matcher.end(i)`; 0 stands in for Java's -1 of a group that did not take part.
    pub fn end(&self, i: usize) -> usize {
        self.groups.get(i).copied().flatten().map_or(0, |g| g.1)
    }

    pub fn text_len(&self) -> usize {
        self.text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_classes_are_ascii() {
        let p = Pattern::new(r"(\w+)\s(\d+)", 0);
        let mut m = p.matcher("é1 ٣ ab 12");
        assert!(m.find());
        assert_eq!((m.group(1), m.group(2)), (Some("ab"), Some("12")));
        assert!(!m.find());
    }

    #[test]
    fn escaped_punctuation_is_literal() {
        let p = Pattern::new(r#"\<game gamecode\=\"[\d\-]+\"[^\>]*\>"#, 0);
        assert!(p.is_found(r#"x <game gamecode="12-3" a="b"> y"#));
        let p = Pattern::new(r"[-\w\s\.\ ]+", 0);
        let mut m = p.matcher("a-b c.d,");
        assert!(m.find());
        assert_eq!(m.group(0), Some("a-b c.d"));
    }

    #[test]
    fn dot_and_anchors() {
        let p = Pattern::new("a.*b", 0);
        assert!(!p.is_found("a\rb"));
        assert!(Pattern::new("a.*b", DOTALL).is_found("a\r\nb"));
        let p = Pattern::new("^x$", MULTILINE);
        let mut m = p.matcher("a\r\nx\r\nb");
        assert!(m.find());
        assert_eq!(m.start(), 3);
        assert!(!Pattern::new("^x$", 0).is_found("a\nx\nb"));
        assert!(Pattern::new("x$", 0).is_found("ax\r\n"));
    }

    #[test]
    fn matcher_state() {
        // find() continues after the previous match; region() restarts inside the region.
        let p = Pattern::new(r"(\d)(x)?", 0);
        let mut m = p.matcher("1x2 3");
        assert!(m.find());
        assert_eq!((m.group(0), m.group(2)), (Some("1x"), Some("x")));
        assert!(m.find());
        assert_eq!((m.group(0), m.group(2), m.end(2)), (Some("2"), None, 0));
        m.region(4, 5);
        assert!(m.looking_at());
        assert_eq!(m.group(1), Some("3"));
        assert!(m.matches());
        m.region(0, 5);
        assert!(!m.matches());
        assert!(m.looking_at());
        assert_eq!(m.end(0), 2);
    }

    #[test]
    fn lazy_and_alternation_follow_backtracking_order() {
        let p = Pattern::new(r"(.*?([\d\.\,]*)) Hold", 0);
        let mut m = p.matcher("Bounty $10+$1 Hold'em");
        assert!(m.find());
        assert_eq!(m.group(2), Some("1"));
        let p = Pattern::new(r"(a|ab)(c|bcd)(d*)", 0);
        let mut m = p.matcher("abcd");
        assert!(m.find());
        assert_eq!(
            (m.group(1), m.group(2), m.group(3)),
            (Some("a"), Some("bcd"), Some(""))
        );
    }

    #[test]
    fn unsupported_constructs_are_refused() {
        assert!(translate(r"a*+", 0).is_err());
        assert!(translate(r"(?=a)", 0).is_err());
        assert!(translate(r"\1", 0).is_err());
        assert!(translate(r"[a&&b]", 0).is_err());
        assert!(translate(r"a", 2).is_err());
    }
}
