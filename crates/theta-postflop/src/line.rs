//! A line of play as every `.theta` file writes it, for any number of players (docs/reference/saves.md): `x` check, `c` call, `f` fold, `b30` a bet or raise to 30
//! chips on this street, an all-in too, joined by `-`; `/7h` a card, which begins the next street: `x-b30-c-/7h-x-b60`. The root is empty.
//!
//! The 2-way engine's operations name decisions as Pio does: `r:0:c:b30:c:7h:c:b90`, `c` for check and call, a bet by the player's chips over all streets. [`to_file`] and
//! [`from_file`] go between the two; the 3+ way engine's own names are the file's.

use theta_runtime::error::Error;
use theta_runtime::err;

/// Whose turn it is and what lies in front of the two players on this street.
#[derive(Default)]
struct Street {
    /// Each player's chips from the streets before.
    before: f64,
    here: [f64; 2],
    player: usize,
}

impl Street {
    fn faces_a_bet(&self) -> bool {
        self.here[1 - self.player] > self.here[self.player] + theta_runtime::amount::CHIPS_APART
    }

    /// A check or call: IP's check and every call end the street.
    fn passes(&mut self) {
        if self.faces_a_bet() || self.player == 1 {
            *self = Street { before: self.before + self.here[0].max(self.here[1]), ..Street::default() };
        } else {
            self.player = 1;
        }
    }

    fn bets(&mut self, to: f64) {
        self.here[self.player] = to;
        self.player = 1 - self.player;
    }
}

/// Chips as a name has them (`tree::fmt_chips`: six decimals at most), here without a last 0.
pub fn chips(x: f64) -> String {
    let s = crate::tree::fmt_chips(x);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

fn number(token: &str) -> Result<f64, Error> {
    token[1..].parse().ok().filter(|x: &f64| x.is_finite() && *x > 0.0).ok_or_else(|| err!("no bet: {token}"))
}

fn is_card(token: &str) -> bool {
    token.len() == 2 && !token.starts_with(['b', 'c', 'f', 'x']) && crate::cards::parse_card(token).is_some()
}

/// `x` to the last decimal a name has: the engine's name of a bet is of all streets' chips and the file's of this street's, and one has to follow from the
/// other also where an amount has no end (a third of a blind).
fn exact(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// An action as a line has it. `before`: each player's chips from the streets before.
pub fn name_of(a: &crate::tree::Action, before: f64) -> String {
    use crate::tree::Action;
    match a {
        Action::Fold => "f".into(),
        Action::Check => "x".into(),
        Action::Call => "c".into(),
        Action::Bet(to) => format!("b{}", chips(exact(before + to) - exact(before))),
    }
}

/// A line of the 2-way engine (with or without `r:0`) as a file writes it.
pub fn to_file(path: &str) -> Result<String, Error> {
    let rest = path.strip_prefix("r:0").unwrap_or(path);
    let mut at = Street::default();
    let mut out: Vec<String> = vec![];
    for t in rest.split(':').filter(|t| !t.is_empty()) {
        out.push(match t {
            "f" => t.into(),
            "c" => {
                let name = if at.faces_a_bet() { "c" } else { "x" };
                at.passes();
                name.into()
            }
            _ if t.starts_with('b') => {
                let to = number(t)? - at.before;
                at.bets(to);
                format!("b{}", chips(to))
            }
            _ if is_card(t) => format!("/{t}"),
            _ => return Err(err!("no action: {t}")),
        });
    }
    Ok(out.join("-"))
}

/// A file's line for the 2-way engine, from `r:0`.
pub fn from_file(line: &str) -> Result<String, Error> {
    let mut at = Street::default();
    let mut out = String::from("r:0");
    for t in line.split('-').filter(|_| !line.is_empty()) {
        out.push(':');
        match t {
            "f" => out.push('f'),
            "x" | "c" if (t == "c") != at.faces_a_bet() => return Err(err!("{line}: a {} where there is {} bet", if t == "c" { "call" } else { "check" }, if t == "c" { "no" } else { "a" })),
            "x" | "c" => {
                at.passes();
                out.push('c');
            }
            _ if t.starts_with('b') => {
                let to = number(t)?;
                if chips(to) != t[1..] {
                    return Err(err!("{line}: a bet is written b{}, not {t}", chips(to)));
                }
                out.push_str(&format!("b{}", crate::tree::fmt_chips(at.before + to)));
                at.bets(to);
            }
            _ => match t.strip_prefix('/').filter(|c| is_card(c)) {
                Some(card) => out.push_str(card),
                None => return Err(err!("{line}: no action or card: {t}")),
            },
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_there_and_back() {
        for (engine, file) in [
            ("r:0", ""),
            ("r:0:c:b30:c:7h:c:b90", "x-b30-c-/7h-x-b60"),
            ("r:0:b30:b90:b200:f", "b30-b90-b200-f"),
            ("r:0:c:c:5c:b50:c:As:b200", "x-x-/5c-b50-c-/As-b150"),
            ("r:0:b7.50:c:2d:c:b20:c", "b7.5-c-/2d-x-b12.5-c"),
            ("r:0:b3.33:b10.01:c:Td:b10.02", "b3.33-b10.01-c-/Td-b0.01"),
            ("r:0:b40.12:b40.125:c", "b40.12-b40.125-c"),
            ("r:0:b0.333333:c:2d:b0.666667", "b0.333333-c-/2d-b0.333334"),
            ("r:0:b0.037", "b0.037"),
        ] {
            assert_eq!((to_file(engine).unwrap().as_str(), from_file(file).unwrap().as_str()), (file, engine));
        }
        for wrong in ["c", "b30-x", "b", "b-5", "7h", "/7x", "x-r", "bNaN", "b30.0", "b030", "b3e1", "b+30", "x--b30", "-", "x-", "b1.0000001"] {
            assert!(from_file(wrong).is_err(), "{wrong}");
        }
        assert!(to_file("r:0:x").is_err());
    }
}
