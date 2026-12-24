//! Date parsing as HRC's parsers do it, because a hand whose date does not
//! parse is rejected, and what parses is decided by two Java classes with
//! very different manners:
//!
//! - `SimpleDateFormat` (most sites) is lenient: "2021/13/45 25:61:61" is a
//!   date, trailing text is ignored, `hh` turns 12 into 0;
//! - `DateTimeFormatter` (PokerStars, GGPoker, PartyPoker tourney format) is
//!   strict: fixed widths, valid ranges, the whole text, the right weekday.
//!
//! Dates are milliseconds since 1970-01-01 as `java.util.Date.getTime()`
//! gives them when HRC's JVM runs in UTC: a time without a zone is taken as
//! it is written. HRC itself uses the computer's zone.
//!
//! A time zone name (Ongame's format) is read as `SimpleDateFormat` reads
//! it: against the JDK's table of long names and abbreviations, and with the
//! offset the zone had at that date ([`super::zones`] holds the JDK's zone
//! histories, 1900 to 2100; see `offsets_by_wall` for the years after).
//!
//! Not reproduced: non-ASCII digits and exponents ("1E3") are not numbers
//! here.

use super::zones::{DTF_ZONES, SDF_OFFSETS, SDF_RULES, SDF_ZONES, UTC_ROW};

const DAY_MS: i64 = 86_400_000;
/// 1582-10-15, the first Gregorian day of `GregorianCalendar`, in days since 1970-01-01.
const CUTOVER_DAY: i64 = -141_427;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1..=12, any day).
fn gregorian_day(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + (day - 1)
}

/// The same in the Julian calendar.
fn julian_day(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5;
    365 * y + y.div_euclid(4) + doy - 719_470 + (day - 1)
}

/// Calendar fields as parsed; `GregorianCalendar` in lenient mode accepts any values.
#[derive(Debug, Clone, Copy, Default)]
struct Fields {
    year: i64,
    /// 0 = January.
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    /// Offset from UTC in milliseconds, when the text gave one in numbers.
    offset: i64,
    /// The zone a name in the text stands for.
    zone: Option<NamedZone>,
}

/// A zone matched by name: the calendar then works in that zone
/// (`SimpleDateFormat.subParseZoneString`).
#[derive(Debug, Clone, Copy)]
struct NamedZone {
    /// Index in [`SDF_RULES`].
    rules: usize,
    /// The zone's present raw offset in milliseconds.
    raw: i64,
    /// The daylight saving the name fixes (0 for a standard name, the
    /// zone's saving for a daylight name); `None` where Java lets the
    /// calendar decide: the zone uses one name for both, or its daylight
    /// name no longer comes with a saving.
    saving: Option<i64>,
}

/// One change of a zone's offsets: the instant in seconds since 1970, and from then on the
/// total offset and the daylight saving in it, in seconds.
type Change = (i64, i32, i32);

/// The JDK's tables begin in 1900 (`ZoneInfoFile.UTC1900`), in seconds since 1970.
const HISTORY_START: i64 = -2_208_988_800;

/// The histories of [`SDF_RULES`], read once.
fn histories() -> &'static [Vec<Change>] {
    static TABLE: std::sync::OnceLock<Vec<Vec<Change>>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| SDF_RULES.iter().map(|text| decode_history(text)).collect())
}

/// Reads a history of [`SDF_RULES`] (written by `re/harness/gen_zones.py`). The text is made of
/// base-64 digits (`A-Za-z0-9+/`, six bits each):
///
/// - one digit: how many pairs of offsets the zone has had, then two digits (high, low) for
///   each: its index in [`SDF_OFFSETS`];
/// - then its changes, oldest first. A digit below 32 is one change: bits 0-3 the pair in force
///   from then on, bit 4 the unit of the time that follows (0 hours, 1 seconds), which is the
///   time since the change before (since 1900 for the first) in digits of five bits, lowest
///   first, bit 5 set on all but the last. A digit from 32 on stands for `digit - 31` changes
///   that each come a year after the change before last, with its offsets: digits follow that
///   hold three of them each, two bits for the distance (364, 365, 366 or 371 days).
fn decode_history(text: &str) -> Vec<Change> {
    const YEARS: [i64; 4] = [364, 365, 366, 371];
    let digits: Vec<i64> = text
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' => i64::from(b - b'A'),
            b'a'..=b'z' => i64::from(b - b'a') + 26,
            b'0'..=b'9' => i64::from(b - b'0') + 52,
            b'+' => 62,
            _ => 63,
        })
        .collect();
    let pairs: Vec<(i32, i32)> = (0..digits[0] as usize)
        .map(|i| SDF_OFFSETS[(digits[1 + 2 * i] << 6 | digits[2 + 2 * i]) as usize])
        .collect();
    let mut at = 1 + 2 * pairs.len();
    let mut out: Vec<Change> = Vec::new();
    while at < digits.len() {
        let digit = digits[at];
        at += 1;
        if digit >= 32 {
            for k in 0..(digit - 31) as usize {
                let (before, offset, saving) = out[out.len() - 2];
                let years = digits[at + k / 3] >> (2 * (k % 3)) & 3;
                out.push((before + YEARS[years as usize] * 86_400, offset, saving));
            }
            at += (digit as usize - 31).div_ceil(3);
            continue;
        }
        let (mut delta, mut shift) = (0i64, 0);
        loop {
            let d = digits[at];
            at += 1;
            delta |= (d & 31) << shift;
            shift += 5;
            if d < 32 {
                break;
            }
        }
        let unit = if digit & 16 == 0 { 3600 } else { 1 };
        let (offset, saving) = pairs[(digit & 15) as usize];
        out.push((
            out.last().map_or(HISTORY_START, |c| c.0) + delta * unit,
            offset,
            saving,
        ));
    }
    out
}

/// `ZoneInfo.getOffsetsByWall`: the zone's raw offset and daylight saving in
/// milliseconds at a local time (milliseconds since 1970 read as if UTC).
///
/// After the table (2100) the JDK asks the zone's last rule, a `SimpleTimeZone`, where it has
/// one, and that rule is not ported: it cannot change a date. It gives the zone's present raw
/// offset, which is also that of the table's last change, and a daylight saving that nothing
/// reads, because every zone with a last rule has a daylight name of its own and a saving, so
/// that the name parsed fixes the saving (`NamedZone::saving`). `re/harness/gen_zones.py`
/// checks both when it writes the tables.
fn offsets_by_wall(zone: &NamedZone, wall: i64) -> (i64, i64) {
    let table = &histories()[zone.rules];
    // A zone that never changed its clocks has no table.
    if table.is_empty() {
        return (zone.raw, 0);
    }
    // `getTransitionIndex` with wall time: the last change whose local time is not after `wall`.
    let (mut low, mut high) = (0i64, table.len() as i64 - 1);
    let mut found = None;
    while low <= high {
        let mid = (low + high) / 2;
        let (at, offset, _) = table[mid as usize];
        let local = (at + i64::from(offset)) * 1000;
        match local.cmp(&wall) {
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid - 1,
            std::cmp::Ordering::Equal => {
                found = Some(mid);
                break;
            }
        }
    }
    // Past the table the last change stays (see above).
    let index = found.unwrap_or(if low >= table.len() as i64 {
        table.len() as i64 - 1
    } else {
        low - 1
    });
    if index < 0 {
        // Before the table: the raw offset.
        return (zone.raw, 0);
    }
    let (_, offset, saving) = table[index as usize];
    (
        (i64::from(offset) - i64::from(saving)) * 1000,
        i64::from(saving) * 1000,
    )
}

/// `GregorianCalendar.computeTime` (lenient): out-of-range fields carry over,
/// dates before the cutover are Julian.
fn calendar_millis(f: Fields) -> i64 {
    let year = f.year + f.month.div_euclid(12);
    let month = f.month.rem_euclid(12) + 1;
    let time = ((f.hour * 60 + f.minute) * 60 + f.second) * 1000;
    let extra_days = time.div_euclid(DAY_MS);
    let time = time.rem_euclid(DAY_MS);
    let gregorian = gregorian_day(year, month, f.day) + extra_days;
    let julian = julian_day(year, month, f.day) + extra_days;
    let day = match year.cmp(&1582) {
        std::cmp::Ordering::Less if julian < CUTOVER_DAY => julian,
        _ if gregorian >= CUTOVER_DAY => gregorian,
        _ => julian,
    };
    let local = day * DAY_MS + time;
    match &f.zone {
        None => local - f.offset,
        // `computeTime` with the zone offset unset: the zone's raw offset at this local time,
        // and the daylight saving the name fixed or the one in force then.
        Some(zone) => {
            let (raw, saving) = offsets_by_wall(zone, local);
            local - raw - zone.saving.unwrap_or(saving)
        }
    }
}

// ------------------------------------------------------------------ SimpleDateFormat

#[derive(Debug, Clone, Copy, PartialEq)]
enum Element {
    Literal(char),
    /// Pattern letter and how often it is repeated.
    Field(char, usize),
}

/// `java.text.SimpleDateFormat` for the patterns HRC's parsers use (letters
/// `y M d H h m s E z Z`), in English.
pub struct SimpleDateFormat {
    elements: Vec<Element>,
}

/// The zone a `SimpleDateFormat` remembers: the row of [`SDF_ZONES`] its last
/// parsed zone name belonged to is tried first the next time. HRC keeps one
/// formatter per thread, so this lives as long as an import.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZoneMemory(Option<usize>);

fn starts_with_ignore_case(text: &[char], at: usize, name: &str) -> bool {
    let mut i = at;
    for n in name.chars() {
        match text.get(i) {
            // String.regionMatches(ignoreCase = true, ...)
            Some(c)
                if c.to_uppercase().eq(n.to_uppercase())
                    || c.to_lowercase().eq(n.to_lowercase()) =>
            {
                i += 1
            }
            _ => return false,
        }
    }
    true
}

/// `DecimalFormat.parse` of the integer format a `SimpleDateFormat` owns,
/// then `Number.intValue()`: optional `-`, digits. Returns the value and the
/// position after it.
fn parse_number(text: &[char], at: usize, limit: usize) -> Option<(i64, usize)> {
    let mut i = at;
    let negative = i < limit && text[i] == '-';
    if negative {
        i += 1;
    }
    let start = i;
    let mut value: i128 = 0;
    let mut overflow = false;
    while i < limit && text[i].is_ascii_digit() {
        value = value * 10 + text[i].to_digit(10).unwrap() as i128;
        if value > i64::MAX as i128 {
            overflow = true;
            value = i64::MAX as i128;
        }
        i += 1;
    }
    if i == start {
        return None;
    }
    // A Long keeps its low 32 bits, a Double (too big for a long) saturates.
    let int = if overflow {
        i32::MAX
    } else {
        value as i64 as i32
    };
    let int = if negative { int.wrapping_neg() } else { int };
    Some((int as i64, i))
}

impl SimpleDateFormat {
    pub fn new(pattern: &str) -> SimpleDateFormat {
        let mut elements: Vec<Element> = Vec::new();
        for c in pattern.chars() {
            if c.is_ascii_alphabetic() {
                assert!(
                    "yMdHhmsEzZ".contains(c),
                    "pattern letter {c} is not supported"
                );
                if let Some(Element::Field(l, n)) = elements.last_mut() {
                    if *l == c {
                        *n += 1;
                        continue;
                    }
                }
                elements.push(Element::Field(c, 1));
            } else {
                assert!(c != '\'', "quoted text is not supported");
                elements.push(Element::Literal(c));
            }
        }
        SimpleDateFormat { elements }
    }

    /// `parse(text).getTime()`; `None` where Java throws `ParseException`.
    /// Text after the date is ignored, as in Java.
    pub fn parse(&self, text: &str, memory: &mut ZoneMemory) -> Option<i64> {
        let text: Vec<char> = text.chars().collect();
        let mut pos = 0;
        let mut f = Fields {
            year: 1970,
            month: 0,
            day: 1,
            ..Fields::default()
        };
        for (i, element) in self.elements.iter().enumerate() {
            match *element {
                Element::Literal(c) => {
                    if text.get(pos) != Some(&c) {
                        return None;
                    }
                    pos += 1;
                }
                Element::Field(letter, count) => {
                    // Fields that touch ("yyyyMMdd") are cut to their pattern width.
                    let obey_count = match self.elements.get(i + 1) {
                        Some(Element::Field('M', n)) => *n <= 2,
                        Some(Element::Field(l, _)) => "ydHhms".contains(*l),
                        _ => false,
                    };
                    pos = self.field(&text, pos, letter, count, obey_count, &mut f, memory)?;
                }
            }
        }
        Some(calendar_millis(f))
    }

    /// [`SimpleDateFormat::parse`] for a pattern without a zone.
    pub fn parse_plain(&self, text: &str) -> Option<i64> {
        self.parse(text, &mut ZoneMemory::default())
    }

    #[allow(clippy::too_many_arguments)]
    fn field(
        &self,
        text: &[char],
        start: usize,
        letter: char,
        count: usize,
        obey_count: bool,
        f: &mut Fields,
        memory: &mut ZoneMemory,
    ) -> Option<usize> {
        // Leading blanks are skipped for every kind of field, but names are matched at `start`.
        let mut at = start;
        loop {
            match text.get(at) {
                None => return None,
                Some(' ') | Some('\t') => at += 1,
                Some(_) => break,
            }
        }
        match letter {
            'M' if count >= 3 => {
                let (index, end) = match_name(text, start, &MONTHS, false)
                    .or_else(|| match_name(text, start, &MONTHS, true))?;
                f.month = index as i64;
                Some(end)
            }
            'E' => {
                // The weekday must be a weekday; which one does not matter once the day of the month is known.
                let (_, end) = match_name(text, start, &WEEKDAYS, false)
                    .or_else(|| match_name(text, start, &WEEKDAYS, true))?;
                Some(end)
            }
            'z' | 'Z' => zone(text, start, at, f, memory),
            _ => {
                let limit = if obey_count {
                    if start + count > text.len() {
                        return None;
                    }
                    start + count
                } else {
                    text.len()
                };
                let (value, end) = parse_number(text, at, limit)?;
                match letter {
                    'y' => f.year = value,
                    'M' => f.month = value - 1,
                    'd' => f.day = value,
                    'H' => f.hour = value,
                    // Twelve-hour clock without an AM/PM field: 12 is midnight, anything else is taken as it is.
                    'h' => f.hour = if value == 12 { 0 } else { value },
                    'm' => f.minute = value,
                    's' => f.second = value,
                    _ => unreachable!(),
                }
                Some(end)
            }
        }
    }
}

/// `SimpleDateFormat.matchString`: the longest name (full, or its three-letter
/// abbreviation) the text continues with, ignoring case.
fn match_name(text: &[char], at: usize, names: &[&str], short: bool) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (i, name) in names.iter().enumerate() {
        let name = if short { &name[..3] } else { name };
        if best.map_or(true, |(_, len)| name.len() > len) && starts_with_ignore_case(text, at, name)
        {
            best = Some((i, name.len()));
        }
    }
    best.map(|(i, len)| (i, at + len))
}

/// The zone field of `SimpleDateFormat.subParse`: "GMT", "GMT+h:mm", "+hhmm" or a zone name.
/// `start` is where the field begins, `at` the first character after blanks: Java looks for
/// "GMT" at the former, for everything else at the latter.
fn zone(
    text: &[char],
    start: usize,
    at: usize,
    f: &mut Fields,
    memory: &mut ZoneMemory,
) -> Option<usize> {
    let sign_at = |i: usize| match text.get(i) {
        Some('+') => 1,
        Some('-') => -1,
        _ => 0,
    };
    let sign = sign_at(at);
    if sign != 0 {
        return numeric_zone(text, at + 1, sign, false, f);
    }
    if matches!(text.get(at), Some('G' | 'g')) && starts_with_ignore_case(text, start, "GMT") {
        let sign = sign_at(start + 3);
        if sign == 0 {
            f.offset = 0;
            return Some(start + 3);
        }
        return numeric_zone(text, start + 4, sign, true, f);
    }
    // The formatter's current zone first (UTC until a name was parsed), then the default zone, then all.
    let order = memory
        .0
        .into_iter()
        .chain([UTC_ROW])
        .chain(0..SDF_ZONES.len());
    for row in order {
        let (long_standard, standard, long_daylight, daylight, raw, saving, rules) = SDF_ZONES[row];
        // `matchZoneString`: long standard, short standard, long daylight, short daylight.
        let names = [long_standard, standard, long_daylight, daylight];
        let Some(index) =
            (0..4).find(|&i| !names[i].is_empty() && starts_with_ignore_case(text, at, names[i]))
        else {
            continue;
        };
        let same = |a: &str, b: &str| {
            a.chars().count() == b.chars().count()
                && starts_with_ignore_case(&a.chars().collect::<Vec<_>>(), 0, b)
        };
        // One name for standard and daylight time: the calendar decides which it is.
        let use_same_name = index < 2 && same(names[index], names[index + 2]);
        let fixed = if index >= 2 {
            i64::from(saving) * 60_000
        } else {
            0
        };
        let by_calendar = use_same_name || (index >= 2 && fixed == 0);
        memory.0 = Some(row);
        f.zone = Some(NamedZone {
            rules: usize::from(rules),
            raw: i64::from(raw) * 60_000,
            saving: if by_calendar { None } else { Some(fixed) },
        });
        return Some(at + names[index].encode_utf16().count());
    }
    None
}

/// `SimpleDateFormat.subParseNumericZone`: "hh:mm" after "GMT+" (one hour digit allowed) or "hhmm".
fn numeric_zone(text: &[char], at: usize, sign: i64, colon: bool, f: &mut Fields) -> Option<usize> {
    let digit = |i: usize| {
        text.get(i).and_then(|c| {
            if c.is_ascii_digit() {
                c.to_digit(10)
            } else {
                None
            }
        })
    };
    let mut i = at;
    let mut hours = digit(i)? as i64;
    i += 1;
    // Java reads the next character before looking at it: at the end of the text this fails.
    text.get(i)?;
    match digit(i) {
        Some(d) => {
            hours = hours * 10 + d as i64;
            i += 1;
        }
        None if colon => {}
        None => return None,
    }
    if hours > 23 {
        return None;
    }
    if colon {
        if text.get(i) != Some(&':') {
            return None;
        }
        i += 1;
    }
    let minutes = digit(i)? as i64 * 10 + digit(i + 1)? as i64;
    if minutes > 59 {
        return None;
    }
    f.offset = sign * (hours * 60 + minutes) * 60_000;
    Some(i + 2)
}

// ------------------------------------------------------------------ DateTimeFormatter

/// The three `DateTimeFormatter` patterns of HRC's parsers (strict parsing, smart resolving).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StrictFormat {
    /// `yyyy/MM/dd H:mm:ss` (PokerStars).
    SlashedHour1,
    /// `yyyy/MM/dd HH:mm:ss` (GGPoker).
    SlashedHour2,
    /// `EEE MMM dd HH:mm:ss z yyyy` (PartyPoker tourney format); the zone is checked and ignored.
    JavaDate,
}

struct Cursor<'a> {
    text: &'a [char],
    pos: usize,
}

impl Cursor<'_> {
    fn literal(&mut self, c: char) -> Option<()> {
        if self.text.get(self.pos) == Some(&c) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    fn digits(&mut self, min: usize, max: usize) -> Option<(i64, usize)> {
        let start = self.pos;
        let mut value: i64 = 0;
        while self.pos - start < max {
            match self.text.get(self.pos).filter(|c| c.is_ascii_digit()) {
                Some(c) => value = value.checked_mul(10)?.checked_add(c.to_digit(10)? as i64)?,
                None => break,
            }
            self.pos += 1;
        }
        if self.pos - start < min {
            return None;
        }
        Some((value, self.pos - start))
    }

    /// `appendValue(field, 2)`.
    fn two(&mut self) -> Option<i64> {
        self.digits(2, 2).map(|v| v.0)
    }

    /// `yyyy`: four digits, more only after a `+`.
    fn year(&mut self) -> Option<i64> {
        let plus = self.text.get(self.pos) == Some(&'+');
        if plus {
            self.pos += 1;
        }
        let (value, len) = self.digits(4, 19)?;
        // Year of era: 1 to 999,999,999. A leading '-' parses in Java and fails here too, in resolving.
        if (plus && len <= 4) || (!plus && len > 4) || !(1..=999_999_999).contains(&value) {
            return None;
        }
        Some(value)
    }

    /// `EEE` or `MMM`: exactly the English abbreviation.
    fn name(&mut self, names: &[&str]) -> Option<usize> {
        for (i, name) in names.iter().enumerate() {
            let short: Vec<char> = name[..3].chars().collect();
            if self.text[self.pos..].starts_with(&short) {
                self.pos += 3;
                return Some(i);
            }
        }
        None
    }

    /// `z`: "UT", "UTC", "GMT", "GMT0", the longest zone text of the JDK, or "Z".
    fn zone(&mut self) -> Option<()> {
        let rest = &self.text[self.pos..];
        let is = |s: &str| rest.starts_with(&s.chars().collect::<Vec<char>>());
        let len = if is("UTC") {
            3
        } else if is("UT") {
            2
        } else if is("GMT0") {
            4
        } else if is("GMT") {
            3
        } else {
            match DTF_ZONES.iter().filter(|z| is(z)).map(|z| z.len()).max() {
                Some(len) => len,
                None if is("Z") => 1,
                None => return None,
            }
        };
        self.pos += len;
        Some(())
    }
}

impl StrictFormat {
    /// `Timestamp.valueOf(LocalDateTime.parse(text, formatter)).getTime()`;
    /// `None` where Java throws `DateTimeParseException`.
    pub fn parse(self, text: &str) -> Option<i64> {
        let chars: Vec<char> = text.chars().collect();
        let mut c = Cursor {
            text: &chars,
            pos: 0,
        };
        let (year, month, day, hour, minute, second, weekday);
        match self {
            StrictFormat::SlashedHour1 | StrictFormat::SlashedHour2 => {
                year = c.year()?;
                c.literal('/')?;
                month = c.two()?;
                c.literal('/')?;
                day = c.two()?;
                c.literal(' ')?;
                hour = if self == StrictFormat::SlashedHour1 {
                    c.digits(1, 19)?.0
                } else {
                    c.two()?
                };
                c.literal(':')?;
                minute = c.two()?;
                c.literal(':')?;
                second = c.two()?;
                weekday = None;
            }
            StrictFormat::JavaDate => {
                weekday = Some(c.name(&WEEKDAYS)?);
                c.literal(' ')?;
                month = c.name(&MONTHS)? as i64 + 1;
                c.literal(' ')?;
                day = c.two()?;
                c.literal(' ')?;
                hour = c.two()?;
                c.literal(':')?;
                minute = c.two()?;
                c.literal(':')?;
                second = c.two()?;
                c.literal(' ')?;
                c.zone()?;
                c.literal(' ')?;
                year = c.year()?;
            }
        }
        if c.pos != chars.len() {
            return None;
        }
        // Smart resolving takes 24:00:00 for the end of the day.
        let end_of_day = hour == 24 && minute == 0 && second == 0;
        if !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || (hour > 23 && !end_of_day)
            || minute > 59
            || second > 59
        {
            return None;
        }
        // Smart resolving: the 31st of a shorter month is its last day.
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let last = match month {
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => 31,
        };
        let day = day.min(last);
        if let Some(weekday) = weekday {
            // 1970-01-01 was a Thursday; WEEKDAYS starts with Sunday.
            if (gregorian_day(year, month, day) + 4).rem_euclid(7) != weekday as i64 {
                return None;
            }
        }
        // Timestamp.valueOf goes through java.util.Date, which has the same calendar as SimpleDateFormat.
        Some(calendar_millis(Fields {
            year,
            month: month - 1,
            day,
            hour,
            minute,
            second,
            offset: 0,
            zone: None,
        }))
    }
}

/// `yyyy-MM-dd HH:mm:ss` in UTC, for display.
pub fn format(millis: i64) -> String {
    let days = millis.div_euclid(DAY_MS);
    let time = millis.rem_euclid(DAY_MS) / 1000;
    // Civil date from a day number (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sdf(pattern: &str, text: &str) -> Option<String> {
        SimpleDateFormat::new(pattern)
            .parse(text, &mut ZoneMemory::default())
            .map(format)
    }

    #[test]
    fn lenient_formats() {
        assert_eq!(
            sdf("yyyy/MM/dd HH:mm:ss", "2021/03/14 19:05:12 UTC").unwrap(),
            "2021-03-14 19:05:12"
        );
        assert_eq!(
            sdf("yyyy/MM/dd HH:mm:ss", "2021/13/45 25:61:61").unwrap(),
            "2022-02-15 02:02:01"
        );
        assert_eq!(
            sdf("yyyy/MM/dd HH:mm:ss", "2021/3/4 5:6:7").unwrap(),
            "2021-03-04 05:06:07"
        );
        assert_eq!(
            sdf("yyyy-MM-dd hh:mm:ss", "2014-01-05 12:21:31/GMT").unwrap(),
            "2014-01-05 00:21:31"
        );
        assert_eq!(
            sdf("yyyy-MM-dd hh:mm:ss", "2014-01-05 15:21:31").unwrap(),
            "2014-01-05 15:21:31"
        );
        assert_eq!(
            sdf("yyyyMMddHHmmss", "20120131235958").unwrap(),
            "2012-01-31 23:59:58"
        );
        assert_eq!(sdf("dd MMM yyyy HH:mm:ss", "05 sept 2011 12:00:00"), None);
        assert_eq!(
            sdf("dd MMM yyyy HH:mm:ss", "05 SEPTEMBER 2011 12:00:00").unwrap(),
            "2011-09-05 12:00:00"
        );
        assert_eq!(
            sdf("EEEE,MMMM dd,HH:mm:ss yyyy", "Sunday,July 01,14:41:45 2007").unwrap(),
            "2007-07-01 14:41:45"
        );
        assert_eq!(sdf("yyyy/MM/dd HH:mm:ss", "2021/03/14"), None);
        assert_eq!(sdf("yyyy/MM/dd HH:mm:ss", "x2021/03/14 01:02:03"), None);
        assert_eq!(
            sdf("yyyy-MM-dd HH:mm:ss", "2021--1-14 01:02:03").unwrap(),
            "2020-11-14 01:02:03"
        );
    }

    #[test]
    fn zones() {
        let p = "EEE MMM dd HH:mm:ss z yyyy";
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 GMT 2009").unwrap(),
            "2009-07-13 20:37:35"
        );
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 GMT+01:00 2009").unwrap(),
            "2009-07-13 19:37:35"
        );
        assert_eq!(sdf(p, "Mon Jul 13 20:37:35 GMT+0100 2009"), None);
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 -0430 2009").unwrap(),
            "2009-07-14 01:07:35"
        );
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 CEST 2009").unwrap(),
            "2009-07-13 18:37:35"
        );
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 est 2009").unwrap(),
            "2009-07-14 01:37:35"
        );
        assert_eq!(sdf(p, "Mon Jul 13 20:37:35 XYZ 2009"), None);
        // A name stands for the zone of the first row of the JDK's table that has it, with that zone's
        // offset at the date: "MSK" is found at a zone two hours ahead of UTC in 2009 and three in 2012.
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 MSK 2009").unwrap(),
            "2009-07-13 18:37:35"
        );
        assert_eq!(
            sdf(p, "Fri Jul 13 20:37:35 MSK 2012").unwrap(),
            "2012-07-13 17:37:35"
        );
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 MSD 2009").unwrap(),
            "2009-07-13 17:37:35"
        );
        // Long names, and a daylight name in winter (the saving is applied all the same).
        assert_eq!(
            sdf(p, "Mon Jul 13 20:37:35 Eastern Daylight Time 2009").unwrap(),
            "2009-07-14 00:37:35"
        );
        assert_eq!(
            sdf(p, "Tue Jan 13 20:37:35 Central European Summer Time 2009").unwrap(),
            "2009-01-13 18:37:35"
        );
        assert_eq!(
            sdf("yyyy/MM/dd HH:mm:ss Z", "2012/01/31 23:59:58 +0200").unwrap(),
            "2012-01-31 21:59:58"
        );
    }

    #[test]
    fn strict_formats() {
        let p = |f: StrictFormat, s: &str| f.parse(s).map(format);
        assert_eq!(
            p(StrictFormat::SlashedHour1, "2021/03/14 9:05:12").unwrap(),
            "2021-03-14 09:05:12"
        );
        assert_eq!(
            p(StrictFormat::SlashedHour1, "2021/02/31 19:05:12").unwrap(),
            "2021-02-28 19:05:12"
        );
        assert_eq!(p(StrictFormat::SlashedHour1, "2021/3/14 19:05:12"), None);
        assert_eq!(p(StrictFormat::SlashedHour1, "2021/03/14 24:05:12"), None);
        assert_eq!(p(StrictFormat::SlashedHour1, "2021/03/14 19:05:12 "), None);
        assert_eq!(p(StrictFormat::SlashedHour2, "2021/03/14 9:05:12"), None);
        assert_eq!(
            p(StrictFormat::SlashedHour2, "+12021/03/14 09:05:12").unwrap(),
            "12021-03-14 09:05:12"
        );
        assert_eq!(
            p(StrictFormat::JavaDate, "Sat Jun 28 19:21:31 EDT 2008").unwrap(),
            "2008-06-28 19:21:31"
        );
        assert_eq!(
            p(StrictFormat::JavaDate, "Sun Jun 28 19:21:31 EDT 2008"),
            None
        );
        assert_eq!(
            p(StrictFormat::JavaDate, "Sat Jun 28 19:21:31 XYZ 2008"),
            None
        );
        assert_eq!(
            p(StrictFormat::JavaDate, "sat Jun 28 19:21:31 EDT 2008"),
            None
        );
    }

    #[test]
    fn calendars() {
        assert_eq!(gregorian_day(1970, 1, 1), 0);
        assert_eq!(gregorian_day(1582, 10, 15), CUTOVER_DAY);
        assert_eq!(julian_day(1582, 10, 5), CUTOVER_DAY);
        assert_eq!(format(0), "1970-01-01 00:00:00");
        assert_eq!(format(1615748712000), "2021-03-14 19:05:12");
    }
}
