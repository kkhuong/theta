//! What is said of a text that is no number where one is asked for, with how to write the number that is meant: for the command line and the operations. The app
//! reads what people type by itself (`js/typed.js`).

/// What kind of number is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Any,
    Whole,
}

/// `"1,5" is no number: write 1.5`; without the last part where nobody can tell what is meant, or it would be refused again.
pub fn no_number(text: &str, asked: Asked) -> String {
    let kind = if asked == Asked::Whole {
        "whole number"
    } else {
        "number"
    };
    match advice(text, asked) {
        Some(number) => format!("\"{text}\" is no {kind}: write {number}"),
        None => format!("\"{text}\" is no {kind}"),
    }
}

/// [`how_to_write`], where the number is of the kind that is asked for: nobody is told to write 1.5 for a count.
pub fn advice(text: &str, asked: Asked) -> Option<String> {
    how_to_write(text).filter(|number| asked == Asked::Any || !number.contains('.'))
}

/// The number as it is written here: a comma before every three digits stands between thousands, as in American amounts, and is left out; any other one
/// comma was meant as the decimal point.
fn how_to_write(text: &str) -> Option<String> {
    if let Some(amount) = text.strip_prefix('-') {
        return how_to_write(amount)
            .filter(|_| !amount.starts_with('-'))
            .map(|number| format!("-{number}"));
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, part) = text
        .split_once('.')
        .map_or((text, None), |(whole, part)| (whole, Some(part)));
    if part.is_some_and(|p| !digits(p)) {
        return None;
    }
    let groups: Vec<&str> = whole.split(',').collect();
    let thousands = groups.iter().all(|g| digits(g))
        && groups[0].len() <= 3
        && !groups[0].starts_with('0')
        && groups[1..].iter().all(|g| g.len() == 3);
    match groups[..] {
        [one] if digits(one) => Some(text.to_string()),
        _ if thousands => Some(text.replace(',', "")),
        [units, decimals]
            if part.is_none() && (units.is_empty() || digits(units)) && digits(decimals) =>
        {
            Some(format!(
                "{}.{decimals}",
                if units.is_empty() { "0" } else { units }
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_number_is_not_told_to_have_decimals() {
        for (text, said) in [
            ("1.5", "\"1.5\" is no whole number"),
            ("1,5", "\"1,5\" is no whole number"),
            ("1,000", "\"1,000\" is no whole number: write 1000"),
        ] {
            assert_eq!(no_number(text, Asked::Whole), said);
        }
    }

    #[test]
    fn a_comma_is_a_decimal_point_or_stands_between_thousands() {
        // The app's reader is held to the same table (theta-server/tests/typed.mjs).
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../theta-server/tests/data/numbers.json"))
                .unwrap();
        for row in table.as_array().unwrap() {
            let text = row["text"].as_str().unwrap();
            let advice = row["write"]
                .as_str()
                .map_or(String::new(), |number| format!(": write {number}"));
            assert_eq!(
                no_number(text, Asked::Any),
                format!("\"{text}\" is no number{advice}")
            );
        }
    }
}
