//! What is said of a text that is no number where one is asked for, with how to write the number that is meant: for the command line and the operations. The app
//! reads what people type by itself (`js/typed.js`).

/// `"1,5" is no number: write 1.5`; without the last part where nobody can tell what is meant.
pub fn no_number(text: &str) -> String {
    match how_to_write(text) {
        Some(number) => format!("\"{text}\" is no number: write {number}"),
        None => format!("\"{text}\" is no number"),
    }
}

/// The number as it is written here: a comma before every three digits stands between thousands, as in American amounts, and is left out; any other one
/// comma was meant as the decimal point.
pub fn how_to_write(text: &str) -> Option<String> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, part) = text.split_once('.').map_or((text, None), |(whole, part)| (whole, Some(part)));
    if part.is_some_and(|p| !digits(p)) {
        return None;
    }
    let groups: Vec<&str> = whole.split(',').collect();
    let thousands = groups.iter().all(|g| digits(g)) && groups[0].len() <= 3 && !groups[0].starts_with('0') && groups[1..].iter().all(|g| g.len() == 3);
    match groups[..] {
        [one] if digits(one) => Some(text.to_string()),
        _ if thousands => Some(text.replace(',', "")),
        [units, decimals] if part.is_none() && (units.is_empty() || digits(units)) && digits(decimals) => {
            Some(format!("{}.{decimals}", if units.is_empty() { "0" } else { units }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comma_is_a_decimal_point_or_stands_between_thousands() {
        for (text, number) in [
            ("1,5", "1.5"), (",5", "0.5"), ("0,125", "0.125"), ("12,50", "12.50"), ("1,0000", "1.0000"), ("1,000", "1000"), ("12,500", "12500"), ("1,234,567", "1234567"), ("1,000.5", "1000.5"), ("100", "100"), ("2.5", "2.5"),
        ] {
            assert_eq!(no_number(text), format!("\"{text}\" is no number: write {number}"));
        }
        for text in ["", "big", "1,2,3", "1,00,000", "1.000,50", "1.2.3", "10x", "-", "1,"] {
            assert_eq!(no_number(text), format!("\"{text}\" is no number"));
        }
    }
}
