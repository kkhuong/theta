//! The Java library calls HRC's parsers lean on, with their exact behaviour:
//! number parsing (`C_mX_`, `DecimalFormat`, `Double.parseDouble`), rounding,
//! `String` helpers that count UTF-16 units, `BufferedReader.readLine`, and
//! the card notation of `C_mU_`.
//!
//! A Java exception becomes an `Err`; the caller rejects the hand, as HRC's
//! `C_mS_.m1890_a` does by turning every exception into its parse error.

/// Result of a step that throws in Java.
pub type Thrown<T> = Result<T, String>;

/// `Math.round(double)`: the closest `long`, ties towards positive infinity.
pub fn round(x: f64) -> i64 {
    if x.is_nan() {
        return 0;
    }
    let floor = x.floor();
    // x - floor is exact, so this is not the naive floor(x + 0.5).
    let r = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    r as i64 // saturates like Java
}

/// `Math.round(chips * 100.0)`: HRC's conversion to hundredths of a chip.
pub fn to_hundredths(chips: f64) -> i64 {
    round(chips * 100.0)
}

/// What is said of a hand in which something looked for is not there.
pub const CUT_OFF: &str = "the hand is cut off, or a line of it is missing or unlike the others";

/// `String.length()`.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `s.substring(0, n)`; an error where Java throws (`n` beyond the end). A cut
/// through a surrogate pair is also an error: no caller could use the result.
pub fn utf16_prefix(s: &str, n: usize) -> Thrown<&str> {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units == n {
            return Ok(&s[..i]);
        }
        units += c.len_utf16();
        if units > n {
            return Err("substring splits a character".into());
        }
    }
    if units == n {
        Ok(s)
    } else {
        Err(CUT_OFF.into())
    }
}

/// At most the first `n` UTF-16 units, as `length() > n ? substring(0, n) : s`.
pub fn utf16_truncate(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// The lines `BufferedReader.readLine` returns: ended by `\n`, `\r` or `\r\n`.
pub fn lines(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            b'\r' => {
                out.push(&s[start..i]);
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() {
        out.push(&s[start..]);
    }
    out
}

/// `s.split(sep)` for a literal separator: trailing empty strings are dropped.
pub fn split<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    let mut parts: Vec<&str> = s.split(sep).collect();
    while parts.len() > 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    if parts.len() == 1 && parts[0].is_empty() && !s.is_empty() {
        parts.pop();
    }
    parts
}

/// `String.trim()`: strips characters up to U+0020 from both ends.
pub fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `Character.isWhitespace`.
fn is_java_whitespace(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\x1C'..='\x1F')
        || (c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}' | '\u{85}'))
}

/// `String.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_java_whitespace)
}

/// `C_mX_.m1900_a`: an amount in any of the sites' notations ("1,500",
/// "$0.25", "1.500,50"). Everything but digits, `,` and `.` is ignored; a
/// separator followed by exactly one or two digits is a decimal point.
pub fn amount(text: Option<&str>) -> Thrown<f64> {
    let text = text.ok_or("amount missing")?;
    let kept: Vec<char> = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let mut divisor = 1.0;
    if kept.len() > 2 {
        if let Some(pos) = kept.iter().rposition(|c| *c == ',' || *c == '.') {
            if pos > 0 {
                match kept.len() - pos {
                    2 => divisor = 10.0,
                    3 => divisor = 100.0,
                    _ => {}
                }
            }
        }
    }
    let digits: String = kept.iter().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return Ok(0.0);
    }
    // Long.parseLong
    let value: i64 = digits
        .parse()
        .map_err(|_| format!("number too large: {digits}"))?;
    Ok(value as f64 / divisor)
}

/// `C_mX_.m1902_a`: buy-in and fee from "$10+$1" (or "$5+$5+$1": prize pool
/// parts are added up). HRC's cleanup of the text is a `String.replace` with a
/// regular expression as its literal, so it does nothing; the same here.
pub fn buy_in(text: Option<&str>) -> Thrown<[f64; 2]> {
    let text = text.ok_or("buy-in missing")?;
    let parts: Vec<&str> = text.split(['+', '-']).filter(|p| !p.is_empty()).collect();
    Ok(match parts.len() {
        1 => [amount(Some(parts[0]))?, 0.0],
        2 => [amount(Some(parts[0]))?, amount(Some(parts[1]))?],
        3 => [
            amount(Some(parts[0]))? + amount(Some(parts[1]))?,
            amount(Some(parts[2]))?,
        ],
        _ => [0.0, 0.0],
    })
}

/// `C_mX_.m1905_a`: "small/big[/ante]" split at the slashes, as `[big, small, ante]`.
/// `None` is Java's `null` (the caller then fails on it).
pub fn blinds(parts: &[&str]) -> Thrown<Option<[f64; 3]>> {
    if parts.len() > 3 || parts.len() < 2 {
        return Ok(None);
    }
    let mut v = [0.0; 3];
    for (i, p) in parts.iter().enumerate() {
        v[i] = amount(Some(p))?;
    }
    Ok(Some(if parts.len() == 2 {
        [v[1], v[0], 0.0]
    } else {
        [v[1], v[0], v[2]]
    }))
}

/// `new DecimalFormat("#,##0", ENGLISH).parse(text).doubleValue()` (the same
/// for "#,##0.00"): digits with `,` ignored and at most one `.`, up to the
/// first other character. No digit at all is a `ParseException`.
pub fn decimal(text: Option<&str>) -> Thrown<f64> {
    let text = text.ok_or("number missing")?;
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let mut number = String::new();
    let mut seen_digit = false;
    let mut seen_point = false;
    for c in body.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            seen_digit = true;
        } else if c == '.' && !seen_point {
            number.push('.');
            seen_point = true;
        } else if c == ',' && !seen_point {
            // grouping separator
        } else {
            break;
        }
    }
    if !seen_digit {
        return Err(format!("Unparseable number: \"{text}\""));
    }
    let value: f64 = number
        .parse()
        .map_err(|_| format!("Unparseable number: \"{text}\""))?;
    Ok(if negative { -value } else { value })
}

/// `Double.parseDouble` for the decimal notation the parsers can hand it
/// (digits, one point, optional sign and exponent, surrounding whitespace).
pub fn parse_double(text: Option<&str>) -> Thrown<f64> {
    let text = text.ok_or("number missing")?;
    let t = trim(text);
    let bad = || format!("For input string: \"{text}\"");
    let mut rest = t.strip_prefix(['+', '-']).unwrap_or(t);
    if let Some(r) = rest.strip_suffix(['f', 'F', 'd', 'D']) {
        rest = r;
    }
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    let digits = mantissa.chars().filter(char::is_ascii_digit).count();
    let points = mantissa.chars().filter(|c| *c == '.').count();
    if digits == 0 || points > 1 || digits + points != mantissa.len() {
        return Err(bad());
    }
    if let Some(e) = exponent {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if e.is_empty() || !e.chars().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
    }
    let end = t.len()
        - if rest.len() < t.strip_prefix(['+', '-']).unwrap_or(t).len() {
            1
        } else {
            0
        };
    t[..end].parse().map_err(|_| bad())
}

/// `Integer.parseInt`.
pub fn parse_int(text: Option<&str>) -> Thrown<i32> {
    let text = text.ok_or("number missing")?;
    // Java accepts a leading '+' or '-' and nothing else but digits.
    if text.is_empty()
        || !text
            .strip_prefix(['+', '-'])
            .unwrap_or(text)
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return Err(format!("For input string: \"{text}\""));
    }
    text.parse()
        .map_err(|_| format!("For input string: \"{text}\""))
}

/// `C_mU_.m1895_a`: rank of a card as the first bit of its four (-64 if unknown).
fn rank_bits(c: char) -> i32 {
    match c {
        '2'..='9' => (c as i32 - '2' as i32) * 4,
        'T' => 32,
        'J' => 36,
        'Q' => 40,
        'K' => 44,
        'A' => 48,
        _ => -64,
    }
}

/// `C_mU_.m1898_b`: suit of a card, 1 to 4 (-64 if unknown).
fn suit_bits(c: char) -> i32 {
    match c {
        'c' | 'C' => 1,
        'd' | 'D' => 2,
        'h' | 'H' => 3,
        's' | 'S' => 4,
        _ => -64,
    }
}

/// `1L << (byte) n`: Java shifts by the low six bits.
fn bit(n: i32) -> u64 {
    1u64 << ((n as i8 as i32) & 63)
}

fn card_pairs(text: &str) -> Thrown<Vec<(char, char)>> {
    // replaceAll("\\W", "")
    let kept: Vec<char> = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    // The loop counter is a Java byte: it wraps after 126 and substring throws.
    if !kept.len().is_multiple_of(2) || kept.len() > 126 {
        return Err(format!("not a list of cards: \"{text}\""));
    }
    Ok(kept.chunks(2).map(|p| (p[0], p[1])).collect())
}

/// `C_mU_.m1897_a`: cards such as "Ah Kd" or "[ 5c, 6d, 7h ]" as HRC's
/// hand-history card set: bit `4 * rank + suit` with ranks 0 (deuce) to 12
/// and suits 1 (clubs) to 4 (spades). This is the engine's card set
/// ([`theta_preflop::cards::CardSet`]) shifted left by one. Unknown ranks or suits
/// are not an error in HRC and set some other bit; the same bits here.
pub fn cards(text: Option<&str>) -> Thrown<u64> {
    let text = text.ok_or("cards missing")?;
    Ok(card_pairs(text)?
        .into_iter()
        .fold(0, |set, (r, s)| set | bit(rank_bits(r) + suit_bits(s))))
}

/// `C_nr.m2058_a`: the same with the suit written first ("H7 DA").
pub fn cards_suit_first(text: Option<&str>) -> Thrown<u64> {
    let text = text.ok_or("cards missing")?;
    Ok(card_pairs(text)?
        .into_iter()
        .fold(0, |set, (s, r)| set | bit(suit_bits(s) + rank_bits(r))))
}

/// `C_mU_.m1896_a`: the cards of a set, highest first.
pub fn card_names(set: u64) -> Vec<String> {
    (1..=52u32)
        .rev()
        .filter(|b| set & (1u64 << b) != 0)
        .map(|b| theta_preflop::cards::card_name((b - 1) as u8))
        .collect()
}

/// `C_mO_.m1877_a`: the hand class (0..169, as [`theta_preflop::hands`]) of two hole
/// cards in hand-history notation, -1 if there are none.
pub fn hand_class(set: u64) -> i32 {
    if (set as i64) <= 0 {
        return -1;
    }
    let low = set.trailing_zeros() as i32;
    let high = (set & !(1u64 << low)).trailing_zeros() as i32;
    let (a, b) = (low - 1, high - 1);
    // Java's / and % truncate towards zero, as Rust's do.
    if a % 4 == b % 4 {
        (a / 4).max(b / 4) * 13 + (a / 4).min(b / 4)
    } else {
        (a / 4).min(b / 4) * 13 + (a / 4).max(b / 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding() {
        assert_eq!(round(0.5), 1);
        assert_eq!(round(-0.5), 0);
        assert_eq!(round(0.49999999999999994), 0);
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-2.5), -2);
        assert_eq!(to_hundredths(0.29), 29);
        assert_eq!(to_hundredths(1.005), 100); // 100.49999999999999
    }

    #[test]
    fn amounts() {
        let a = |s| amount(Some(s)).unwrap();
        assert_eq!(a("1,500"), 1500.0);
        assert_eq!(a("$0.25"), 0.25);
        assert_eq!(a("1.500,50"), 1500.5);
        assert_eq!(a("10.5"), 10.5);
        assert_eq!(a("1.5"), 1.5);
        assert_eq!(a(".5"), 5.0); // too short to have a decimal point
        assert_eq!(a("15"), 15.0);
        assert_eq!(a("2,5"), 2.5);
        assert_eq!(a("abc"), 0.0);
        assert!(amount(Some("99999999999999999999")).is_err());
        assert!(amount(None).is_err());
        assert_eq!(buy_in(Some("$10+$1 USD ")).unwrap(), [10.0, 1.0]);
        assert_eq!(buy_in(Some("$5+$5+$1")).unwrap(), [10.0, 1.0]);
        assert_eq!(buy_in(Some("Freeroll ")).unwrap(), [0.0, 0.0]);
        assert_eq!(buy_in(Some("1+2+3+4")).unwrap(), [0.0, 0.0]);
        assert_eq!(blinds(&["10", "20"]).unwrap(), Some([20.0, 10.0, 0.0]));
        assert_eq!(blinds(&["10", "20", "3"]).unwrap(), Some([20.0, 10.0, 3.0]));
        assert_eq!(blinds(&["10"]).unwrap(), None);
    }

    #[test]
    fn decimal_format() {
        let d = |s| decimal(Some(s));
        assert_eq!(d("1,500"), Ok(1500.0));
        assert_eq!(d("1,500.50"), Ok(1500.5));
        assert_eq!(d("12x"), Ok(12.0));
        assert_eq!(d("1.2.3"), Ok(1.2));
        assert_eq!(d("1.2,3"), Ok(1.2));
        assert_eq!(d(",5"), Ok(5.0));
        assert_eq!(d("-7"), Ok(-7.0));
        assert!(d(",").is_err());
        assert!(d("").is_err());
        assert!(d(" 5").is_err());
        assert!(decimal(None).is_err());
    }

    #[test]
    fn doubles_and_ints() {
        let p = |s| parse_double(Some(s));
        assert_eq!(p("10.50"), Ok(10.5));
        assert_eq!(p(" 5. "), Ok(5.0));
        assert_eq!(p(".5"), Ok(0.5));
        assert_eq!(p("1e2"), Ok(100.0));
        assert_eq!(p("-3.5d"), Ok(-3.5));
        assert!(p("1,000.5").is_err());
        assert!(p("1.2.3").is_err());
        assert!(p(".").is_err());
        assert!(p("").is_err());
        assert_eq!(parse_int(Some("07")), Ok(7));
        assert_eq!(parse_int(Some("-3")), Ok(-3));
        assert!(parse_int(Some("")).is_err());
        assert!(parse_int(Some("3 ")).is_err());
        assert!(parse_int(Some("99999999999")).is_err());
    }

    #[test]
    fn strings() {
        assert_eq!(lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
        assert_eq!(lines("a\n"), ["a"]);
        assert_eq!(lines(""), Vec::<&str>::new());
        assert_eq!(split("10/20/", "/"), ["10", "20"]);
        assert_eq!(split("", "/"), [""]);
        assert_eq!(split("/", "/"), Vec::<&str>::new());
        assert_eq!(utf16_len("a€😀"), 4);
        assert_eq!(utf16_prefix("a€😀b", 4), Ok("a€😀"));
        assert!(utf16_prefix("a€😀b", 3).is_err());
        assert!(utf16_prefix("ab", 3).is_err());
        assert_eq!(utf16_truncate("a😀b", 2), "a");
        assert_eq!(strip("\u{2003} a \n"), "a");
        assert_eq!(strip("\u{A0}a"), "\u{A0}a");
    }

    #[test]
    fn card_sets() {
        let set = cards(Some("[Ah Kd]")).unwrap();
        assert_eq!(set, 2322168557862912);
        assert_eq!(card_names(set), ["Ah", "Kd"]);
        assert_eq!(hand_class(set), 155);
        assert_eq!(theta_preflop::hands::class_name(155), "AKo");
        assert_eq!(set >> 1, theta_preflop::cards::parse_cards("AhKd").unwrap());
        assert_eq!(cards_suit_first(Some("HA DK")).unwrap(), set);
        assert_eq!(hand_class(0), -1);
        assert!(cards(Some("Ah K")).is_err());
        // Unknown characters are not rejected by HRC; they set some bit.
        assert_eq!(cards(Some("Xx")).unwrap(), 1);
    }
}
