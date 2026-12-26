//! Finding spots: the token search ("BTN vs BB 25bb ICM bubble" read into filters), the filters of
//! the Library's tree and switches, the near spots when nothing matches exactly (other depths,
//! other stages, other formats), and the tree's counts (Format › stage › players › depth).

use super::line::{self, Kind};
use super::{players_label, Entry, Format, Source, Stage, State};
use serde_json::{json, Value};

/// What a query or the tree asks for. Empty fields do not filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub format: Option<Format>,
    pub stage: Option<Stage>,
    pub players: Option<usize>,
    pub depth: Option<f64>,
    pub kind: Option<Kind>,
    /// Seats that must be in the spot (the player to act or the other player).
    pub positions: Vec<String>,
    /// Words that must be in the title, line or pack.
    pub words: Vec<String>,
    /// Sources shown (empty: all).
    pub sources: Vec<Source>,
    pub favourites_only: bool,
    /// Only entries whose solution is on this computer.
    pub on_disk_only: bool,
}

/// One token the search read, for the app to show as a removable chip.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    /// What it sets: position, depth, format, stage, players, source, kind, word.
    pub field: &'static str,
    pub text: String,
}

const POSITIONS: [&str; 9] = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];

/// Reads a search into filters. Phrases ("near bubble", "final table", "range library", "heads
/// up", "chip ev") count as one token; "vs" and "mtt" are skipped.
pub fn parse_query(text: &str) -> (Filter, Vec<Token>) {
    let mut t = format!(
        " {} ",
        text.to_ascii_lowercase().replace([',', ';', '·', '/'], " ")
    );
    for (phrase, joined) in [
        (" near bubble ", " near-bubble "),
        (" final table ", " final-table "),
        (" range library ", " range-library "),
        (" heads up ", " heads-up "),
        (" chip ev ", " chipev "),
        (" 3 bet ", " 3bet "),
        (" 4 bet ", " 4bet "),
        (" 5 bet ", " 5bet "),
    ] {
        while t.contains(phrase) {
            t = t.replace(phrase, joined);
        }
    }
    let mut f = Filter::default();
    let mut tokens = Vec::new();
    let mut push = |field: &'static str, text: &str| {
        tokens.push(Token {
            field,
            text: text.to_string(),
        })
    };
    for w in t.split_whitespace() {
        let upper = w.to_ascii_uppercase();
        let num = w
            .trim_end_matches("bb")
            .parse::<f64>()
            .ok()
            .filter(|x| *x > 0.0 && *x <= 1000.0);
        match w {
            "vs" | "v" | "mtt" | "versus" => continue,
            _ if POSITIONS.contains(&upper.as_str()) => {
                if !f.positions.contains(&upper) {
                    f.positions.push(upper.clone());
                    push("position", &upper);
                }
            }
            _ if num.is_some() && !w.contains("max") => {
                f.depth = num;
                push(
                    "depth",
                    &format!("{}bb", super::num_text(num.unwrap_or(0.0))),
                );
            }
            "icm" => {
                f.format = Some(Format::Icm);
                push("format", "MTT ICM");
            }
            "chipev" | "chip" | "cev" | "chip-ev" => {
                f.format = Some(Format::ChipEv);
                push("format", "MTT ChipEV");
            }
            "cash" => {
                f.format = Some(Format::Cash);
                push("format", "Cash");
            }
            "bounty" | "pko" | "ko" => {
                f.format = Some(Format::Bounty);
                push("format", "Bounty");
            }
            "bubble" => {
                f.stage = Some(Stage::Bubble);
                push("stage", "Bubble");
            }
            "near-bubble" | "nearbubble" => {
                f.stage = Some(Stage::NearBubble);
                push("stage", "Near bubble");
            }
            "itm" => {
                f.stage = Some(Stage::Itm);
                push("stage", "ITM");
            }
            "ft" | "final-table" | "final" => {
                f.stage = Some(Stage::FinalTable);
                push("stage", "Final table");
            }
            "hu" | "heads-up" | "headsup" => {
                f.players = Some(2);
                push("players", "Heads-up");
            }
            _ if w.ends_with("max") || w.ends_with("-max") => match w
                .trim_end_matches("max")
                .trim_end_matches('-')
                .parse::<usize>()
            {
                Ok(n) if (2..=10).contains(&n) => {
                    f.players = Some(n);
                    push("players", &players_label(n));
                }
                _ => {
                    f.words.push(w.to_string());
                    push("word", w);
                }
            },
            "theta" => {
                f.sources = vec![Source::Theta];
                push("source", "Theta");
            }
            "gtow" | "wizard" => {
                f.sources = vec![Source::GtowPack];
                push("source", "GTOW pack");
            }
            "octopi" => {
                f.sources = vec![Source::OctopiPack];
                push("source", "Octopi pack");
            }
            "range-library" | "rl" => {
                f.sources = vec![Source::RangeLibrary];
                push("source", "Range Library");
            }
            "open" | "rfi" | "opens" => {
                f.kind = Some(Kind::Open);
                push("kind", "Open");
            }
            "limp" | "limps" => {
                f.kind = Some(Kind::VsLimp);
                push("kind", "vs limp");
            }
            "3bet" | "3-bet" | "3b" => {
                f.kind = Some(Kind::Vs3bet);
                push("kind", "vs 3-bet");
            }
            "4bet" | "4-bet" | "4b" => {
                f.kind = Some(Kind::Vs4bet);
                push("kind", "vs 4-bet");
            }
            "5bet" | "5-bet" | "5b" => {
                f.kind = Some(Kind::Vs5bet);
                push("kind", "vs 5-bet");
            }
            _ => {
                f.words.push(w.to_string());
                push("word", w);
            }
        }
    }
    // "BB vs BTN open": two seats and "open" is the decision against the open.
    if f.kind == Some(Kind::Open) && f.positions.len() >= 2 {
        f.kind = Some(Kind::VsOpen);
        if let Some(t) = tokens.iter_mut().find(|t| t.field == "kind") {
            t.text = "vs open".into();
        }
    }
    (f, tokens)
}

impl Filter {
    /// Whether an entry passes; `favourite` tells whether it is a favourite.
    pub fn matches(&self, e: &Entry, favourite: bool) -> bool {
        if !self.sources.is_empty() && !self.sources.contains(&e.source) {
            return false;
        }
        if self.favourites_only && !favourite {
            return false;
        }
        if self.on_disk_only && !e.state.on_disk() {
            return false;
        }
        if self.format.is_some_and(|f| f != e.format) {
            return false;
        }
        if self.stage.is_some() && self.stage != e.stage {
            return false;
        }
        if self.players.is_some_and(|p| p != e.players) {
            return false;
        }
        if self.depth.is_some_and(|d| (d - e.depth).abs() > 0.01) {
            return false;
        }
        if self.kind.is_some_and(|k| k != e.kind) {
            return false;
        }
        let seats = [Some(e.hero.as_str()), e.villain.as_deref()];
        if !self
            .positions
            .iter()
            .all(|p| seats.contains(&Some(p.as_str())))
        {
            return false;
        }
        let hay = format!("{} {} {} {}", e.title, e.sub, e.pack, e.tree).to_ascii_lowercase();
        self.words.iter().all(|w| hay.contains(w.as_str()))
    }

    /// Combines the tree's and switches' filter with a search's: the search wins where it sets a field.
    pub fn and(mut self, q: &Filter) -> Filter {
        self.format = q.format.or(self.format);
        self.stage = q.stage.or(self.stage);
        self.players = q.players.or(self.players);
        self.depth = q.depth.or(self.depth);
        self.kind = q.kind.or(self.kind);
        self.positions.extend(q.positions.iter().cloned());
        self.words.extend(q.words.iter().cloned());
        if !q.sources.is_empty() {
            self.sources = if self.sources.is_empty() {
                q.sources.clone()
            } else {
                q.sources
                    .iter()
                    .copied()
                    .filter(|s| self.sources.contains(s))
                    .collect()
            };
        }
        self.favourites_only |= q.favourites_only;
        self.on_disk_only |= q.on_disk_only;
        self
    }
}

/// The order of a list of spots: seat to act (first seat first), the decision (open, vs open, ..),
/// depth, Theta before the reference sources.
pub fn sort(list: &mut [&Entry]) {
    let seat = |e: &Entry| {
        line::seat_names(e.players)
            .iter()
            .position(|s| *s == e.hero)
            .unwrap_or(9)
    };
    let kind = |e: &Entry| {
        [
            Kind::Open,
            Kind::VsLimp,
            Kind::VsOpen,
            Kind::Vs3bet,
            Kind::Vs4bet,
            Kind::Vs5bet,
            Kind::Multiway,
        ]
        .iter()
        .position(|k| *k == e.kind)
        .unwrap_or(9)
    };
    list.sort_by(|a, b| {
        kind(a)
            .cmp(&kind(b))
            .then(seat(a).cmp(&seat(b)))
            .then(a.villain.cmp(&b.villain))
            .then(a.depth.total_cmp(&b.depth))
            .then(a.source.cmp(&b.source))
            .then(a.pack.cmp(&b.pack))
            .then(a.id.cmp(&b.id))
    });
}

/// The near spots of a search that found nothing: the same spot at other depths (nearest first),
/// at other stages, in other formats.
pub fn near<'a>(
    entries: &'a [Entry],
    f: &Filter,
    is_fav: &dyn Fn(&Entry) -> bool,
    limit: usize,
) -> Vec<(&'static str, Vec<&'a Entry>)> {
    let mut groups = Vec::new();
    let mut relax = |name: &'static str, g: Filter| {
        let mut list: Vec<&Entry> = entries.iter().filter(|e| g.matches(e, is_fav(e))).collect();
        sort(&mut list);
        if let Some(d) = f.depth {
            list.sort_by(|a, b| (a.depth - d).abs().total_cmp(&(b.depth - d).abs()));
        }
        list.truncate(limit);
        if !list.is_empty() {
            groups.push((name, list));
        }
    };
    if f.depth.is_some() {
        relax(
            "other_depths",
            Filter {
                depth: None,
                ..f.clone()
            },
        );
    }
    if f.stage.is_some() {
        relax(
            "other_stages",
            Filter {
                stage: None,
                ..f.clone()
            },
        );
    }
    if f.format.is_some() {
        relax(
            "other_formats",
            Filter {
                format: None,
                stage: None,
                ..f.clone()
            },
        );
    }
    if f.depth.is_some() && f.stage.is_some() {
        relax(
            "other_depths_and_stages",
            Filter {
                depth: None,
                stage: None,
                ..f.clone()
            },
        );
    }
    groups
}

/// The labels of the near groups.
pub fn near_label(group: &str) -> &'static str {
    match group {
        "other_depths" => "Other depths",
        "other_stages" => "Other stages",
        "other_formats" => "Other formats",
        _ => "Other depths and stages",
    }
}

/// The tree's nodes with counts, in the owner's order: Format › stage (ICM, bounty) › players › depth.
pub fn tree(entries: &[&Entry]) -> Value {
    let mut formats = Vec::new();
    for format in Format::ALL {
        let of: Vec<&Entry> = entries
            .iter()
            .copied()
            .filter(|e| e.format == format)
            .collect();
        let children = if format.staged() {
            Stage::ALL
                .into_iter()
                .filter_map(|stage| {
                    let sub: Vec<&Entry> = of.iter().copied().filter(|e| e.stage.unwrap_or(Stage::Other) == stage).collect();
                    (!sub.is_empty()).then(|| json!({"id": stage.id(), "label": stage.label(), "count": sub.len(), "children": players_nodes(&sub)}))
                })
                .collect()
        } else {
            players_nodes(&of)
        };
        formats.push(json!({"id": format.id(), "label": format.label(), "count": of.len(), "children": children}));
    }
    Value::Array(formats)
}

fn players_nodes(entries: &[&Entry]) -> Vec<Value> {
    let mut players: Vec<usize> = entries.iter().map(|e| e.players).collect();
    players.sort_unstable_by(|a, b| b.cmp(a));
    players.dedup();
    players
        .into_iter()
        .map(|n| {
            let of: Vec<&Entry> = entries.iter().copied().filter(|e| e.players == n).collect();
            let mut depths: Vec<f64> = of.iter().map(|e| e.depth).collect();
            depths.sort_by(|a, b| a.total_cmp(b));
            depths.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            let children: Vec<Value> = depths
                .into_iter()
                .map(|d| {
                    let count = of.iter().filter(|e| (e.depth - d).abs() < 0.01).count();
                    json!({"id": super::num_text(d), "label": format!("{}bb", super::num_text(d)), "depth": d, "count": count})
                })
                .collect();
            json!({"id": n.to_string(), "label": players_label(n), "players": n, "count": of.len(), "children": children})
        })
        .collect()
}

/// The same spot from the other sources: same format, players, depth, seats and decision.
pub fn same_spot<'a>(entries: &'a [Entry], e: &Entry) -> Vec<&'a Entry> {
    entries
        .iter()
        .filter(|o| {
            o.id != e.id
                && o.format == e.format
                && o.players == e.players
                && (o.depth - e.depth).abs() < 0.01
                && o.hero == e.hero
                && o.villain == e.villain
                && o.kind == e.kind
        })
        .collect()
}

/// Whether an entry is on disk with this state.
pub fn downloaded(e: &Entry) -> bool {
    matches!(e.state, State::Included | State::Downloaded | State::Local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_owners_example() {
        let (f, tokens) = parse_query("BTN vs BB 25bb ICM bubble");
        assert_eq!(f.positions, ["BTN", "BB"]);
        assert_eq!(f.depth, Some(25.0));
        assert_eq!(f.format, Some(Format::Icm));
        assert_eq!(f.stage, Some(Stage::Bubble));
        assert!(f.words.is_empty());
        assert_eq!(
            tokens.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["BTN", "BB", "25bb", "MTT ICM", "Bubble"]
        );
    }

    #[test]
    fn reads_phrases_players_and_kinds() {
        let (f, _) = parse_query("near bubble 6-max CO open 40");
        assert_eq!(
            (f.stage, f.players, f.kind, f.depth),
            (
                Some(Stage::NearBubble),
                Some(6),
                Some(Kind::Open),
                Some(40.0)
            )
        );
        let (f, _) = parse_query("BB vs BTN open");
        assert_eq!(
            f.kind,
            Some(Kind::VsOpen),
            "two seats and open: the decision against the open"
        );
        let (f, _) = parse_query("hu final table chip ev 3-bet");
        assert_eq!(
            (f.players, f.stage, f.format, f.kind),
            (
                Some(2),
                Some(Stage::FinalTable),
                Some(Format::ChipEv),
                Some(Kind::Vs3bet)
            )
        );
        let (f, _) = parse_query("range library squeeze");
        assert_eq!(f.sources, [Source::RangeLibrary]);
        assert_eq!(f.words, ["squeeze"]);
    }
}
