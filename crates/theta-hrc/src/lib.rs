//! HRC compatibility (layer 2, docs/ARCHITECTURE.md): HRC's files and what only exists to read
//! and write them or to compare with HRC (refactor phase 3).
//!
//! HRC's `.hrcz` files ("complete save"): a hand solved with the Monte Carlo engine — its settings,
//! its tree and everything every node has learned — so that it can be looked at again or solved
//! further. The save model is theta-save's [`Save`], and so is theta's own format for it (`.theta`,
//! [`theta_save::native`]); this crate adds HRC's side:
//!
//! - [`format`](mod@format): the `.hrcz` / `.hrcv` container;
//! - [`files`]: save files of either format (read, write by extension, [`files::convert`], a file's
//!   settings without its nodes);
//! - [`settings`]: the hand inside a save as HRC's `settings.json` describes it;
//! - [`viewer`]: viewer saves and reading a save one node at a time;
//! - [`edit`]: HRC's commands that change a saved hand;
//! - [`data`]: HRC's small data files (`structures.json`, `htmlexport.template`);
//! - [`fgsdepth`]: the depth rules of HRC's "Future Game Sim." preferences ("Auto Depth");
//! - [`HrcSave`]: all of that as methods of a [`Save`], and a solver that continues a saved hand.
//!
//! HRC-exact behaviour inside the engines (`THETA_COMPAT=hrc`) is not here: the engines read the
//! mode through `theta_runtime::compat`, since they may not depend on this crate. The examples are
//! the port's side of the comparisons with HRC (`re/harness`), the tests replay HRC's recorded answers.

mod compare;
pub mod data;
pub mod edit;
pub mod fgsdepth;
pub mod files;
pub mod format;
pub mod settings;
pub mod viewer;

use edit::PostflopData;
use std::io::{Read, Seek, Write};
use theta_preflop::betting::HandSetup;
use theta_preflop::fgs::known::{differences, worked_out_from, Known};
use theta_preflop::mc::{buckets_of, Buckets, McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_save::{Body, Save};

/// HRC's side of a [`Save`]: its files, its viewer saves, its edits and a solver from a saved hand.
/// `use theta_hrc::HrcSave` and call them on a `Save` (`Save::read_file(path)`, `save.solver(..)`).
pub trait HrcSave: Sized {
    /// Reads a `.hrcz` (or `.hrcv`) file, or theta's `.theta`, told apart by their first bytes.
    fn read<R: Read + Seek>(reader: R) -> Result<Save, String>;
    fn read_file(path: impl AsRef<std::path::Path>) -> Result<Save, String>;
    /// Writes HRC's `.hrcz`: uncompressed, with 64-bit sizes.
    fn write<W: Write + Seek>(&self, writer: W) -> Result<(), String>;
    /// Writes through a temporary file next to `path`: `.theta` for a path ending in `.theta` or
    /// without an extension ([`theta_save::native::wants_theta`]), `.hrcz` otherwise.
    fn write_file(&self, path: impl AsRef<std::path::Path>) -> Result<(), String>;
    /// What HRC writes as a viewer save of this hand ([`viewer`]).
    fn viewer(&self) -> Save;
    /// A solver that continues where the file left off: the hand and equity model from the settings, the
    /// tree and the numbers from the file; `abstraction` must be the one the hand was solved with.
    fn solver(
        &self,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<McSolver, String>;
    /// [`HrcSave::solver`], and what this Theta values otherwise than the file says: the starting values and the values of the hand's ends, with both numbers.
    /// The file's are kept. Nothing is said of an `.hrcz`: HRC computes some of them otherwise.
    fn solver_told(
        &self,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<(McSolver, Vec<String>), String>;
    /// Counts for [`HrcSave::add_postflop_data`], without changing anything.
    fn postflop_data(&self) -> PostflopData;
    /// HRC's "Add Postflop Strategy Data" ([`edit`]); the number of nodes converted.
    fn add_postflop_data(&mut self) -> Result<usize, String>;
    /// The abstraction entries of the settings for flop, turn and river: `(buckets, id)`.
    fn abstractions(&self) -> Option<Vec<(i64, Option<String>)>>;
    /// HRC's "Change Postflop Abstraction" ([`edit`]); the decisions reset per street.
    fn change_abstraction(&mut self, new: &[(usize, String); 3]) -> Result<[usize; 4], String>;
}

impl HrcSave for Save {
    fn read<R: Read + Seek>(reader: R) -> Result<Save, String> {
        files::read(reader)
    }
    fn read_file(path: impl AsRef<std::path::Path>) -> Result<Save, String> {
        files::read_file(path)
    }
    fn write<W: Write + Seek>(&self, writer: W) -> Result<(), String> {
        format::write(self, writer)
    }
    fn write_file(&self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        files::write_file(self, path)
    }
    fn viewer(&self) -> Save {
        viewer::viewer(self)
    }
    fn solver(
        &self,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<McSolver, String> {
        solver(self, abstraction, sampling, rng).map(|(s, _)| s)
    }
    fn solver_told(
        &self,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<(McSolver, Vec<String>), String> {
        solver(self, abstraction, sampling, rng)
    }
    fn postflop_data(&self) -> PostflopData {
        edit::postflop_data(self)
    }
    fn add_postflop_data(&mut self) -> Result<usize, String> {
        edit::add_postflop_data(self)
    }
    fn abstractions(&self) -> Option<Vec<(i64, Option<String>)>> {
        edit::abstractions(self)
    }
    fn change_abstraction(&mut self, new: &[(usize, String); 3]) -> Result<[usize; 4], String> {
        edit::change_abstraction(self, new)
    }
}

/// A solver that continues where the file left off. The hand and the
/// equity model come from the settings and the tree from the file, and
/// so do the board and ranges of a postflop calculation; `abstraction`
/// must be the one the hand was solved with
/// ([`settings::abstraction_config`] describes it).
///
/// As in HRC, the result is close to the saved solver but not the same:
/// the file has single-precision numbers, for the equities at the end
/// of the hand too.
fn solver(
    save: &Save,
    abstraction: Box<dyn Buckets>,
    sampling: Sampling,
    rng: Rng,
) -> Result<(McSolver, Vec<String>), String> {
    let (setup, model) = settings::hand_of(&save.settings)?;
    save.check_rows(setup.players())?;
    let subtree = settings::subtree_of(&save.settings, setup.players())?;
    let (known, mut told) = next_hands(save, &setup, &model);
    let from_the_file = known.is_some();
    let tree = save.tree()?;
    let (mut solver, map) =
        theta_preflop::fgs::known::with_known(known, || McSolver::from_tree(setup, model, &tree, abstraction, sampling, rng)).map_err(|e| match save.settings.get(theta_save::inputs::KEY) {
            Some(_) => format!("the file's tree cannot be played with the stacks, blinds and ante it names: {e}"),
            None => e,
        })?;
    let mut ends = compare::Ends::default();
    for (id, saved) in save.nodes.iter().enumerate() {
        if id % 1024 == 0 {
            theta_preflop::interrupt::check()?;
        }
        let Some(index) = map[id] else {
            return Err(format!("node {id} of the file is not part of its tree"));
        };
        let node = &mut solver.nodes[index];
        let path = node.path_string();
        match (&mut node.kind, &saved.body) {
            (
                NodeKind::Decision(d),
                Body::Decision {
                    street,
                    player,
                    data,
                    ..
                },
            ) => {
                if (d.street, d.actor) != (usize::from(*street), usize::from(*player)) {
                    return Err(format!(
                        "after [{path}] the file has player {player} on street {street} to act"
                    ));
                }
                let Some(data) = data else { continue };
                let actions = d.children.len();
                match buckets_of(data.kind, actions, data.values.len()) {
                    Some(buckets) if buckets == d.buckets() => {}
                    Some(buckets) => {
                        return Err(format!(
                            "the node after [{path}] was solved with {buckets} buckets, the abstraction given has {}",
                            d.buckets()
                        ))
                    }
                    None => return Err(format!("the node after [{path}] has data of the unsupported type {}", data.kind)),
                }
                let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                d.restore(data.kind, &values)
                    .map_err(|e| format!("after [{path}]: {e}"))?;
                for (action, frequencies) in &data.locked {
                    let frequencies: Vec<f64> = frequencies.iter().map(|&f| f64::from(f)).collect();
                    d.lock(*action, &frequencies)
                        .map_err(|e| format!("after [{path}]: {e}"))?;
                }
            }
            (NodeKind::End(end), Body::End { data }) => {
                let Some(data) = data else { continue };
                let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                ends.see(&path, end, &values);
                end.restore(&values)
                    .map_err(|e| format!("after [{path}]: {e}"))?;
            }
            _ => {
                return Err(format!(
                    "the node after [{path}] is not what the file says it is"
                ))
            }
        }
    }
    // A postflop calculation goes on dealing from its ranges around its board.
    if let Some(subtree) = subtree {
        solver.set_subtree(subtree)?;
    }
    if let Some(built) = save.settings.get(theta_save::inputs::FINGERPRINT).and_then(|f| f.as_str()) {
        let here = theta_save::fingerprint(&solver, &save.settings[theta_save::inputs::KEY]);
        if here != built {
            return Err(theta_runtime::answers::another("hand", &here, &built.into()));
        }
    }
    solver.notes = save.notes.clone();
    if save.settings.get(theta_save::inputs::KEY).is_some() {
        told.extend(compare::starts(&solver, &save.equities("eqpre"))?);
        told.extend(ends.told(&solver));
    }
    if from_the_file && solver.valuation.simulated() > 0 {
        told.push("The file does not have all of its values of the next hands (FGS): the missing ones were worked out again.".into());
    }
    Ok((solver, told))
}

/// FGS's values of the next hands the file holds, where they are this hand's; else what is said of them, and they are worked out again.
fn next_hands(save: &Save, setup: &HandSetup, model: &EquityModel) -> (Option<std::sync::Arc<Known>>, Vec<String>) {
    let why = match &save.next_hands {
        None => return (None, Vec::new()),
        Some(Ok(known)) => match worked_out_from(setup, model) {
            Some(here) if here == known.from => return (Some(known.clone()), Vec::new()),
            Some(here) => format!("belong to another setup or way of working them out (another {})", differences(&here, &known.from).join(", ")),
            None => "belong to another hand: this one is not valued by FGS".into(),
        },
        Some(Err(why)) => format!("cannot be read ({why})"),
    };
    (None, vec![format!("The values of the next hands (FGS) in the file {why}. They were not used, but worked out again.")])
}
