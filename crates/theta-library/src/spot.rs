//! The file of HRC's "Pio export" (`PioexportHandler`, `PioExportJob`): the
//! text for a spot computed by `theta_preflop::spot`.
//!
//! The file is one JSON object, pretty-printed by Gson: format name and
//! version, the pot, the two players (name of the seat, stacks, range per
//! hand class) and the utilities (final stacks `s` and their values `u`).
//! Chips are written in chips, not hundredths.

use theta_preflop::betting::HandSetup;
use theta_preflop::hands::class_name;
use theta_preflop::spot::Spot;
use theta_runtime::err;
use theta_runtime::error::Error;

use crate::jfmt::Gson;
use theta_preflop::positions::hrc_names;

/// The text HRC writes to the export file, for a spot of `setup`'s hand; `chip_ev`: the hand is valued in chips.
pub fn to_json(spot: &Spot, setup: &HandSetup, chip_ev: bool) -> Result<String, Error> {
    let names = hrc_names(setup.players(), setup.skip_sb).ok_or_else(|| err!("HRC has no seat names for this number of players"))?;
    let chips = |x: i64| Gson::Double(setup.grain.chips(x));
    // Under chip EV the values are chips too.
    let value = |x: f64| Gson::Double(if chip_ev { setup.grain.value(x) } else { x });
    let pair = |a: Gson, b: Gson| Gson::Arr(vec![a, b]);
    let seats = spot
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let range = p
                .range
                .iter()
                .enumerate()
                .map(|(class, &x)| (class_name(class), Gson::Double(x)))
                .collect();
            Gson::Obj(vec![
                ("index".into(), Gson::Int(i as i64)),
                ("name".into(), Gson::Str(names[p.seat].to_string())),
                ("startingStack".into(), chips(p.starting_stack)),
                ("remainingStack".into(), chips(p.remaining_stack)),
                ("range".into(), Gson::Obj(range)),
            ])
        })
        .collect();
    let utilities = spot
        .utilities
        .iter()
        .map(|u| {
            Gson::Obj(vec![
                ("s".into(), pair(chips(u.stacks[0]), chips(u.stacks[1]))),
                ("u".into(), pair(value(u.equity[0]), value(u.equity[1]))),
            ])
        })
        .collect();
    let document = Gson::Obj(vec![
        ("formatType".into(), Gson::Str("HRC Spot Export".into())),
        ("formatVersion".into(), Gson::Str("0.9.0".into())),
        ("pot".into(), chips(spot.pot)),
        ("players".into(), Gson::Arr(seats)),
        ("utilities".into(), Gson::Arr(utilities)),
    ]);
    Ok(document.pretty())
}
