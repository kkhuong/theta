//! Tournament mode of Play vs theta: a heads-up freezeout. Both players start with the same
//! stack; blinds and antes rise by level (by wall-clock minutes or by hands); the match ends when
//! one player has no chips. Chip EV (two players: ICM is linear in chips).

use theta_runtime::error::Error;
use theta_runtime::err;
use crate::rules::AnteType;
use serde::{Deserialize, Serialize};
use theta_runtime::fault::said;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub sb: i64,
    pub bb: i64,
    /// 0: none.
    pub ante: i64,
    /// "none", "regular" (each player), "bb" (the big blind posts it, after the blind; also
    /// "bb_blind_first") or "bb_ante_first" (the big blind posts it before the blind).
    #[serde(default)]
    pub ante_type: AnteType,
}

/// Tournament settings as given (`play_new`'s `tournament`): a preset fills what is left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Tournament {
    /// "turbo", "hyper" or "live"; or leave out and give levels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Starting stack of each player, chips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_stack: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<Level>,
    /// The levels as CSV text: `sb,bb,ante,ante_type` per line (a header line is skipped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csv: Option<String>,
    /// Level length in minutes of wall-clock time ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_minutes: Option<f64>,
    /// ... or in hands (this wins when both are given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_hands: Option<u32>,
    /// Whether theta's thinking time counts toward the level clock (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count_thinking: Option<bool>,
}

/// A structure ready to play.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Structure {
    pub name: String,
    pub starting_stack: i64,
    pub levels: Vec<Level>,
    pub level_minutes: Option<f64>,
    pub level_hands: Option<u32>,
    pub count_thinking: bool,
}

fn lv(sb: i64, bb: i64, ante: i64, ante_type: AnteType) -> Level {
    Level {
        sb,
        bb,
        ante,
        ante_type,
    }
}

/// A heads-up sit and go's blinds (no antes).
fn sng_levels() -> Vec<Level> {
    [
        (10, 20),
        (15, 30),
        (20, 40),
        (30, 60),
        (40, 80),
        (50, 100),
        (60, 120),
        (80, 160),
        (100, 200),
        (120, 240),
        (150, 300),
        (200, 400),
        (250, 500),
        (300, 600),
        (400, 800),
        (500, 1000),
        (600, 1200),
        (800, 1600),
        (1000, 2000),
    ]
    .iter()
    .map(|&(s, b)| lv(s, b, 0, AnteType::None))
    .collect()
}

/// The presets: turbo (1,500 chips, 5-minute levels), hyper (500 chips, 3-minute levels), live
/// (20,000 chips, 20-minute levels, a big-blind ante from level 1).
pub fn preset(name: &str) -> Option<Structure> {
    Some(match name {
        "turbo" => Structure {
            name: "HU SNG turbo".into(),
            starting_stack: 1500,
            levels: sng_levels(),
            level_minutes: Some(5.0),
            level_hands: None,
            count_thinking: true,
        },
        "hyper" => Structure {
            name: "HU SNG hyper".into(),
            starting_stack: 500,
            levels: sng_levels(),
            level_minutes: Some(3.0),
            level_hands: None,
            count_thinking: true,
        },
        "live" => Structure {
            name: "Live HU (BB ante)".into(),
            starting_stack: 20000,
            levels: [
                (100, 200),
                (100, 300),
                (200, 400),
                (300, 600),
                (400, 800),
                (500, 1000),
                (600, 1200),
                (800, 1600),
                (1000, 2000),
                (1500, 3000),
                (2000, 4000),
                (3000, 6000),
                (4000, 8000),
                (5000, 10000),
            ]
            .iter()
            .map(|&(s, b)| lv(s, b, b, AnteType::Bb))
            .collect(),
            level_minutes: Some(20.0),
            level_hands: None,
            count_thinking: true,
        },
        _ => return None,
    })
}

/// The columns of a level: `sb,bb,ante,ante_type`.
const LEVEL_COLUMNS: usize = 4;

/// Levels from CSV: `sb,bb,ante[,ante_type]` per line in whole chips, the type with every ante above 0; blank lines and a header (a first line
/// with no number in any column) are skipped.
pub fn parse_csv(text: &str) -> Result<Vec<Level>, Error> {
    let mut out = vec![];
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split([',', ';', '\t']).map(str::trim).collect();
        if f.len() > LEVEL_COLUMNS {
            return Err(err!("line {}: more than sb,bb,ante,ante_type in {line:?}: a comma stands between the columns", i + 1));
        }
        let num = |k: usize| -> Option<i64> {
            f.get(k)
                .filter(|s| !s.is_empty())
                .map(|s| s.parse::<f64>().ok().filter(|x| x.fract() == 0.0).map(|x| x as i64))
                .unwrap_or(Some(0))
        };
        let (Some(sb), Some(bb)) = (num(0), num(1)) else {
            let is_number = |column: &&str| column.trim_start_matches(['-', '−', '$', '€', '£', '.']).starts_with(|c: char| c.is_ascii_digit());
            if out.is_empty() && !f.iter().any(is_number) {
                continue; // a header
            }
            return Err(err!("line {}: blinds are whole numbers of chips, not {line:?}", i + 1));
        };
        if f.get(2).is_none_or(|s| s.is_empty()) {
            return Err(err!("line {}: the ante is not given: sb,bb,ante,ante_type (an ante of 0 for none)", i + 1));
        }
        let ante = num(2).ok_or_else(|| err!("line {}: the ante is a whole number of chips, not {line:?}", i + 1))?;
        let ante_type = match f.get(3).map(|s| s.to_ascii_lowercase()).as_deref() {
            None | Some("" | "none") => AnteType::None,
            Some("regular" | "each" | "all") => AnteType::Regular,
            Some("bb" | "bb_ante" | "bb-ante" | "bba" | "bb_blind_first" | "bb-blind-first") => {
                AnteType::Bb
            }
            Some("bb_ante_first" | "bb-ante-first") => AnteType::BbAnteFirst,
            Some(x) => {
                return Err(err!(
                    "line {}: ante type \"{x}\" (none, regular, bb, bb_ante_first)",
                    i + 1
                ))
            }
        };
        out.push(Level {
            sb,
            bb,
            ante,
            ante_type,
        });
    }
    Ok(out)
}

impl Tournament {
    /// The structure to play: the preset (if any) with every given field over it.
    pub fn resolve(&self) -> Result<Structure, Error> {
        let mut s = match &self.preset {
            Some(p) => preset(p).ok_or_else(|| err!(
                "unknown tournament preset \"{p}\" (turbo, hyper, live)"
            ))?,
            None => Structure {
                name: "Custom".into(),
                starting_stack: 0,
                levels: vec![],
                level_minutes: None,
                level_hands: None,
                count_thinking: true,
            },
        };
        if let Some(x) = self.starting_stack {
            s.starting_stack = x;
        }
        if !self.levels.is_empty() {
            s.levels = self.levels.clone();
            if self.preset.is_some() {
                s.name.push_str(" (custom levels)");
            }
        }
        if let Some(csv) = &self.csv {
            s.levels = parse_csv(csv)?;
        }
        if self.level_minutes.is_some() || self.level_hands.is_some() {
            s.level_minutes = self.level_minutes;
            s.level_hands = self.level_hands;
        }
        if let Some(c) = self.count_thinking {
            s.count_thinking = c;
        }
        s.check()?;
        Ok(s)
    }
}

impl Structure {
    pub fn check(&self) -> Result<(), Error> {
        if self.levels.is_empty() {
            return Err("a tournament needs levels (or a preset: turbo, hyper, live)".into());
        }
        if self.starting_stack <= 0 {
            return Err("starting_stack is required (chips)".into());
        }
        // theta-postflop names tree nodes by 16-bit chip counts.
        if self.starting_stack * 2 > 65_535 {
            return Err("starting_stack is at most 32767 chips".into());
        }
        for (i, l) in self.levels.iter().enumerate() {
            if l.sb > l.bb {
                return Err(said::small_over_big().error(format!("level {}: the small blind is larger than the big blind", i + 1)));
            }
            if l.sb <= 0 || l.ante < 0 {
                return Err(err!("level {}: the blinds have to be above 0 and the ante 0 or more", i + 1));
            }
            if l.ante > 0 && l.ante_type == AnteType::None {
                return Err(err!(
                    "level {}: an ante without ante_type: say who posts it: regular (both), bb or bb_ante_first",
                    i + 1
                ));
            }
        }
        match (self.level_hands, self.level_minutes) {
            (Some(0), _) => Err("level_hands must be at least 1".into()),
            (None, Some(m)) if m <= 0.0 => Err("level_minutes must be positive".into()),
            (None, None) => Err("give level_minutes or level_hands".into()),
            _ => Ok(()),
        }
    }

    pub fn level(&self, i: usize) -> &Level {
        &self.levels[i.min(self.levels.len() - 1)]
    }
}

/// Where a match stands.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchState {
    pub structure: Structure,
    /// Chips of each seat (human, theta) between hands.
    pub stacks: [i64; 2],
    pub level: usize,
    /// Hands dealt in the current level.
    pub level_hands_played: u32,
    /// Milliseconds of play in the current level (paused time and, if so set, theta's thinking
    /// left out).
    pub level_ms: u64,
    /// The clock reading at the last update (ms since the epoch).
    pub last_ms: u64,
    pub paused: bool,
    pub winner: Option<usize>,
}

impl MatchState {
    pub fn new(structure: Structure, now_ms: u64) -> MatchState {
        let s = structure.starting_stack;
        MatchState {
            structure,
            stacks: [s, s],
            level: 0,
            level_hands_played: 0,
            level_ms: 0,
            last_ms: now_ms,
            paused: false,
            winner: None,
        }
    }

    /// Count the time since the last update (not while paused).
    pub fn tick(&mut self, now_ms: u64) {
        if !self.paused && self.winner.is_none() {
            self.level_ms += now_ms.saturating_sub(self.last_ms);
        }
        self.last_ms = now_ms;
    }

    /// Before a hand: move to the next level when the current one is over (by hands or time).
    pub fn advance(&mut self) {
        let last = self.structure.levels.len() - 1;
        if let Some(n) = self.structure.level_hands {
            while self.level_hands_played >= n && self.level < last {
                self.level += 1;
                self.level_hands_played -= n;
            }
        } else if let Some(m) = self.structure.level_minutes {
            let len = (m * 60_000.0) as u64;
            while self.level_ms >= len && self.level < last {
                self.level += 1;
                self.level_ms -= len;
            }
        }
    }

    /// Until the next level: hands, or milliseconds of play.
    pub fn to_next(&self) -> (Option<u32>, Option<u64>) {
        if self.level + 1 >= self.structure.levels.len() {
            return (None, None);
        }
        match (self.structure.level_hands, self.structure.level_minutes) {
            (Some(n), _) => (Some(n.saturating_sub(self.level_hands_played)), None),
            (None, Some(m)) => (
                None,
                Some(((m * 60_000.0) as u64).saturating_sub(self.level_ms)),
            ),
            _ => (None, None),
        }
    }
}

/// The preflop blueprint's depth for an effective stack in big blinds: every big blind under
/// 25, every 5 to 60, every 10 to 200 (at least 1).
pub fn depth_bucket(eff_bb: f64) -> f64 {
    if eff_bb < 25.0 {
        eff_bb.round().max(1.0)
    } else if eff_bb < 60.0 {
        (eff_bb / 5.0).round() * 5.0
    } else {
        ((eff_bb / 10.0).round() * 10.0).min(200.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_csv_and_levels() {
        for p in ["turbo", "hyper", "live"] {
            preset(p).unwrap().check().unwrap();
        }
        let l = parse_csv("sb,bb,ante,type\n10,20,0\n15,30,5,bb\n20,40,5,regular\n").unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(
            l[1],
            Level {
                sb: 15,
                bb: 30,
                ante: 5,
                ante_type: AnteType::Bb
            }
        );
        assert_eq!(l[2].ante_type, AnteType::Regular);
        // (A comma for decimals shifts the columns, and a match has whole chips: refused, never read as other blinds.)
        for (wrong, why) in [("1,2,0,5", "ante type"), ("1,2,0,5,none", "more than"), ("1.5,3,3,bb", "whole"), ("10,20,0.5,bb", "whole"), ("10,20,0\nx,30,0", "whole"), ("x,200,0\n100,200,0", "whole"), ("x,€200,0\n100,200,0", "whole")] {
            assert!(parse_csv(wrong).unwrap_err().to_string().contains(why), "{wrong}");
        }
        let l = parse_csv("10,20,20,bb_ante_first\n10,20,20,bb-blind-first\n").unwrap();
        assert_eq!(
            (l[0].ante_type, l[1].ante_type),
            (AnteType::BbAnteFirst, AnteType::Bb)
        );
        let t = Tournament {
            preset: Some("turbo".into()),
            level_hands: Some(10),
            ..Default::default()
        };
        let s = t.resolve().unwrap();
        assert_eq!((s.starting_stack, s.level_hands), (1500, Some(10)));
        // Levels by hands.
        let mut m = MatchState::new(s, 0);
        m.level_hands_played = 10;
        m.advance();
        assert_eq!((m.level, m.level_hands_played), (1, 0));
        // By time, with a pause.
        let t = Tournament {
            preset: Some("hyper".into()),
            ..Default::default()
        };
        let mut m = MatchState::new(t.resolve().unwrap(), 1_000);
        m.tick(1_000 + 170_000);
        m.advance();
        assert_eq!(m.level, 0);
        m.paused = true;
        m.tick(1_000 + 900_000);
        m.paused = false;
        m.tick(1_000 + 900_000 + 20_000);
        m.advance();
        assert_eq!(m.level, 1, "190 s of play at 3-minute levels");
        assert_eq!(m.to_next(), (None, Some(170_000)));
        assert_eq!(depth_bucket(12.4), 12.0);
        assert_eq!(depth_bucket(37.0), 35.0);
        assert_eq!(depth_bucket(140.0), 140.0);
        assert_eq!(depth_bucket(0.3), 1.0);
    }
}
