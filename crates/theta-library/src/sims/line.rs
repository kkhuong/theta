//! Preflop action lines as the reference packs spell them ("F-F-F-F-F-R2-F": one token per action
//! in the order the seats act, `F` fold, `C` call or limp, `X` check, `R<x>` a raise to x big
//! blinds) and the names the Library gives a spot from its line: "BTN vs BB", "HJ vs BTN 3-bet".
//!
//! Seats are the owner's names (n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB; heads-up SB
//! and BB), seat 0 acts first preflop, the big blind last. Sizes are "to Xbb".

mod error;
pub use error::LineError;

/// One action of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Fold,
    /// A call, or a limp when nobody raised.
    Call,
    Check,
    /// A raise to this many big blinds.
    Raise(f64),
    /// A raise of all there is, to this many big blinds.
    AllIn(f64),
}

/// The tokens of a line ("" is the first decision).
pub fn parse(line: &str) -> Result<Vec<Act>, LineError> {
    let bad = |code: &str| LineError::BadRaise { line: line.to_string(), code: code.to_string() };
    let unknown = |code: &str| LineError::UnknownAction { line: line.to_string(), code: code.to_string() };
    line.split('-')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| match t {
            "F" => Ok(Act::Fold),
            "C" => Ok(Act::Call),
            "X" => Ok(Act::Check),
            _ if t.starts_with('R') => t[1..]
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x > 0.0)
                .map(Act::Raise)
                .ok_or_else(|| bad(t)),
            _ => Err(unknown(t)),
        })
        .collect()
}

/// Who did what on a line: (seat, action) in order, and the seat to act after it.
#[derive(Clone, Debug)]
pub struct Walk {
    pub steps: Vec<(usize, Act)>,
    pub to_act: Option<usize>,
}

/// Plays a line at an n-handed table of `depth` big blinds: a raise to (nearly) the whole stack
/// leaves that seat all-in (it acts no more).
pub fn walk(acts: &[Act], players: usize, depth: f64) -> Result<Walk, LineError> {
    if players < 2 {
        return Err(LineError::FewPlayers);
    }
    let mut folded = vec![false; players];
    let mut allin = vec![false; players];
    let mut seat = 0usize;
    let mut steps = Vec::with_capacity(acts.len());
    let next = |from: usize, folded: &[bool], allin: &[bool]| -> Option<usize> {
        (0..players)
            .map(|k| (from + k) % players)
            .find(|&s| !folded[s] && !allin[s])
    };
    for &act in acts {
        let act = match act {
            Act::Raise(x) if x >= depth - 1.0 => Act::AllIn(x),
            act => act,
        };
        let s = next(seat, &folded, &allin).ok_or(LineError::NobodyLeft)?;
        match act {
            Act::Fold => folded[s] = true,
            Act::AllIn(_) => allin[s] = true,
            _ => {}
        }
        steps.push((s, act));
        seat = (s + 1) % players;
    }
    let live = (0..players).filter(|&s| !folded[s]).count();
    let to_act = if live < 2 {
        None
    } else {
        next(seat, &folded, &allin)
    };
    Ok(Walk { steps, to_act })
}

/// What kind of decision a spot is, for the Library's filters and search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    VsLimp,
    VsOpen,
    Vs3bet,
    Vs4bet,
    Vs5bet,
    /// More than one other player in the pot.
    Multiway,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Open => "open",
            Kind::VsLimp => "vs_limp",
            Kind::VsOpen => "vs_open",
            Kind::Vs3bet => "vs_3bet",
            Kind::Vs4bet => "vs_4bet",
            Kind::Vs5bet => "vs_5bet",
            Kind::Multiway => "multiway",
        }
    }
    pub fn from_id(id: &str) -> Option<Kind> {
        [
            Kind::Open,
            Kind::VsLimp,
            Kind::VsOpen,
            Kind::Vs3bet,
            Kind::Vs4bet,
            Kind::Vs5bet,
            Kind::Multiway,
        ]
        .into_iter()
        .find(|k| k.id() == id)
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Open => "Open",
            Kind::VsLimp => "vs limp",
            Kind::VsOpen => "vs open",
            Kind::Vs3bet => "vs 3-bet",
            Kind::Vs4bet => "vs 4-bet",
            Kind::Vs5bet => "vs 5-bet",
            Kind::Multiway => "Multiway",
        }
    }
}

/// The Library's name of a decision: title ("BTN vs BB"), the line in words ("BTN open to 2bb"),
/// the seat to act, the other player of a 2-way line and the kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotName {
    pub title: String,
    pub sub: String,
    pub hero: String,
    pub villain: Option<String>,
    pub kind: Kind,
}

fn bb(x: f64) -> String {
    let t = format!("{:.2}", x);
    let t = t.trim_end_matches('0').trim_end_matches('.');
    format!("{t}bb")
}

/// Names the decision after `line` of an n-handed table of `depth` big blinds, `hero` the seat to act.
pub fn name(acts: &[Act], players: usize, depth: f64, hero: usize) -> Result<SpotName, LineError> {
    Ok(name_of(&walk(acts, players, depth)?.steps, players, hero))
}

/// The same of a line whose seats are known, and which raises are all-in: a table of any stacks.
pub fn name_of(steps: &[(usize, Act)], players: usize, hero: usize) -> SpotName {
    let names = theta_preflop::positions::names(players);
    let seat = |s: usize| names.get(s).copied().unwrap_or("?").to_string();
    let mut raises = 0usize;
    let mut words = Vec::new();
    let mut voluntary: Vec<usize> = Vec::new();
    let mut last_raiser = None;
    let mut limper = None;
    for &(s, act) in steps {
        let who = seat(s);
        match act {
            Act::Fold | Act::Check => continue,
            Act::Call if raises == 0 => {
                words.push(format!("{who} limp"));
                limper.get_or_insert(s);
            }
            Act::Call => words.push(format!("{who} call")),
            Act::Raise(x) | Act::AllIn(x) => {
                raises += 1;
                let what = match raises {
                    1 if limper.is_some() => "iso".to_string(),
                    1 => "open".to_string(),
                    n => format!("{}-bet", n + 1),
                };
                words.push(if matches!(act, Act::AllIn(_)) {
                    format!("{who} {what} all-in {}", bb(x))
                } else {
                    format!("{who} {what} to {}", bb(x))
                });
                last_raiser = Some(s);
            }
        }
        if !voluntary.contains(&s) {
            voluntary.push(s);
        }
    }
    let hero_name = seat(hero);
    let others: Vec<usize> = voluntary.iter().copied().filter(|&s| s != hero).collect();
    let kind = if others.len() > 1 {
        Kind::Multiway
    } else {
        match raises {
            0 if limper.is_some() => Kind::VsLimp,
            0 => Kind::Open,
            1 => Kind::VsOpen,
            2 => Kind::Vs3bet,
            3 => Kind::Vs4bet,
            _ => Kind::Vs5bet,
        }
    };
    let villain = others
        .first()
        .map(|&s| seat(s))
        .or_else(|| last_raiser.filter(|&s| s != hero).map(seat));
    let title = match (kind, voluntary.first()) {
        (Kind::Open, _) => format!("{hero_name} open"),
        (Kind::VsLimp, _) => format!(
            "{hero_name} vs {} limp",
            villain.clone().unwrap_or_default()
        ),
        (_, Some(&first)) if first != hero => {
            let mut t = format!("{} vs {hero_name}", seat(first));
            if raises >= 2 {
                t.push_str(&format!(" {}-bet", raises + 1));
            }
            t
        }
        (_, _) => {
            let other = last_raiser
                .filter(|&s| s != hero)
                .map(seat)
                .unwrap_or_default();
            format!("{hero_name} vs {other} {}-bet", raises + 1)
        }
    };
    let sub = if words.is_empty() {
        format!("{hero_name} first in")
    } else {
        words.join(", ")
    };
    SpotName {
        title,
        sub,
        hero: hero_name,
        villain,
        kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::positions::names;

    fn named(line: &str, players: usize, depth: f64) -> SpotName {
        let acts = parse(line).unwrap();
        let hero = walk(&acts, players, depth).unwrap().to_act.unwrap();
        name(&acts, players, depth, hero).unwrap()
    }

    #[test]
    fn seats_are_the_last_n_of_owners_names() {
        assert_eq!(names(8), ["U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"]);
        assert_eq!(names(6), ["LJ", "HJ", "CO", "BTN", "SB", "BB"]);
        assert_eq!(names(2), ["SB", "BB"]);
    }

    #[test]
    fn names_of_the_usual_spots() {
        let s = named("F-F-F-F-F", 8, 25.0);
        assert_eq!(
            (s.title.as_str(), s.sub.as_str(), s.kind),
            ("BTN open", "BTN first in", Kind::Open)
        );
        let s = named("F-F-F-F-F-R2-F", 8, 25.0);
        assert_eq!(
            (s.title.as_str(), s.sub.as_str(), s.kind),
            ("BTN vs BB", "BTN open to 2bb", Kind::VsOpen)
        );
        assert_eq!(s.villain.as_deref(), Some("BTN"));
        let s = named("F-F-F-R2-F-R5-F-F", 8, 25.0);
        assert_eq!(
            (s.title.as_str(), s.sub.as_str(), s.kind),
            (
                "HJ vs BTN 3-bet",
                "HJ open to 2bb, BTN 3-bet to 5bb",
                Kind::Vs3bet
            )
        );
        assert_eq!(s.hero, "HJ");
        let s = named("F-F-F-F-F-F-C", 8, 25.0);
        assert_eq!((s.title.as_str(), s.kind), ("BB vs SB limp", Kind::VsLimp));
        let s = named("F-F-F-F-F-R25", 8, 25.0);
        assert_eq!(s.sub, "BTN open all-in 25bb");
        let short = [(0, Act::AllIn(10.0)), (1, Act::Raise(24.0))];
        assert_eq!(name_of(&short, 8, 2).sub, "U8 open all-in 10bb, U7 3-bet to 24bb");
        let s = named("R2-C", 8, 25.0);
        assert_eq!(s.kind, Kind::Multiway);
        let s = named("", 2, 15.0);
        assert_eq!(s.title, "SB open");
    }

    #[test]
    fn bad_lines_are_errors() {
        assert!(parse("F-Q").is_err());
        assert!(parse("R").is_err());
        assert!(walk(&parse("F-F-F").unwrap(), 2, 10.0).is_err());
    }
}
