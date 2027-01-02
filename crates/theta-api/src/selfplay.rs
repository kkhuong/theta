//! The `hand_histories` operation: HRC's "Create hand histories". Hands
//! are played out from a solved Monte Carlo hand (an `.hrcz` file) and
//! written in PokerStars format, into a zip of text files as HRC does or
//! returned as text. `from` and `board` are the dialog's "Filter" and
//! "Board" (`SelfPlayExportSettings`).

use theta_hrc::HrcSave;
use crate::Output;
use theta_history::writer::{header_date, Format, InHundredths, PlayedHand, Writer};
use theta_preflop::mc::playout::SelfPlay;
use theta_preflop::mc::{Rng, Sampling};
use theta_preflop::nash::EquityModel;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Write as _;
use std::path::Path;
use theta_runtime::files::{self, Staged};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    path: String,
    #[serde(default = "default_hands")]
    hands: u64,
    #[serde(default = "default_batch")]
    batch_size: u64,
    #[serde(default)]
    format: Option<String>,
    #[serde(default = "default_prefix")]
    prefix: String,
    #[serde(default)]
    postfix: String,
    #[serde(default)]
    output: Option<String>,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    rng_state: Option<[u64; 4]>,
    #[serde(default)]
    first_hand: Option<i64>,
    #[serde(default)]
    tournament: Option<i64>,
    #[serde(default)]
    date: Option<String>,
    /// The decision the hands start from; the first one if empty.
    #[serde(default)]
    from: String,
    /// Board cards that every hand has.
    #[serde(default)]
    board: Option<String>,
    #[serde(default)]
    threads: usize,
}

fn default_hands() -> u64 {
    100
}
fn default_batch() -> u64 {
    5000
}
fn default_prefix() -> String {
    "HRC|".to_string()
}
fn default_seed() -> u64 {
    1
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "An .hrcz file: a hand solved with the Monte Carlo engine (nash with save, or HRC's own)."},
            "hands": {"type": "integer", "default": 100, "minimum": 1, "maximum": 100000000,
                      "description": "Number of hands to play (HRC's dialog starts at 100000)."},
            "batch_size": {"type": "integer", "default": 5000, "minimum": 1,
                           "description": "Hands per text file: 1.txt, 2.txt, .. (HRC allows 500 to 50000)."},
            "format": {"type": "string", "enum": ["tournament", "cash"],
                       "description": "Header and amounts of a tournament hand or of a cash game hand. \
                                       Default: cash for a raked chip-EV hand, else tournament, as in HRC."},
            "prefix": {"type": "string", "default": "HRC|", "description": "Put before every position name to make the player names."},
            "postfix": {"type": "string", "default": "", "description": "Put after every position name."},
            "output": {"type": "string", "description": "Write a zip archive of the text files here. Without it the text is returned."},
            "seed": {"type": "integer", "default": 1, "description": "Seed; every file has its own generator derived from it."},
            "threads": {"type": "integer", "default": 0, "minimum": 0,
                        "description": "Threads that play and write: each takes whole files, so what is written is the same for \
                                        every number of threads. 0 uses every core."},
            "rng_state": {"type": "array", "items": {"type": "integer"}, "minItems": 4, "maxItems": 4,
                          "description": "Exact xoshiro256** state for the first file, to reproduce a run of HRC's classes."},
            "first_hand": {"type": "integer", "description": "Number of the first hand. Default as in HRC: the time in seconds times 2^32."},
            "tournament": {"type": "integer", "description": "The tournament number is this plus the file's number. Default as in HRC: the time in milliseconds."},
            "date": {"type": "string", "description": "Time printed in every header, like \"2026/01/02 03:04:05 UTC\". Default: now."},
            "from": {"type": "string", "default": "",
                     "description": "HRC's \"Before / After Selected Sequence\": only hands that get to this decision, given by its \
                                     path (\"R250, C\") or its position among the decisions (\"3\"). Every hand starts with the actions \
                                     that lead there, the players holding the ranges with which they arrive. The decision must be on \
                                     the calculation's first street or follow a decision of that street. Empty: whole hands."},
            "board": {"type": "string",
                      "description": "Board cards every hand gets: a flop (\"As9c7h\"), or with turn, or with turn and river; the rest is \
                                      dealt. Hole cards are then drawn from the ranges that reach the starting decision on this board. \
                                      A postflop calculation always plays on its own board, which this may extend."}
        }
    })
}

pub fn run(a: Args) -> Result<Output, String> {
    if a.hands == 0 || a.hands > 100_000_000 {
        return Err("hands: between 1 and 100000000".into());
    }
    if a.batch_size == 0 {
        return Err("batch_size: at least 1".into());
    }
    if a.output.is_none() && a.hands > 100_000 {
        return Err("more than 100000 hands need an output file".into());
    }
    for (name, text) in [("prefix", &a.prefix), ("postfix", &a.postfix)] {
        // HRC's dialog refuses these characters.
        if text.contains(['\t', '\n', '\x0B', '\x0C', '\r']) {
            return Err(format!("{name}: no tabs or line breaks"));
        }
    }
    // "live:<id>": the hand of a live session, read where it is.
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    let solver = crate::live::Solved::of(live.as_ref(), || {
        let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
        save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))
    })?;
    let (rake, bounty) = match &solver.valuation.model {
        EquityModel::ChipEv { rake } => (*rake, None),
        EquityModel::Milestone { .. } | EquityModel::Continuation { .. } => (None, None),
        EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } => (None, bounty.clone()),
    };
    let format = match a.format.as_deref() {
        Some("tournament") => Format::Tournament,
        Some("cash") => Format::Cash,
        Some(other) => return Err(format!("format: \"{other}\" is neither \"tournament\" nor \"cash\"")),
        None if rake.is_some() => Format::Cash,
        None => Format::Tournament,
    };
    let start = crate::nash::decision_named(&*solver, &a.from)?;
    if let Some(parent) = solver.line_to(start).last().map(|&(parent, _)| parent) {
        // The dialog offers the two filters for an action of a decision on the first street.
        let first = solver.nodes[0].decision().map_or(0, |d| d.street);
        if solver.nodes[parent].decision().is_some_and(|d| d.street != first) {
            return Err("from: the decision must be on the calculation's first street or directly follow one that is, as in HRC".into());
        }
    }
    let board = match &a.board {
        Some(text) => {
            let board = theta_preflop::cards::Board::parse(text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?;
            Some(board.streets)
        }
        None => None,
    };
    // The buckets of every combo on the board, for the ranges that reach a decision after the flop.
    let given = board.clone().or_else(|| solver.subtree().map(|s| s.boards.clone())).unwrap_or_default();
    let mut source: Option<Option<theta_preflop::abstraction::AbstractionSet>> = None;
    let class = &theta_preflop::hands::combos().class;
    let mut buckets = |street: usize, player: usize| -> Result<Vec<i32>, String> {
        if source.is_none() {
            source = Some(crate::nash::bucket_source(&save.settings)?);
        }
        match source.as_ref().and_then(Option::as_ref) {
            None => Ok(class.iter().map(|&c| i32::from(c)).collect()),
            Some(set) => {
                let boards = given.get(..=street).ok_or_else(|| format!("the board has no cards for street {street}"))?;
                set.combo_buckets(street, boards, player)?.ok_or_else(|| format!("the abstraction has no buckets on street {street}"))
            }
        }
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let coarse = InHundredths::of(&solver.setup);
    let mut writer = Writer {
        format,
        next_hand: a.first_hand.unwrap_or((now / 1000) << 32),
        created: a.tournament.unwrap_or(now),
        prefix: Some(a.prefix),
        postfix: Some(a.postfix),
        date: a.date.unwrap_or_else(|| header_date(now)),
        bounty,
        rake: match &coarse {
            Some(c) => rake.map(|r| c.rake(r, solver.setup.grain)),
            None => rake,
        },
        grain: coarse.as_ref().map_or(solver.setup.grain, |c| c.setup().grain),
    };

    // As HRC: ceil(hands / batch) files, the last one with what is left.
    let files = a.hands.div_ceil(a.batch_size);
    // As HRC: no half-written archive is left behind; and one that was there stays until the new one is whole.
    let mut archive = match &a.output {
        Some(path) => {
            let failed = |e: std::io::Error| format!("{path}: {e}");
            files::check_writable(Path::new(path)).map_err(failed)?;
            let staged = Staged::new(Path::new(path), []).map_err(failed)?;
            let file = std::fs::File::create(staged.file()).map_err(failed)?;
            Some((zip::ZipWriter::new(std::io::BufWriter::new(file)), staged))
        }
        None => None,
    };
    let mut listing = Vec::new();
    let mut returned = String::new();
    // Every file has its own generator and its hand numbers follow from its position, so files
    // can be played and written on several threads; they go into the archive in their order.
    let threads = theta_study::linestats::thread_count(a.threads) as u64;
    let mut first = SelfPlay::from_node(&solver, Rng::new([1, 2, 3, 4]), start, board.as_deref(), &mut buckets)?;
    if let Some(control) = crate::control::current() {
        first.stop_when(control.stopped());
    }
    let first_hand = writer.next_hand;
    let hands_of = |file: u64| if file == files && a.hands % a.batch_size != 0 { a.hands % a.batch_size } else { a.batch_size };
    let text_of = |file: u64| -> Result<String, String> {
        let rng = match (file, a.rng_state) {
            (1, Some(state)) => Rng::new(state),
            _ => Rng::for_worker(a.seed, file),
        };
        let mut play = first.with_rng(rng);
        let mut writer = Writer { next_hand: first_hand.wrapping_add(((file - 1) * a.batch_size) as i64), ..writer.clone() };
        let mut text = String::new();
        for _ in 0..hands_of(file) {
            let hand = play.next_hand()?;
            let written = coarse.as_ref().map(|c| c.actions(&hand.actions)).transpose()?;
            let (setup, actions) = coarse.as_ref().map_or((&solver.setup, &hand.actions), |c| (c.setup(), written.as_ref().unwrap_or(&hand.actions)));
            let played = PlayedHand { setup, hands: &hand.hands, boards: &hand.boards, actions };
            writer.write_hand(&mut text, &played, file as i64)?;
        }
        Ok(text)
    };
    let failed = |e: &dyn std::fmt::Display| format!("Failed to write archive. {e}");
    // "Made by Unix" on every OS: the same bytes wherever written (theta-hrc's writer says why).
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).system(zip::System::Unix);
    // On several threads each also compresses its file, into an archive of its own in memory,
    // whose one entry then goes into the output as it is.
    let packed_of = |file: u64| -> Result<Vec<u8>, String> {
        let text = text_of(file)?;
        let mut one = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(text.len() / 4)));
        one.start_file(format!("{file}.txt"), options).map_err(|e| failed(&e))?;
        one.write_all(text.as_bytes()).map_err(|e| failed(&e))?;
        Ok(one.finish().map_err(|e| failed(&e))?.into_inner())
    };
    let pack = archive.is_some();
    let mut file = 1;
    while file <= files {
        let wave = threads.min(files - file + 1);
        if wave == 1 {
            let text = text_of(file)?;
            match &mut archive {
                Some((zip, _)) => {
                    zip.start_file(format!("{file}.txt"), options).map_err(|e| failed(&e))?;
                    zip.write_all(text.as_bytes()).map_err(|e| failed(&e))?;
                }
                None => returned.push_str(&text),
            }
            listing.push(json!({"name": format!("{file}.txt"), "hands": hands_of(file)}));
            file += 1;
            continue;
        }
        // Text or packed entry of every file of the wave, in the order of the files.
        let (text_of, packed_of) = (&text_of, &packed_of);
        let made: Vec<Result<(String, Vec<u8>), String>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (file..file + wave)
                .map(|f| scope.spawn(move || if pack { packed_of(f).map(|bytes| (String::new(), bytes)) } else { text_of(f).map(|text| (text, Vec::new())) }))
                .collect();
            handles.into_iter().map(|h| h.join().expect("a thread playing hands panicked")).collect()
        });
        for one in made {
            let (text, packed) = one?;
            match &mut archive {
                Some((zip, _)) => {
                    let mut source = zip::ZipArchive::new(std::io::Cursor::new(packed)).map_err(|e| failed(&e))?;
                    zip.raw_copy_file(source.by_index(0).map_err(|e| failed(&e))?).map_err(|e| failed(&e))?;
                }
                None => returned.push_str(&text),
            }
            listing.push(json!({"name": format!("{file}.txt"), "hands": hands_of(file)}));
            file += 1;
        }
    }
    writer.next_hand = first_hand.wrapping_add(a.hands as i64);
    let mut result = json!({"hands": a.hands, "files": listing});
    let text = match (archive, &a.output) {
        (Some((zip, staged)), Some(path)) => {
            let mut file = zip.finish().map_err(|e| failed(&e))?;
            file.flush().map_err(|e| failed(&e))?;
            drop(file);
            // (Copied, not renamed: the path is a person's choice and may be a link or a device.)
            files::copy_whole(staged.file(), Path::new(path)).map_err(|e| failed(&e))?;
            result["output"] = json!(path);
            format!("{} hands in {files} files written to {path}", a.hands)
        }
        _ => {
            result["text"] = json!(returned);
            returned
        }
    };
    let quality = match &live {
        Some(_) => crate::nash::quality::of_solver(&solver)?,
        None => crate::nash::quality::of_save(&save)?,
    };
    // (The text is hand histories other programs read.)
    result["quality"] = json!(quality);
    Ok(Output { json: result, text })
}
