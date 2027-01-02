//! One decision's numbers in a postflop file, for any number of players: what a record holds ([`Decision`]), its bytes ([`Decision::write`],
//! [`Decision::read`]), and how each of the two trees gives and takes them ([`Decision::of_two`] and [`Decision::into_two`], [`Decision::of_many`] and
//! [`Decision::into_many`]).
//!
//! A record, in 32-bit words: kind, player, actions, hands, flags, then by kind
//! * 1 ([`Numbers::F32`]): regrets and strategy sums, `actions x hands` floats each: exact, solvable further;
//! * 2 ([`Numbers::Sixteen`]): the two scales, then the 16-bit regrets and strategy sums two per word: exact for that storage. A value is
//!   `code x scale / 32767`, a sum's `code x scale / 65535`;
//! * 3 ([`Numbers::Strategy`]): the average strategy as 16-bit fractions of 65535, two per word: for viewing;
//!
//! then what its flags say, in the order of [`FLAGS`].
//!
//! Without the predictions a loaded solve went on as if its last iteration had predicted nothing.

use crate::arena::Row;
use crate::kernel::Remembered;
use crate::multiway::tree as many;
use crate::solver::{positive_shares, rnr::FreeRows};
use crate::tree as two;
use std::borrow::Cow;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::stored::numbers::{put, put_bits, put_f32s, put_u16s, Record};
use theta_runtime::stored::{FileError, Precision};

const KIND_F32: u32 = 1;
const KIND_SIXTEEN: u32 = 2;
const KIND_STRATEGY: u32 = 3;

const NODE_LOCKED: u32 = 1;
const LOCK: u32 = 2;
const PREDICTIONS: u32 = 4;
const STEPS: u32 = 8;
const FREE_PLAYER: u32 = 16;
const HELD_HANDS: u32 = 32;

/// A flag, what follows the numbers where it is set, and how many players can have it.
pub(crate) struct Flag {
    bit: u32,
    pub follows: &'static str,
    players: &'static str,
}

/// Every flag, in the order of what they add: a record's words in the file (`save::layout`) and the page of the format (a test) are made of this.
#[rustfmt::skip]
pub(crate) const FLAGS: [Flag; 6] = [
    Flag { bit: NODE_LOCKED, follows: "the whole node is locked (nothing follows)", players: "two" },
    Flag { bit: LOCK, follows: "a nodelock: its strategy (f32), a bit per hand", players: "any" },
    Flag { bit: PREDICTIONS, follows: "the predictive variants' predictions (f32)", players: "any" },
    Flag { bit: STEPS, follows: "the adaptive step's sums (f32, 2 x hands)", players: "any" },
    Flag { bit: FREE_PLAYER, follows: "the free player of a trusted read: his regrets and sums (f32; in kind 3 his strategy, u16)", players: "two" },
    Flag { bit: HELD_HANDS, follows: "hands that do not learn, a bit per hand", players: "two" },
];

impl Flag {
    pub(crate) fn in_words(&self) -> String {
        format!("{}: {} ({} players)", self.bit, self.follows, self.players)
    }
}

/// How far below 0 rounding can leave a sum, as a share of the decision's largest.
const ROUNDED: f32 = 1e-6;

/// What was learned at a decision, `actions x hands` of each, action by action.
#[derive(Debug, Clone, PartialEq)]
pub enum Numbers<'a> {
    F32 {
        regrets: Cow<'a, [f32]>,
        /// Of a last iterate, which has none: its regrets floored at 0, whose average strategy is its answer.
        sums: Cow<'a, [f32]>,
    },
    /// Each row with its largest value as the scale.
    Sixteen {
        regret_scale: f32,
        sum_scale: f32,
        regrets: Cow<'a, [i16]>,
        sums: Cow<'a, [u16]>,
    },
    /// The average strategy alone.
    Strategy(Cow<'a, [f32]>),
}

/// A nodelock: the hands of `mask` play `strategy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Locked<'a> {
    pub strategy: Cow<'a, [f32]>,
    pub mask: Cow<'a, [bool]>,
}

/// A decision's rows of the free player of a trusted read: regrets, sums.
pub(crate) type Free<T> = Option<(T, T)>;

/// One decision as a file has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision<'a> {
    pub player: usize,
    pub actions: usize,
    pub hands: usize,
    pub node_locked: bool,
    pub numbers: Numbers<'a>,
    pub lock: Option<Locked<'a>>,
    /// `actions x hands`; empty: none.
    pub predictions: Cow<'a, [f32]>,
    /// `2 x hands`; empty: none.
    pub steps: Cow<'a, [f32]>,
    /// With [`Numbers::Strategy`] his sums are his average strategy, and he has no regrets.
    pub free: Free<Cow<'a, [f32]>>,
    pub held_hands: Option<Cow<'a, [bool]>>,
}

// ---------------------------------------------------------------- strategies

/// A strategy as 16-bit fractions of 65535: a hand's add up to it.
pub(crate) fn quantize(strategy: &[f32], actions: usize, hands: usize) -> Vec<u16> {
    let mut fractions = vec![0u16; actions * hands];
    for hand in 0..hands {
        let mut left = 65535i64;
        for action in 0..actions {
            let fraction = if action + 1 == actions {
                left
            } else {
                ((strategy[action * hands + hand] as f64 * 65535.0).round() as i64).clamp(0, left)
            };
            left -= fraction;
            fractions[action * hands + hand] = fraction as u16;
        }
    }
    fractions
}

fn floored(regrets: &[f32]) -> Vec<f32> {
    regrets.iter().map(|x| x.max(0.0)).collect()
}

/// `sums`; of a last iterate, which has none, its regrets floored at 0, whose average strategy is its answer.
fn sums_or_answer<'a>(regrets: &[f32], sums: &'a [f32]) -> Cow<'a, [f32]> {
    if sums.is_empty() && !regrets.is_empty() {
        floored(regrets).into()
    } else {
        sums.into()
    }
}

fn decoded<T: Copy + Into<f32>>(codes: &[T], scale: f32, largest: f32) -> Vec<f32> {
    let step = scale / largest;
    codes.iter().map(|&x| x.into() * step).collect()
}

impl<'a> Numbers<'a> {
    fn of_rows(regrets: &'a [f32], sums: &'a [f32]) -> Numbers<'a> {
        Numbers::F32 {
            regrets: regrets.into(),
            sums: sums_or_answer(regrets, sums),
        }
    }
}

impl Numbers<'_> {
    /// The average strategy.
    pub fn strategy(&self, actions: usize, hands: usize) -> Cow<'_, [f32]> {
        match self {
            Numbers::F32 { sums, .. } => positive_shares(sums, actions, hands).into(),
            // (The codes: their scale is every action's.)
            Numbers::Sixteen { sums, .. } => {
                let codes: Vec<f32> = sums.iter().map(|&x| f32::from(x)).collect();
                positive_shares(&codes, actions, hands).into()
            }
            Numbers::Strategy(s) => s[..].into(),
        }
    }

    /// Regrets and sums as f32. Of strategies alone: no regrets, and the strategy as the sums.
    fn as_f32(&self) -> (Cow<'_, [f32]>, Cow<'_, [f32]>) {
        match self {
            Numbers::F32 { regrets, sums } => (regrets[..].into(), sums[..].into()),
            Numbers::Sixteen {
                regret_scale,
                sum_scale,
                regrets,
                sums,
            } => (
                decoded(regrets, *regret_scale, 32767.0).into(),
                decoded(sums, *sum_scale, 65535.0).into(),
            ),
            Numbers::Strategy(s) => (vec![0.0; s.len()].into(), s[..].into()),
        }
    }

    /// Of a file: numbers a solve can have.
    fn possible(&self) -> Result<(), Error> {
        let is_scale = |x: &f32| x.is_finite() && *x >= 0.0;
        // (Pio's algorithms keep the last action as 1 less the others: by rounding a little below 0.)
        let sums_of = |sums: &[f32]| {
            let lowest = -ROUNDED * sums.iter().copied().fold(0.0, f32::max);
            sums.iter().all(|x| x.is_finite() && *x >= lowest)
        };
        let good = match self {
            Numbers::F32 { regrets, sums } => regrets.iter().all(|x| x.is_finite()) && sums_of(sums),
            Numbers::Sixteen { regret_scale, sum_scale, .. } => is_scale(regret_scale) && is_scale(sum_scale),
            Numbers::Strategy(_) => true,
        };
        if good { Ok(()) } else { Err("a decision in the file has a regret that is no number, or a sum below 0".into()) }
    }

    /// Whether the sums are averages with the regrets they came from, which a last iterate's storage does not hold.
    pub(crate) fn averages(&self) -> bool {
        match self {
            Numbers::F32 { .. } => !self.last_iterate(),
            Numbers::Sixteen { .. } => true,
            Numbers::Strategy(_) => false,
        }
    }

    /// An f32 record of a last iterate (low memory, the compact storage).
    fn last_iterate(&self) -> bool {
        matches!(self, Numbers::F32 { regrets, sums } if regrets.iter().zip(sums.iter()).all(|(r, s)| r.max(0.0) == *s))
    }
}

// ---------------------------------------------------------------- the bytes

/// `actions` times `hands` of a record, which has two bytes for each at the least.
fn entries_of(record: &[u8], actions: usize, hands: usize) -> Result<usize, Error> {
    actions
        .checked_mul(hands)
        .filter(|n| actions > 0 && hands <= record.len() && *n <= record.len())
        .ok_or_else(|| Error::new("a decision record ends early"))
}

impl Decision<'_> {
    pub fn strategy(&self) -> Cow<'_, [f32]> {
        self.numbers.strategy(self.actions, self.hands)
    }

    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        let kind = match &self.numbers {
            Numbers::F32 { .. } => KIND_F32,
            Numbers::Sixteen { .. } => KIND_SIXTEEN,
            Numbers::Strategy(_) => KIND_STRATEGY,
        };
        let flags = [
            (NODE_LOCKED, self.node_locked),
            (LOCK, self.lock.is_some()),
            (PREDICTIONS, !self.predictions.is_empty()),
            (STEPS, !self.steps.is_empty()),
            (FREE_PLAYER, self.free.is_some()),
            (HELD_HANDS, self.held_hands.is_some()),
        ];
        let flags = flags.iter().filter(|(_, on)| *on).map(|(bit, _)| bit).sum();
        for word in [
            kind,
            self.player as u32,
            self.actions as u32,
            self.hands as u32,
            flags,
        ] {
            put(out, word);
        }
        let quantized = |s: &[f32]| quantize(s, self.actions, self.hands);
        match &self.numbers {
            Numbers::F32 { regrets, sums } => {
                put_f32s(out, regrets);
                put_f32s(out, sums);
            }
            Numbers::Sixteen {
                regret_scale,
                sum_scale,
                regrets,
                sums,
            } => {
                put_f32s(out, &[*regret_scale, *sum_scale]);
                put_u16s(out, regrets.iter().map(|&r| r as u16));
                put_u16s(out, sums.iter().copied());
            }
            Numbers::Strategy(s) => put_u16s(out, quantized(s)),
        }
        if let Some(lock) = &self.lock {
            put_f32s(out, &lock.strategy);
            put_bits(out, &lock.mask);
        }
        put_f32s(out, &self.predictions);
        put_f32s(out, &self.steps);
        match &self.free {
            // (The accuracy of a trusted read is measured against his average.)
            Some((_, sums)) if kind == KIND_STRATEGY => put_u16s(out, quantized(sums)),
            Some((regrets, sums)) => {
                put_f32s(out, regrets);
                put_f32s(out, sums);
            }
            None => {}
        }
        if let Some(mask) = &self.held_hands {
            put_bits(out, mask);
        }
    }

    pub(crate) fn read(record: &[u8]) -> Result<Decision<'static>, Error> {
        let mut words = Record(record);
        let (kind, player) = (words.u32()?, words.u32()? as usize);
        let (actions, hands, flags) = (words.u32()? as usize, words.u32()? as usize, words.u32()?);
        // A part this program does not know is a newer one's, and is not left out without a word.
        let known = FLAGS.iter().fold(0, |known, flag| known | flag.bit);
        if flags & !known != 0 {
            return Err(FileError::UnknownNumbers.into());
        }
        let has = |bit: u32| flags & bit != 0;
        let entries = entries_of(record, actions, hands)?;
        let numbers = match kind {
            KIND_F32 => Numbers::F32 {
                regrets: words.f32s(entries)?.into(),
                sums: words.f32s(entries)?.into(),
            },
            KIND_SIXTEEN => {
                let scales = words.f32s(2)?;
                let regrets: Vec<i16> =
                    words.u16s(entries)?.into_iter().map(|x| x as i16).collect();
                Numbers::Sixteen {
                    regret_scale: scales[0],
                    sum_scale: scales[1],
                    regrets: regrets.into(),
                    sums: words.u16s(entries)?.into(),
                }
            }
            KIND_STRATEGY => Numbers::Strategy(words.frequencies(entries)?.into()),
            kind => return Err(err!("a decision record of unknown kind {kind}")),
        };
        numbers.possible()?;
        let lock = if has(LOCK) {
            let (strategy, mask) = (words.f32s(entries)?, words.bits(hands)?);
            if strategy.iter().any(|x| !x.is_finite() || *x < 0.0) {
                return Err(
                    "a nodelock in the file has a frequency that is negative or not a number"
                        .into(),
                );
            }
            Some(Locked {
                strategy: strategy.into(),
                mask: mask.into(),
            })
        } else {
            None
        };
        let mut floats = |bit: u32, entries: usize| {
            if has(bit) {
                words.f32s(entries)
            } else {
                Ok(vec![])
            }
        };
        let (predictions, steps) = (floats(PREDICTIONS, entries)?, floats(STEPS, 2 * hands)?);
        let free = match kind {
            _ if !has(FREE_PLAYER) => None,
            KIND_STRATEGY => Some((Cow::default(), words.frequencies(entries)?.into())),
            _ => Some((words.f32s(entries)?.into(), words.f32s(entries)?.into())),
        };
        let held_hands = if has(HELD_HANDS) {
            Some(words.bits(hands)?.into())
        } else {
            None
        };
        words.end()?;
        Ok(Decision {
            player,
            actions,
            hands,
            node_locked: has(NODE_LOCKED),
            numbers,
            lock,
            predictions: predictions.into(),
            steps: steps.into(),
            free,
            held_hands,
        })
    }
}

impl<'a> Decision<'a> {
    /// With a nodelock (its strategy and the hands it holds), and nothing else beside the numbers.
    fn of(
        player: usize,
        [actions, hands]: [usize; 2],
        numbers: Numbers<'a>,
        lock: Option<(&'a [f32], &'a [bool])>,
    ) -> Decision<'a> {
        let lock = lock.map(|(strategy, mask)| Locked {
            strategy: strategy.into(),
            mask: mask.into(),
        });
        Decision {
            player,
            actions,
            hands,
            node_locked: false,
            numbers,
            lock,
            predictions: Cow::default(),
            steps: Cow::default(),
            free: None,
            held_hands: None,
        }
    }

    /// With what a rule that predicts remembers; not beside strategies alone, which nobody solves on.
    fn with(self, remembered: Option<&'a Remembered>) -> Decision<'a> {
        let alone = matches!(self.numbers, Numbers::Strategy(_));
        match remembered.filter(|kept| !alone && !kept.prediction.is_empty()) {
            Some(kept) => Decision {
                predictions: kept.prediction[..].into(),
                steps: kept.misses_and_moves[..].into(),
                ..self
            },
            None => self,
        }
    }

    /// What a rule that predicts remembers of it, taken out.
    pub(crate) fn take_remembered(&mut self) -> Option<Remembered> {
        let (prediction, steps) = (std::mem::take(&mut self.predictions), std::mem::take(&mut self.steps));
        (!prediction.is_empty()).then(|| Remembered {
            prediction: prediction.into_owned(),
            misses_and_moves: steps.into_owned(),
        })
    }

    /// The rows of the free player, taken out. (Of his average alone: no regrets to go on from.)
    pub(crate) fn take_free(&mut self) -> Option<FreeRows> {
        self.free.take().map(|(regrets, sums)| FreeRows {
            regrets: if regrets.is_empty() { vec![0.0; sums.len()] } else { regrets.into_owned() },
            sums: sums.into_owned(),
        })
    }
}

// ---------------------------------------------------------------- the tree of two players

/// The hands of who acts at `a`.
pub(crate) fn hands_of_two(node: &two::ActionNode) -> usize {
    let entries = match &node.packed {
        Some(rows) => rows.entries(),
        // Low-memory mode, parked (`Game::park_last_iterate`): the regrets are in `strat_sum`.
        None => node.regrets.len().max(node.strat_sum.len()),
    };
    entries / node.actions.len().max(1)
}

impl<'a> Decision<'a> {
    /// With what is kept of it beside the tree: what a rule that predicts remembers, and the rows of the free player of a trusted read.
    pub(crate) fn of_two(
        node: &'a two::ActionNode,
        remembered: Option<&'a Remembered>,
        free: Option<&'a FreeRows>,
        precision: Precision,
    ) -> Decision<'a> {
        let (actions, hands) = (node.actions.len(), hands_of_two(node));
        let small = precision == Precision::Strategy16;
        let numbers = match node.packed.as_deref() {
            _ if small => {
                let sums = match node.packed.as_deref() {
                    Some(rows) if !rows.is_fp8() && !rows.strat.is_empty() => {
                        rows.strat.iter().map(|&s| f32::from(s)).collect()
                    }
                    // (Without sums, of a last iterate: its regrets floored at 0.)
                    _ => node.sums(),
                };
                Numbers::Strategy(positive_shares(&sums, actions, hands).into())
            }
            // 8-bit rows as f32, which every code is; installed into such a game they encode back to the same codes. And 16-bit ones
            // without sums.
            Some(rows) if rows.is_fp8() || rows.strat.is_empty() => {
                let mut regrets = vec![0f32; rows.entries()];
                rows.load_regrets(&mut regrets);
                let sums = if rows.has_sums8() {
                    let mut sums = vec![0f32; rows.entries()];
                    rows.load_strat(&mut sums);
                    sums
                } else if rows.is_fp8() {
                    regrets.clone()
                } else {
                    floored(&regrets)
                };
                Numbers::F32 {
                    regrets: regrets.into(),
                    sums: sums.into(),
                }
            }
            Some(rows) => Numbers::Sixteen {
                regret_scale: rows.regret_scale,
                sum_scale: rows.strat_scale,
                regrets: rows.regrets[..].into(),
                sums: rows.strat[..].into(),
            },
            None => {
                // Low memory holds one array (the regrets, or parked in `strat_sum`).
                let regrets = if node.regrets.is_empty() {
                    &node.strat_sum
                } else {
                    &node.regrets
                };
                Numbers::of_rows(regrets, &node.strat_sum)
            }
        };
        let lock = node
            .strategy_lock()
            .map(|lock| (&lock.strategy[..], &lock.mask[..]));
        Decision {
            node_locked: node.locked,
            free: free.map(|rows| match small {
                true => (Cow::default(), positive_shares(&rows.sums, actions, hands).into()),
                false => (rows.regrets[..].into(), rows.sums[..].into()),
            }),
            held_hands: node.frozen().map(|mask| mask[..].into()),
            ..Decision::of(node.player, [actions, hands], numbers, lock)
        }
        .with(remembered)
    }

    /// Into a node's own rows (its arenas), so a loaded game keeps the built layout. What is kept beside the tree the caller takes out first
    /// (`take_remembered`, `take_free`).
    pub(crate) fn into_two(
        self,
        node: &mut two::ActionNode,
        twins: Option<&crate::twins::TwinTable>,
    ) {
        node.locked = self.node_locked;
        node.set_strategy_lock(self.lock.as_ref().map(|lock| two::NodeLock {
            strategy: lock.strategy.to_vec(),
            mask: lock.mask.to_vec(),
        }));
        node.set_frozen(self.held_hands.as_ref().map(|mask| mask.to_vec()));
        // A decision without sums (low memory, the compact storage's rows; unparked by `install`) answers with the regret
        // match of its regrets: they get the file's answer, the regrets of a last-iterate file or else the file's average strategy, whose
        // regret match is itself (8-bit rows: to their 4 significant bits; of the other files they take only last-iterate ones, `install`
        // refuses the others).
        let no_sums = match node.packed.as_deref() {
            Some(rows) => rows.strat.is_empty(),
            None => node.strat_sum.is_empty() && !node.regrets.is_empty(),
        };
        if no_sums {
            let answer = match &self.numbers {
                Numbers::F32 { regrets, .. } if self.numbers.last_iterate() => regrets[..].into(),
                _ => self.strategy(),
            };
            let (player, board) = (node.player, node.board);
            match node.packed.as_deref_mut() {
                // `store`: a compact save's decoded codes come back as the same codes.
                Some(rows) if rows.is_fp8() => rows.store(&answer, &answer),
                // 16-bit rows held without sums (`store` would give them some, which nothing then updates).
                Some(rows) => {
                    rows.store_regrets(&answer, 0);
                    if let Some(twins) = twins {
                        twins.round_alike(player, &board, rows, &answer, &answer);
                    }
                }
                None => node.regrets.assign(&answer),
            }
            return;
        }
        let sixteen = node.packed.as_ref().is_some_and(|rows| !rows.is_fp8());
        match &self.numbers {
            // 16-bit rows of a 16-bit record: its codes as they are.
            Numbers::Sixteen {
                regret_scale,
                sum_scale,
                regrets,
                sums,
            } if sixteen => {
                let rows = node.packed.as_deref_mut().expect("checked");
                rows.regrets.assign(regrets);
                rows.strat.assign(sums);
                (rows.regret_scale, rows.strat_scale) = (*regret_scale, *sum_scale);
            }
            // An f32 record into 16-bit rows: as the sums the average strategy (each hand's row sums to 1), since 16 bits of the row's
            // largest raw sum lose the hands of small reach.
            Numbers::F32 { regrets, .. } if sixteen => {
                store_in_two(node, regrets, &self.strategy(), twins)
            }
            other => {
                let (regrets, sums) = other.as_f32();
                store_in_two(node, &regrets, &sums, twins);
            }
        }
    }
}

/// Regrets and sums into a decision with sums, in its storage.
fn store_in_two(
    node: &mut two::ActionNode,
    regrets: &[f32],
    sums: &[f32],
    twins: Option<&crate::twins::TwinTable>,
) {
    let (player, board) = (node.player, node.board);
    match node.packed.as_deref_mut() {
        None => {
            node.regrets.assign(regrets);
            node.strat_sum.assign(sums);
        }
        Some(rows) => {
            rows.store(regrets, sums);
            if let Some(twins) = twins.filter(|_| !rows.is_fp8()) {
                twins.round_alike(player, &board, rows, regrets, sums);
            }
        }
    }
}

// ---------------------------------------------------------------- the tree of any number of players

/// The hands of who acts at `a`.
pub(crate) fn hands_of_many(node: &many::ActionNode) -> usize {
    let entries = node
        .packed
        .as_ref()
        .map_or(node.regrets.len(), |rows| rows.regrets.len());
    entries / node.actions.len().max(1)
}

impl<'a> Decision<'a> {
    /// With what a rule that predicts remembers of it.
    pub(crate) fn of_many(
        node: &'a many::ActionNode,
        remembered: Option<&'a Remembered>,
        precision: Precision,
    ) -> Decision<'a> {
        let (actions, hands) = (node.actions.len(), hands_of_many(node));
        let small = precision == Precision::Strategy16;
        // (Low-memory mode, `Game::set_last_iterate`, keeps no strategy sums.)
        let numbers = if small {
            let (regrets, sums) = node.state();
            Numbers::Strategy(
                positive_shares(&sums_or_answer(&regrets, &sums), actions, hands).into(),
            )
        } else if let Some(rows) = &node.packed {
            let (sum_scale, sums) = if rows.strat.is_empty() && !rows.regrets.is_empty() {
                let answer = positive_shares(&floored(&rows.regrets()), actions, hands);
                let codes: Vec<u16> = answer
                    .iter()
                    .map(|&x| (x * 65535.0).round() as u16)
                    .collect();
                (1.0, codes.into())
            } else {
                (rows.sscale, rows.strat[..].into())
            };
            Numbers::Sixteen {
                regret_scale: rows.rscale,
                sum_scale,
                regrets: rows.regrets[..].into(),
                sums,
            }
        } else {
            Numbers::of_rows(&node.regrets, &node.strat_sum)
        };
        let lock = node
            .lock
            .as_ref()
            .map(|lock| (&lock.strategy[..], &lock.mask[..]));
        Decision::of(node.player, [actions, hands], numbers, lock).with(remembered)
    }

    /// Into a node of the tree, `line` its line (without what is remembered, `take_remembered`). `hands`: of who acts there. `last_iterate`: the game keeps no strategy sums, and takes none.
    pub(crate) fn into_many(
        self,
        node: &mut many::ActionNode,
        line: &str,
        hands: &[u16],
        last_iterate: bool,
    ) -> Result<(), Error> {
        if self.node_locked || self.free.is_some() || self.held_hands.is_some() {
            return Err(err!(
                "decision '{line}': it has parts that only a spot of two players has"
            ));
        }
        // 16-bit strategies only (for viewing): they are the answer, kept as the sums the viewer reads.
        let viewing = matches!(self.numbers, Numbers::Strategy(_));
        if let (true, Some(rows)) = (viewing, node.packed.as_mut()) {
            let entries = self.actions * self.hands;
            if rows.strat.len() != entries {
                rows.strat = Row::from(&vec![0u16; entries][..]);
            }
        }
        match (&mut node.packed, &self.numbers) {
            // Same storage: bit for bit.
            (
                Some(rows),
                Numbers::Sixteen {
                    regret_scale,
                    sum_scale,
                    regrets,
                    sums,
                },
            ) => {
                rows.regrets.assign(regrets);
                rows.strat.assign(sums);
                (rows.rscale, rows.sscale) = (*regret_scale, *sum_scale);
            }
            // Other storage: through f32.
            (packed, numbers) => {
                let (regrets, sums) = numbers.as_f32();
                match packed {
                    Some(rows) => rows.store(&regrets, &sums),
                    None => {
                        node.regrets.assign(&regrets);
                        node.strat_sum.assign(&sums);
                    }
                }
            }
        }
        if last_iterate && !viewing {
            node.strat_sum = Row::new();
            if let Some(rows) = node.packed.as_mut() {
                rows.strat = Row::new();
            }
        }
        node.lock = None;
        if let Some(lock) = self.lock {
            let lock = many::Lock {
                mask: lock.mask.into_owned(),
                strategy: lock.strategy.into_owned(),
            };
            node.set_lock(lock, line, hands)?;
        }
        // Rows re-encoded in 16 bits are dithered hand by hand.
        node.tie();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page of the format has every flag, in the words of [`FLAGS`], and no other.
    #[test]
    fn the_page_of_the_format_has_the_flags() {
        let page = include_str!("../../../docs/reference/theta-format.md");
        let table = page.split("| Flag | What | Players |").nth(1).unwrap();
        let rows: Vec<&str> = table.lines().skip(2).take_while(|line| line.starts_with('|')).collect();
        assert_eq!(rows, FLAGS.map(|flag| format!("| {} | {} | {} |", flag.bit, flag.follows, flag.players)));
    }

    #[test]
    fn numbers_no_solve_has_are_refused() {
        let record = |regrets: &[f32], sums: &[f32]| {
            let mut bytes = vec![];
            let numbers = Numbers::F32 { regrets: regrets.into(), sums: sums.into() };
            Decision::of(0, [2, 1], numbers, None).write(&mut bytes);
            Decision::read(&bytes).map(drop)
        };
        record(&[-3.0, 1.0], &[0.0, 2.0]).unwrap();
        for (regrets, sums) in [([f32::NAN, 1.0], [0.0, 2.0]), ([1.0, 1.0], [-5.0, 2.0]), ([1.0, 1.0], [0.0, f32::INFINITY])] {
            assert!(record(&regrets, &sums).unwrap_err().to_string().contains("a regret that is no number, or a sum below 0"));
        }
        // (As Pio's algorithms keep the last action: 1 less the others.)
        record(&[0.0; 2], &[1.0, -f32::EPSILON]).unwrap();
    }
}
