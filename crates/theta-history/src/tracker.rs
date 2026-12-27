//! Import from the databases of poker trackers: Hold'em Manager 2
//! (`C_pQ_`) and PokerTracker 4 (`C_pR_`), both over `C_pS_`, with the
//! filter of HRC's import dialog (`HandQueryFilter`).
//!
//! Both trackers keep the original hand histories in PostgreSQL. HRC
//! selects them with one query, parses each with the parsers that fit the
//! tracker's site number, and attaches a tournament record. This module
//! has the two halves that need no database: the query text
//! ([`hem2_query`], [`pt4_query`]) and the conversion of the rows that
//! come back ([`convert_hem2`], [`convert_pt4`]). Running the query is
//! left to the caller; `crates/theta-tracker` does it with an optional
//! PostgreSQL client.
//!
//! Checked against HRC's classes driven with a stand-in JDBC connection
//! (`re/harness/run_tracker.sh`): the same query text for the same filter
//! and the same hands for the same rows. Never run against a real tracker
//! database, so whether the queries fit today's HEM2 and PT4 schemas, and
//! what PostgreSQL returns for them, is not verified.

use super::sites::State;
use super::{parser, Hand, Import, Site, Tournament};
use theta_preflop::hands::class_name;
use theta_preflop::range::Range;
use theta_runtime::compat;

/// The filter of HRC's tracker import (`HandQueryFilter`). `None` means
/// "not used". Hold'em Manager 2 only honours `since`, `until`,
/// `time_offset` and `limit`.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// Earliest day, as milliseconds since 1970.
    pub since: Option<i64>,
    /// Latest day; the query never goes beyond tomorrow.
    pub until: Option<i64>,
    /// Hours added to the tracker's times.
    pub time_offset: Option<i32>,
    /// Newest hands first, at most this many.
    pub limit: Option<i32>,
    /// Only hands in which the hero held one of these classes (those above 0.01).
    pub range: Option<Range>,
    pub min_bb: Option<f64>,
    pub max_bb: Option<f64>,
    /// Buy-in including fee.
    pub min_buyin: Option<f64>,
    pub max_buyin: Option<f64>,
    /// Player id of the hero in the tracker; without it (or negative) the tracker's own hero flag.
    pub hero: Option<i32>,
    /// Hero's effective stack below this many big blinds.
    pub effective_bb: Option<i32>,
    pub players_min: Option<i32>,
    pub players_max: Option<i32>,
    /// Only hands with a note or a tag.
    pub marked_only: bool,
}

impl Filter {
    /// What HRC's dialog starts with: hands since today, at most 5000, buy-in from 0 to 100.
    pub fn hrc_default(now: i64) -> Filter {
        Filter {
            since: Some(now),
            until: None,
            time_offset: None,
            limit: Some(5000),
            range: None,
            min_bb: None,
            max_bb: None,
            min_buyin: Some(0.0),
            max_buyin: Some(100.0),
            hero: None,
            effective_bb: None,
            players_min: None,
            players_max: None,
            marked_only: false,
        }
    }

    /// No restriction at all.
    pub fn none() -> Filter {
        Filter {
            since: None,
            limit: None,
            min_buyin: None,
            max_buyin: None,
            ..Filter::hrc_default(0)
        }
    }
}

/// `java.sql.Date.toString()` for a JVM running in UTC: `yyyy-mm-dd`.
/// HRC uses the zone of the machine, so near midnight its day can differ.
fn sql_date(millis: i64) -> String {
    let z = millis.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `Double.toString`: plain digits from 0.001 up to ten million, else `1.2345E7`.
pub fn java_double(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let magnitude = x.abs();
    if magnitude == 0.0 || (1e-3..1e7).contains(&magnitude) {
        return format!("{x:?}");
    }
    let text = format!("{x:e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mantissa = if mantissa.contains('.') {
        mantissa.to_string()
    } else {
        format!("{mantissa}.0")
    };
    format!("{mantissa}E{exponent}")
}

/// The last day of a query: tomorrow, or `until` if that is earlier.
fn last_day(filter: &Filter, now: i64) -> String {
    let tomorrow = now + 86_400_000;
    sql_date(filter.until.map_or(tomorrow, |until| tomorrow.min(until)))
}

/// The query HRC sends to a Hold'em Manager 2 database (`C_pQ_.m2182_a`).
/// `now` is the current time in milliseconds. Columns used from the
/// result: `handhistory` and `pokersite_id` ([`Hem2Row`]).
pub fn hem2_query(filter: &Filter, now: i64) -> String {
    let offset = filter.time_offset.unwrap_or(0);
    let since = filter.since.map_or_else(String::new, |s| {
        format!(
            "date(handtimestamp + interval ' {offset} hours')>='{}' and ",
            sql_date(s)
        )
    });
    format!(
        "select gamenumber, handtimestamp + interval ' {offset} hours' as handtimestamp, tourneynumber, handhistory, \
         pokersite_id from handhistories where pokersite_id in (0,1,2,4,9,12,17,19,20,22,24) and tourneynumber != '' and \
         {since}date(handtimestamp)<='{}' order by handtimestamp desc {}",
        last_day(filter, now),
        filter.limit.map_or_else(String::new, |n| format!("limit {n}")),
    )
}

/// The hand classes of a range as an SQL list (`C_pS_.m2185_a`).
fn class_list(range: &Range) -> String {
    let mut out = String::from("(");
    for (class, &weight) in range.iter().enumerate() {
        if weight > 0.01 {
            out.push_str(&format!("'{}', ", class_name(class)));
        }
    }
    out.push_str("'-')");
    out
}

/// The query HRC sends to a PokerTracker 4 database (`C_pR_.m2182_a`).
/// Columns used from the result: see [`Pt4Row`].
pub fn pt4_query(filter: &Filter, now: i64) -> String {
    let offset = filter.time_offset.unwrap_or(0);
    let mut q = format!(
        "select history, ths.id_site, seat, ts.id_tourney, tourney_no, date_start + interval ' {offset} hours' as date_start, \
         date_end + interval ' {offset} hours' as date_end, amt_buyin, amt_fee, ts.cnt_players as tourneysize, \
         ths.id_hand as id_hand, hand_no, amt_before, amt_p_effective_stack, amt_bb, amt_sb, amt_ante, \
         ths.date_played + interval ' {offset} hours' as date_played, hole_cards, position, action, ths.cnt_players, \
         (upper(enum_face_allin)='P' or upper(enum_allin)='P') as flag_allin from tourney_hand_summary ths, \
         tourney_blinds tb, lookup_actions la, tourney_summary ts, tourney_hand_histories hhs, \
         tourney_hand_player_statistics thps left outer join lookup_hole_cards hc on thps.id_holecard=hc.id_holecard \
         and hc.id_gametype=1 where "
    );
    if let Some(range) = &filter.range {
        q.push_str(&format!("hole_cards in {} and ", class_list(range)));
    }
    q.push_str(&format!(
        "hhs.id_hand=ths.id_hand and ths.id_hand=thps.id_hand and la.id_action=thps.id_action_p and \
         ths.id_tourney=ts.id_tourney and ths.id_blinds=tb.id_blinds and \
         date(ths.date_played + interval ' {offset} hours')<='{}' and ",
        last_day(filter, now)
    ));
    if let Some(x) = filter.min_bb {
        q.push_str(&format!("amt_bb>={} and ", java_double(x)));
    }
    if let Some(x) = filter.max_bb {
        q.push_str(&format!("amt_bb<={} and ", java_double(x)));
    }
    if let Some(x) = filter.min_buyin {
        q.push_str(&format!(
            "(ts.amt_buyin+ts.amt_fee)>={} and ",
            java_double(x)
        ));
    }
    if let Some(x) = filter.max_buyin {
        q.push_str(&format!(
            "(ts.amt_buyin+ts.amt_fee)<={} and ",
            java_double(x)
        ));
    }
    match filter.hero {
        Some(id) if id >= 0 => q.push_str(&format!("thps.id_player={id} and ")),
        _ => q.push_str("flg_hero and "),
    }
    if let Some(n) = filter.effective_bb {
        q.push_str(&format!("amt_p_effective_stack/amt_bb<{n} and "));
    }
    if let Some(s) = filter.since {
        q.push_str(&format!("date(ths.date_played)>='{}' and ", sql_date(s)));
    }
    if let Some(n) = filter.players_min {
        q.push_str(&format!("ths.cnt_players>='{n}' and "));
    }
    if let Some(n) = filter.players_max {
        q.push_str(&format!("ths.cnt_players<='{n}' and "));
    }
    if filter.marked_only {
        q.push_str("(ths.flg_note or ths.flg_tag) and ");
    }
    q.push_str("ths.id_gametype=1 order by ths.date_played desc ");
    if let Some(n) = filter.limit {
        q.push_str(&format!("limit {n}"));
    }
    q
}

/// HRC's test that a database is Hold'em Manager 2's (`C_pQ_.m2179_a`); a failure means it is not.
pub const HEM2_PROBE: &str = "select * from hand_markings limit 1";
/// The same for PokerTracker 4 (`C_pR_.m2183_a`).
pub const PT4_PROBE: &str =
    "Select amt_before, position from tourney_hand_player_statistics limit 1";
/// PokerTracker 4: players whose name starts with a text (`C_pR_.m2181_a`). Parameters: the
/// number of characters to compare (the length of the text, or 100 for the whole name) and
/// the text in lower case. Columns: `id_player`, `id_site`, `player_name`.
pub const PT4_PLAYER_SEARCH: &str =
    "Select id_player, id_site, player_name from player where lower(substring(player_name from 1 for ?)) = ?";
/// PokerTracker 4: the sites (`C_pR_.m2178_a`).
pub const PT4_SITES: &str = "Select id_site, site_name, site_abbrev from lookup_sites";

/// PokerTracker 4: one player (`C_pR_.m2180_a`).
pub fn pt4_player_query(id: i32) -> String {
    format!("Select id_player, id_site, player_name from player where id_player = {id}")
}

/// The parsers HRC tries for a Hold'em Manager 2 `pokersite_id` (`C_pV_.m2194_b`).
pub fn hem2_sites(pokersite_id: i32) -> &'static [Site] {
    match pokersite_id {
        0 => &[Site::PartyPokerTourney, Site::PartyPoker],
        1 => &[Site::PokerStars, Site::FullTilt],
        2 => &[Site::PokerStars],
        4 => &[Site::IPokerXml],
        9 => &[Site::Ongame],
        12 => &[Site::Pacific],
        17 => &[Site::Cake],
        19 => &[Site::Merge],
        20 => &[Site::Pkr],
        22 => &[Site::Winamax],
        24 => &[Site::Winning, Site::WinningNetwork, Site::WinningLegacy],
        _ => &[],
    }
}

/// The parsers HRC tries for a PokerTracker 4 `id_site` (`C_pV_.m2189_a`).
pub fn pt4_sites(id_site: i32) -> &'static [Site] {
    match id_site {
        100 | 4700 | 6700 => hem2_sites(2),
        200 => hem2_sites(0),
        300 => hem2_sites(1),
        400 => hem2_sites(4),
        600 => hem2_sites(9),
        900 => hem2_sites(12),
        1200 => hem2_sites(17),
        1300 => &[Site::Bovada],
        2000 => hem2_sites(20),
        2100 => hem2_sites(19),
        2200 => hem2_sites(22),
        2400 => hem2_sites(24),
        3200 => &[Site::GgPoker],
        _ => &[],
    }
}

/// One row of [`hem2_query`].
#[derive(Debug, Clone, PartialEq)]
pub struct Hem2Row {
    pub handhistory: String,
    pub pokersite_id: i32,
}

/// One row of [`pt4_query`], with the dates in milliseconds since 1970.
#[derive(Debug, Clone, PartialEq)]
pub struct Pt4Row {
    pub history: String,
    pub id_site: i32,
    pub id_tourney: i32,
    pub tourney_no: Option<String>,
    pub date_start: i64,
    pub date_end: i64,
    pub amt_buyin: f64,
    pub amt_fee: f64,
    pub tourneysize: i32,
}

/// The hands of a query result, and HRC's log of what it could not read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Converted {
    pub hands: Vec<Hand>,
    pub log: String,
}

const HOUR_MS: i64 = 3_600_000;

/// Hold'em Manager 2 rows to hands (the loop of `C_pQ_.m2182_a`). Every
/// parser of the row's site is tried; in HRC mode ([`theta_runtime::compat`]) each
/// one that fails is logged with the hand's text, also when a later one
/// reads it; fixed, a hand is logged once, when no parser reads it. With a time offset the dates of the hand and of its
/// tournament are shifted. Hands of one tournament (same number) share one
/// record spanning all of them, as after a file import.
///
/// In HRC mode, `Err` where HRC's import dies: a hand without a date (with
/// a time offset) or without a tournament. Otherwise such a hand is
/// imported with the date or tournament left empty, as a file import does.
pub fn convert_hem2(rows: &[Hem2Row], time_offset: i32) -> Result<Converted, String> {
    let shift = HOUR_MS * i64::from(time_offset);
    let mut state = State::default();
    let mut out = Import::default();
    let mut log = String::new();
    for row in rows {
        let mut found = None;
        for &site in hem2_sites(row.pokersite_id) {
            match crate::antes::settled(parser(site).parse(&row.handhistory, &mut state)) {
                Ok(hand) => {
                    found = Some(hand);
                    break;
                }
                Err(_) if compat::hrc() => {
                    log.push_str("Failed to parse hand:\n");
                    log.push_str(java_trim(&row.handhistory));
                    log.push_str("\n\n");
                }
                Err(_) => {}
            }
        }
        if found.is_none() && !compat::hrc() {
            log.push_str("Failed to parse hand:\n");
            log.push_str(java_trim(&row.handhistory));
            log.push_str("\n\n");
        }
        let Some(mut hand) = found else { continue };
        if time_offset != 0 {
            hand.date = match hand.date {
                Some(date) => Some(date + shift),
                None if compat::hrc() => {
                    return Err("a hand without a date (HRC's import fails here)".into())
                }
                None => None,
            };
            if let Some(t) = &mut hand.tournament {
                t.first_hand = t.first_hand.map(|d| d + shift);
                t.last_hand = t.last_hand.map(|d| d + shift);
            }
        }
        match &hand.tournament {
            Some(t) if t.first_hand.is_some() && t.last_hand.is_some() => {}
            _ if !compat::hrc() => {}
            _ => {
                return Err(
                    "a hand without a tournament or tournament dates (HRC's import fails here)"
                        .into(),
                )
            }
        }
        out.hands.push(hand);
    }
    out.merge_tournaments();
    Ok(Converted {
        hands: out.hands,
        log,
    })
}

/// PokerTracker 4 rows to hands (the loop of `C_pR_.m2182_a`). The first
/// parser of the row's site that reads the text wins, failures are silent,
/// and a row no parser reads is logged with its site number. The
/// tournament comes from the row, not from the hand's text, one record per
/// `id_tourney` (that of its first row).
///
/// The query already adds the time offset to the tournament's dates and
/// HRC adds it once more; so does HRC mode. Fixed, the tournament's dates
/// are taken as the query gives them (the hand's own date, read from its
/// text, is shifted once in both modes). A hand without a date is an `Err`
/// in HRC mode, where HRC's import dies; otherwise its date stays empty.
pub fn convert_pt4(rows: &[Pt4Row], time_offset: i32) -> Result<Converted, String> {
    let shift = HOUR_MS * i64::from(time_offset);
    let tournament_shift = if compat::hrc() { shift } else { 0 };
    let mut state = State::default();
    let mut hands = Vec::new();
    let mut log = String::new();
    let mut tournaments: Vec<(i32, Tournament)> = Vec::new();
    for row in rows {
        let found = pt4_sites(row.id_site)
            .iter()
            .find_map(|&site| crate::antes::settled(parser(site).parse(&row.history, &mut state)).ok());
        let Some(mut hand) = found else {
            log.push_str(&format!(
                "Failed to parse hand (PT4 site id: {}):\n",
                row.id_site
            ));
            log.push_str(java_trim(&row.history));
            log.push_str("\n\n");
            continue;
        };
        hand.date = match hand.date {
            Some(date) => Some(date + shift),
            None if compat::hrc() => {
                return Err("a hand without a date (HRC's import fails here)".into())
            }
            None => None,
        };
        if !tournaments.iter().any(|(id, _)| *id == row.id_tourney) {
            tournaments.push((
                row.id_tourney,
                Tournament {
                    id: row.tourney_no.clone(),
                    first_hand: Some(row.date_start + tournament_shift),
                    last_hand: Some(row.date_end + tournament_shift),
                    buy_in: row.amt_buyin,
                    fee: row.amt_fee,
                    entrants: row.tourneysize,
                },
            ));
        }
        hand.tournament = tournaments
            .iter()
            .find(|(id, _)| *id == row.id_tourney)
            .map(|(_, t)| t.clone());
        hands.push(hand);
    }
    Ok(Converted { hands, log })
}

/// `String.trim()`: characters up to U+0020 are cut from both ends.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_as_java_prints_them() {
        assert_eq!(java_double(100.0), "100.0");
        assert_eq!(java_double(0.25), "0.25");
        assert_eq!(java_double(12345678.5), "1.23456785E7");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(0.0001), "1.0E-4");
        assert_eq!(java_double(0.0), "0.0");
    }

    #[test]
    fn queries() {
        let now = 1_795_132_800_000; // 2026-11-20
        assert_eq!(
            hem2_query(&Filter::hrc_default(now), now),
            "select gamenumber, handtimestamp + interval ' 0 hours' as handtimestamp, tourneynumber, handhistory, \
             pokersite_id from handhistories where pokersite_id in (0,1,2,4,9,12,17,19,20,22,24) and tourneynumber != '' \
             and date(handtimestamp + interval ' 0 hours')>='2026-11-20' and date(handtimestamp)<='2026-11-21' \
             order by handtimestamp desc limit 5000"
        );
        let q = pt4_query(&Filter::hrc_default(now), now);
        assert!(q.ends_with(
            "date(ths.date_played + interval ' 0 hours')<='2026-11-21' and (ts.amt_buyin+ts.amt_fee)>=0.0 and \
             (ts.amt_buyin+ts.amt_fee)<=100.0 and flg_hero and date(ths.date_played)>='2026-11-20' and \
             ths.id_gametype=1 order by ths.date_played desc limit 5000"
        ));
    }

    #[test]
    fn site_numbers() {
        assert_eq!(hem2_sites(1), [Site::PokerStars, Site::FullTilt]);
        assert_eq!(pt4_sites(100), [Site::PokerStars]);
        assert_eq!(pt4_sites(300), [Site::PokerStars, Site::FullTilt]);
        assert!(pt4_sites(5).is_empty());
    }
}
