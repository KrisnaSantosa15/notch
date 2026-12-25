//! Upcoming meetings from one private iCal link (Google, Outlook, iCloud and others offer one).
//! Fetched every 10 minutes on its own thread; without a link that thread sleeps for good.
//!
//! Local times are kept as seconds since 1970 counted on the local clock ("wall" time), and become
//! real unix time only through the zone they belong to.

use crate::media::unix_now;
use crate::system;
use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::Duration;
use windows::core::Result;
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior};
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const DAY: i64 = 86_400;
const REFRESH: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub uid: String,
    pub title: String,
    pub start: f64,
    pub end: f64,
    /// Link to the call, only for services Notch knows.
    pub join: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Status {
    #[default]
    Off,
    Checking,
    Ready,
    /// The link gave no calendar, or there is no connection.
    Failed,
}

#[derive(Default)]
struct Shared {
    url: String,
    changed: bool,
    status: Status,
    meetings: Vec<Meeting>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();

/// Turns a pasted link into one Notch may fetch: https only, and `webcal://` means the same thing.
pub fn clean_url(text: &str) -> Option<String> {
    let text = text.trim();
    let url = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("webcal") || scheme.eq_ignore_ascii_case("https") => {
            format!("https://{rest}")
        }
        _ => return None,
    };
    let ok = url.len() < 2000 && !url.contains(char::is_whitespace) && !host(&url)?.is_empty();
    ok.then_some(url)
}

/// Whether copied text is a calendar link, so Settings can offer to connect it.
pub fn looks_like_calendar(text: &str) -> bool {
    let feed = |url: String| {
        let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
        path.ends_with(".ics") || path.contains("/ical/") || text.trim().to_lowercase().starts_with("webcal")
    };
    clean_url(text).is_some_and(feed)
}

/// Sets the link to follow; an empty one stops everything and forgets the meetings.
pub fn follow(url: &str) {
    let mut shared = SHARED.lock().unwrap();
    let shared = shared.get_or_insert_with(Shared::default);
    let url = clean_url(url).unwrap_or_default();
    if shared.url != url {
        let status = if url.is_empty() { Status::Off } else { Status::Checking };
        *shared = Shared { url, changed: true, status, meetings: Vec::new() };
        WAKE.notify_all();
    }
}

pub fn meetings() -> Vec<Meeting> {
    SHARED.lock().unwrap().as_ref().map(|s| s.meetings.clone()).unwrap_or_default()
}

pub fn status() -> Status {
    SHARED.lock().unwrap().as_ref().map(|s| s.status).unwrap_or_default()
}

/// Debug: shows these meetings without any calendar.
pub fn pretend(meetings: Vec<Meeting>) {
    SHARED.lock().unwrap().get_or_insert_with(Shared::default).meetings = meetings;
}

/// Posts `msg` to the window whenever the list of meetings was refreshed.
pub fn start(hwnd: isize, msg: u32) {
    std::thread::spawn(move || loop {
        let url = {
            let mut guard = SHARED.lock().unwrap();
            while guard.as_ref().is_none_or(|s| s.url.is_empty()) {
                guard = WAKE.wait(guard).unwrap();
            }
            let shared = guard.as_mut().unwrap();
            shared.changed = false;
            shared.url.clone()
        };
        let found = fetch(&url).map(|text| upcoming(&text, unix_now()));
        let failed = found.is_none();
        let mut guard = SHARED.lock().unwrap();
        if let Some(shared) = guard.as_mut().filter(|s| s.url == url) {
            match found {
                Some(found) => {
                    shared.meetings = found;
                    shared.status = Status::Ready;
                }
                None => shared.status = Status::Failed,
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
            }
        }
        // offline or a hiccup: keep the last list and look again sooner
        let wait = if failed { REFRESH / 5 } else { REFRESH };
        let _ = WAKE.wait_timeout_while(guard, wait, |s| !s.as_ref().is_some_and(|s| s.changed));
    });
}

fn fetch(url: &str) -> Option<String> {
    let client = || -> Result<HttpClient> {
        let filter = HttpBaseProtocolFilter::new()?;
        filter.SetAllowUI(false)?; // a wrong link must never pop up a password dialog
        filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
        HttpClient::Create(&filter)
    };
    let text = system::http_get(&client().ok()?, url)?;
    text.contains("BEGIN:VCALENDAR").then_some(text)
}

// ---- iCal ------------------------------------------------------------------------------------

struct Line {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    /// `DTSTART;TZID="Asia/Jakarta":20261228T090000`: the colon that counts is outside the quotes.
    fn parse(raw: &str) -> Option<Line> {
        let mut quoted = false;
        let at = raw.find(|c| {
            quoted ^= c == '"';
            c == ':' && !quoted
        })?;
        let (head, value) = (&raw[..at], &raw[at + 1..]);
        let mut parts = head.split(';');
        let name = parts.next()?.to_ascii_uppercase();
        let params = parts
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string()))
            .collect();
        Some(Line { name, params, value: value.to_string() })
    }

    fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Long lines are folded: a line starting with a space continues the one before.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        match (raw.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(raw.to_string()),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Days since 1970 of a date, and back (Howard Hinnant's civil calendar algorithms).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

fn month_length(y: i64, m: i64) -> i64 {
    days(if m == 12 { y + 1 } else { y }, m % 12 + 1, 1) - days(y, m, 1)
}

/// 0 = Monday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

fn weekday_from(name: &str) -> Option<i64> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| *d == name).map(|i| i as i64)
}

#[derive(Clone, Debug, PartialEq)]
enum Zone {
    Utc,
    /// The clock of this PC.
    Here,
    Named(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Moment {
    wall: i64,
    zone: Zone,
    all_day: bool,
}

/// "20261228T090000" (with an optional Z) or "20261228".
fn moment(value: &str, tzid: Option<&str>) -> Option<Moment> {
    let digits = |from: usize, to: usize| value.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (digits(0, 4)?, digits(4, 6)?, digits(6, 8)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let all_day = value.as_bytes().get(8) != Some(&b'T');
    let clock = if all_day { 0 } else { digits(9, 11)? * 3600 + digits(11, 13)? * 60 + digits(13, 15).unwrap_or(0) };
    let zone = match tzid {
        _ if value.ends_with('Z') => Zone::Utc,
        Some(id) => Zone::Named(id.to_string()),
        None => Zone::Here,
    };
    Some(Moment { wall: days(y, m, d) * DAY + clock, zone, all_day })
}

fn moment_of(line: &Line) -> Option<Moment> {
    moment(line.value.trim(), line.param("TZID"))
}

/// One half of a time zone: the offset that applies from its yearly changeover.
#[derive(Default)]
struct Observance {
    offset: i64,
    start: i64,
    rule: Option<Rule>,
}

type Zones = HashMap<String, Vec<Observance>>;

impl Observance {
    /// The latest changeover at or before `wall`.
    fn onset(&self, wall: i64) -> Option<i64> {
        if wall < self.start {
            return None;
        }
        let Some(rule) = &self.rule else { return Some(self.start) };
        let (first, clock) = (self.start.div_euclid(DAY), self.start.rem_euclid(DAY));
        let today = wall.div_euclid(DAY);
        (0..=366).map(|back| today - back).find(|d| d * DAY + clock <= wall && rule.falls_on(first, *d)).map(|d| d * DAY + clock)
    }
}

fn offset(text: &str) -> Option<i64> {
    let sign = if text.starts_with('-') { -1 } else { 1 };
    let digits = text.trim_start_matches(['+', '-']);
    let (h, m) = (digits.get(0..2)?.parse::<i64>().ok()?, digits.get(2..4)?.parse::<i64>().ok()?);
    Some(sign * (h * 3600 + m * 60))
}

fn to_unix(wall: i64, zone: &Zone, zones: &Zones) -> f64 {
    let known = match zone {
        Zone::Utc => return wall as f64,
        Zone::Here => None,
        Zone::Named(id) if matches!(id.as_str(), "UTC" | "Etc/UTC" | "GMT" | "Etc/GMT") => return wall as f64,
        Zone::Named(id) => zones.get(id),
    };
    let current = known.and_then(|z| {
        let latest = z.iter().filter_map(|o| Some((o.onset(wall)?, o.offset))).max();
        latest.map(|(_, offset)| offset).or_else(|| z.first().map(|o| o.offset))
    });
    match current {
        Some(offset) => (wall - offset) as f64,
        None => local_to_unix(wall),
    }
}

/// Wall time on this PC to unix time, with the daylight saving rule of that day.
pub fn local_to_unix(wall: i64) -> f64 {
    let ((y, m, d), clock) = (date(wall.div_euclid(DAY)), wall.rem_euclid(DAY));
    let utc = system::local_to_utc([y, m, d, clock / 3600, clock / 60 % 60, clock % 60].map(|v| v as u16));
    match utc.map(|t| t.map(i64::from)) {
        Some([y, m, d, h, min, s]) => (days(y, m, d) * DAY + h * 3600 + min * 60 + s) as f64,
        None => wall as f64,
    }
}

/// The clock of this PC right now, as wall time.
pub fn local_now() -> i64 {
    let [y, m, d, h, min, s] = system::local_now().map(i64::from);
    days(y, m, d) * DAY + h * 3600 + min * 60 + s
}

/// Weekday of a wall time, 0 = Monday.
pub fn weekday_of(wall: i64) -> i64 {
    weekday(wall.div_euclid(DAY))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<i64>,
    until: Option<Moment>,
    /// (which one in the month, weekday): (2, 1) is the second Tuesday, (0, 1) every Tuesday.
    by_day: Vec<(i64, i64)>,
    by_month_day: Vec<i64>,
    by_month: Vec<i64>,
    by_set_pos: Vec<i64>,
    week_start: i64,
}

impl Rule {
    fn parse(text: &str) -> Option<Rule> {
        let parts: HashMap<String, &str> = text.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_uppercase(), v)).collect();
        let list = |key: &str| -> Vec<i64> {
            parts.get(key).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default()
        };
        let by_day = parts.get("BYDAY").map(|v| {
            v.split(',')
                .filter_map(|d| {
                    let at = d.len().checked_sub(2)?;
                    let nth = d.get(..at)?;
                    Some((if nth.is_empty() { 0 } else { nth.parse().ok()? }, weekday_from(d.get(at..)?)?))
                })
                .collect()
        });
        Some(Rule {
            freq: match *parts.get("FREQ")? {
                "DAILY" => Freq::Daily,
                "WEEKLY" => Freq::Weekly,
                "MONTHLY" => Freq::Monthly,
                "YEARLY" => Freq::Yearly,
                _ => return None,
            },
            interval: parts.get("INTERVAL").and_then(|v| v.parse().ok()).unwrap_or(1).max(1),
            count: parts.get("COUNT").and_then(|v| v.parse().ok()),
            until: parts.get("UNTIL").and_then(|v| moment(v, None)),
            by_day: by_day.unwrap_or_default(),
            by_month_day: list("BYMONTHDAY"),
            by_month: list("BYMONTH"),
            by_set_pos: list("BYSETPOS"),
            week_start: parts.get("WKST").and_then(|d| weekday_from(d)).unwrap_or(0),
        })
    }

    /// Whether the series that began on day `first` has an occurrence on `day` (COUNT and UNTIL aside).
    fn falls_on(&self, first: i64, day: i64) -> bool {
        if day < first {
            return false;
        }
        let ((y0, m0, d0), (y, m, _)) = (date(first), date(day));
        if !self.by_month.is_empty() && !self.by_month.contains(&m) {
            return false;
        }
        let on_weekday = |default: bool| if self.by_day.is_empty() { default } else { self.by_day.iter().any(|(_, w)| *w == weekday(day)) };
        match self.freq {
            Freq::Daily => (day - first) % self.interval == 0 && on_weekday(true),
            Freq::Weekly => {
                let week = |d: i64| (d - (weekday(d) - self.week_start).rem_euclid(7)).div_euclid(7);
                (week(day) - week(first)) % self.interval == 0 && on_weekday(weekday(day) == weekday(first))
            }
            Freq::Monthly => ((y - y0) * 12 + m - m0) % self.interval == 0 && self.in_month(day, d0),
            Freq::Yearly => (y - y0) % self.interval == 0 && (!self.by_month.is_empty() || m == m0) && self.in_month(day, d0),
        }
    }

    fn in_month(&self, day: i64, default: i64) -> bool {
        let (y, m, _) = date(day);
        let (begin, length) = (days(y, m, 1), month_length(y, m));
        let fits = |dom: i64| {
            let (nth, from_end) = ((dom - 1) / 7 + 1, -((length - dom) / 7 + 1));
            let w = weekday(begin + dom - 1);
            let by_date = self.by_month_day.is_empty() || self.by_month_day.iter().any(|d| *d == dom || *d == dom - length - 1);
            let by_day = self.by_day.is_empty() || self.by_day.iter().any(|(n, wd)| *wd == w && (*n == 0 || *n == nth || *n == from_end));
            let plain = self.by_month_day.is_empty() && self.by_day.is_empty();
            if plain { dom == default } else { by_date && by_day }
        };
        let dom = day - begin + 1;
        if self.by_set_pos.is_empty() {
            return fits(dom);
        }
        let set: Vec<i64> = (1..=length).filter(|d| fits(*d)).collect();
        self.by_set_pos.iter().any(|p| {
            let at = if *p > 0 { p - 1 } else { set.len() as i64 + p };
            usize::try_from(at).ok().and_then(|i| set.get(i)) == Some(&dom)
        })
    }
}

#[derive(Default)]
struct Event {
    uid: String,
    title: String,
    start: Option<Moment>,
    end: Option<Moment>,
    duration: Option<i64>,
    rule: Option<Rule>,
    except: Vec<Moment>,
    replaces: Option<Moment>,
    cancelled: bool,
    declined: bool,
    /// Where a call link may hide, best place first.
    places: [String; 4],
}

/// "PT1H30M", "P1D"
fn duration(text: &str) -> Option<i64> {
    let (mut total, mut n) = (0, 0);
    for c in text.trim_start_matches(['+', 'P']).chars() {
        match c {
            '0'..='9' => n = (n * 10 + c.to_digit(10)? as i64).min(1_000_000),
            'T' => {}
            _ => {
                total += n * match c {
                    'W' => 7 * DAY,
                    'D' => DAY,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => return None,
                };
                n = 0;
            }
        }
    }
    Some(total)
}

fn read(text: &str) -> (Vec<Event>, Zones) {
    let (mut events, mut zones) = (Vec::new(), Zones::new());
    let mut blocks: Vec<String> = Vec::new();
    let (mut event, mut half, mut zone) = (Event::default(), Observance::default(), String::new());
    let mut owner = String::new(); // Google names the calendar after the account
    for line in unfold(text).iter().filter_map(|l| Line::parse(l)) {
        let value = line.value.trim();
        match line.name.as_str() {
            "BEGIN" => {
                match value {
                    "VEVENT" => event = Event::default(),
                    "STANDARD" | "DAYLIGHT" => half = Observance::default(),
                    _ => {}
                }
                blocks.push(value.to_string());
                continue;
            }
            "END" => {
                match blocks.pop().as_deref() {
                    Some("VEVENT") => events.push(std::mem::take(&mut event)),
                    Some("STANDARD" | "DAYLIGHT") => zones.entry(zone.clone()).or_default().push(std::mem::take(&mut half)),
                    _ => {}
                }
                continue;
            }
            _ => {}
        }
        match (blocks.last().map(String::as_str), line.name.as_str()) {
            (Some("VCALENDAR"), "X-WR-CALNAME") if value.contains('@') => owner = value.to_lowercase(),
            (Some("VTIMEZONE"), "TZID") => zone = value.to_string(),
            (Some("STANDARD" | "DAYLIGHT"), "TZOFFSETTO") => half.offset = offset(value).unwrap_or(0),
            (Some("STANDARD" | "DAYLIGHT"), "DTSTART") => half.start = moment(value, None).map_or(0, |m| m.wall),
            (Some("STANDARD" | "DAYLIGHT"), "RRULE") => half.rule = Rule::parse(value),
            (Some("VEVENT"), name) => match name {
                "UID" => event.uid = value.to_string(),
                "SUMMARY" => event.title = unescape(value).split_whitespace().collect::<Vec<_>>().join(" "),
                "DTSTART" => event.start = moment_of(&line),
                "DTEND" => event.end = moment_of(&line),
                "DURATION" => event.duration = duration(value),
                "RRULE" => event.rule = Rule::parse(value),
                "EXDATE" => event.except.extend(value.split(',').filter_map(|v| moment(v, line.param("TZID")))),
                "RECURRENCE-ID" => event.replaces = moment_of(&line),
                "STATUS" => event.cancelled = value == "CANCELLED",
                "ATTENDEE" => {
                    let me = !owner.is_empty() && value.to_lowercase().ends_with(&owner);
                    event.declined |= me && line.param("PARTSTAT") == Some("DECLINED");
                }
                "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" => event.places[0] = unescape(value),
                "LOCATION" => event.places[1] = unescape(value),
                "URL" => event.places[2] = unescape(value),
                "DESCRIPTION" => event.places[3] = unescape(value),
                _ => {}
            },
            _ => {}
        }
    }
    (events, zones)
}

/// Meetings that have not ended yet and start within a day, soonest first.
pub fn upcoming(text: &str, now: f64) -> Vec<Meeting> {
    let (events, zones) = read(text);
    let unix = |m: &Moment| to_unix(m.wall, &m.zone, &zones);
    // single occurrences that were moved or cancelled on their own
    let replaced: Vec<(&str, f64)> = events.iter().filter_map(|e| Some((e.uid.as_str(), unix(e.replaces.as_ref()?)))).collect();
    let mut out = Vec::new();
    for e in &events {
        let Some(first) = e.start.as_ref().filter(|s| !s.all_day && !e.cancelled && !e.declined) else { continue };
        let length = match (&e.end, e.duration) {
            (Some(end), _) => unix(end) - unix(first),
            (None, Some(d)) => d as f64,
            _ => 0.0,
        }
        .max(0.0);
        let mut add = |wall: i64| {
            let start = to_unix(wall, &first.zone, &zones);
            if start + length > now && start < now + DAY as f64 {
                out.push(Meeting {
                    uid: e.uid.clone(),
                    title: if e.title.is_empty() { "Meeting".into() } else { e.title.clone() },
                    start,
                    end: start + length,
                    join: e.places.iter().find_map(|p| call_link(p)),
                });
            }
        };
        let Some(rule) = e.rule.as_ref().filter(|_| e.replaces.is_none()) else {
            add(first.wall);
            continue;
        };
        let (day0, clock) = (first.wall.div_euclid(DAY), first.wall.rem_euclid(DAY));
        let today = (now as i64).div_euclid(DAY);
        for day in (today - 2).max(day0)..=today + 2 {
            let (wall, start) = (day * DAY + clock, to_unix(day * DAY + clock, &first.zone, &zones));
            let over = rule.until.as_ref().is_some_and(|u| match (u.all_day, &u.zone) {
                (true, _) => day > u.wall.div_euclid(DAY),
                (_, Zone::Utc) => start > u.wall as f64,
                _ => wall > u.wall,
            });
            let used_up = || rule.count.is_some_and(|n| (day0..=day).filter(|d| rule.falls_on(day0, *d)).count() as i64 > n);
            let skipped = || {
                e.except.iter().any(|x| if x.all_day { x.wall.div_euclid(DAY) == day } else { unix(x) == start })
                    || replaced.contains(&(e.uid.as_str(), start))
            };
            // the first day always counts, even when the rule itself would skip it
            if !over && (day == day0 || rule.falls_on(day0, day)) && !used_up() && !skipped() {
                add(wall);
            }
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

// ---- Call links ------------------------------------------------------------------------------

const SERVICES: [&str; 8] =
    ["meet.google.com", "zoom.us", "teams.microsoft.com", "teams.live.com", "webex.com", "whereby.com", "meet.jit.si", "zoomgov.com"];

fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    // "https://zoom.us@evil.example" goes to evil.example
    (!authority.contains('@')).then(|| authority.split(':').next().unwrap_or(""))
}

/// The first link to a known call service. Anyone can send an invitation, so nothing else is opened.
pub fn call_link(text: &str) -> Option<String> {
    text.match_indices("https://").find_map(|(at, _)| {
        let rest = &text[at..];
        let end = rest.find(|c: char| c.is_whitespace() || c.is_control() || "<>\"'\\|^`{}[]()".contains(c)).unwrap_or(rest.len());
        let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!']);
        let host = host(url)?.to_lowercase();
        let known = SERVICES.iter().any(|s| host == *s || host.strip_suffix(s).is_some_and(|sub| sub.ends_with('.')));
        known.then(|| url.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i64, m: i64, d: i64, h: i64, min: i64) -> f64 {
        (days(y, m, d) * DAY + h * 3600 + min * 60) as f64
    }

    fn cal(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\n{}\r\nEND:VCALENDAR\r\n", body.trim().replace('\n', "\r\n"))
    }

    fn event(body: &str) -> String {
        cal(&format!("BEGIN:VEVENT\nUID:a\nSUMMARY:Sync\n{}\nEND:VEVENT", body.trim()))
    }

    /// Whether the event has an occurrence starting exactly then.
    fn on(ics: &str, at: f64) -> bool {
        upcoming(ics, at - 60.0).iter().any(|m| m.start == at)
    }

    const NEW_YORK: &str = "BEGIN:VTIMEZONE
TZID:America/New_York
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
TZOFFSETTO:-0400
DTSTART:19700308T020000
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
TZOFFSETTO:-0500
DTSTART:19701101T020000
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
END:STANDARD
END:VTIMEZONE";

    #[test]
    fn dates_round_trip() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2026, 12, 25), 20_812);
        assert_eq!(weekday(days(2026, 12, 25)), 4); // Friday
        for d in (-1000..60_000).step_by(17) {
            let (y, m, dd) = date(d);
            assert_eq!(days(y, m, dd), d);
        }
        assert_eq!((month_length(2028, 2), month_length(2026, 12)), (29, 31));
    }

    #[test]
    fn reads_a_plain_event() {
        let ics = event("DTSTART:20261228T020000Z\nDTEND:20261228T030000Z\nLOCATION:https://meet.google.com/abc-defg-hij");
        let found = upcoming(&ics, utc(2026, 12, 28, 1, 55));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title.as_str(), found[0].start), ("Sync", utc(2026, 12, 28, 2, 0)));
        assert_eq!(found[0].end, utc(2026, 12, 28, 3, 0));
        assert_eq!(found[0].join.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert!(upcoming(&ics, utc(2026, 12, 28, 3, 0)).is_empty(), "it has ended");
        assert!(upcoming(&ics, utc(2026, 12, 26, 3, 0)).is_empty(), "too far ahead");
    }

    #[test]
    fn folded_and_escaped_text() {
        let ics = event("DTSTART:20261228T020000Z\nDESCRIPTION:Join here\\, please:\\nhttps://us02web.zo\n om.us/j/123?pwd=x\\nThanks");
        assert_eq!(upcoming(&ics, utc(2026, 12, 28, 1, 0))[0].join.as_deref(), Some("https://us02web.zoom.us/j/123?pwd=x"));
    }

    #[test]
    fn a_zone_follows_its_own_daylight_saving() {
        let ics = cal(&format!(
            "{NEW_YORK}\nBEGIN:VEVENT\nUID:a\nDTSTART;TZID=America/New_York:20260105T090000\nRRULE:FREQ=WEEKLY\nEND:VEVENT"
        ));
        assert!(on(&ics, utc(2026, 3, 2, 14, 0)), "winter is UTC-5");
        assert!(on(&ics, utc(2026, 3, 9, 13, 0)), "summer is UTC-4");
        assert!(on(&ics, utc(2026, 10, 26, 13, 0)));
        assert!(on(&ics, utc(2026, 11, 2, 14, 0)));
        assert!(!on(&ics, utc(2026, 11, 3, 14, 0)));
    }

    #[test]
    fn repeating_rules() {
        let rule = |start: &str, rule: &str| event(&format!("DTSTART:{start}\nRRULE:{rule}"));
        let weekdays = rule("20261201T020000Z", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
        assert!(on(&weekdays, utc(2026, 12, 25, 2, 0)) && !on(&weekdays, utc(2026, 12, 26, 2, 0)));
        let fortnight = rule("20261201T020000Z", "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU");
        assert!(on(&fortnight, utc(2026, 12, 15, 2, 0)) && !on(&fortnight, utc(2026, 12, 22, 2, 0)));
        let second_tuesday = rule("20260113T020000Z", "FREQ=MONTHLY;BYDAY=2TU");
        assert!(on(&second_tuesday, utc(2026, 12, 8, 2, 0)) && !on(&second_tuesday, utc(2026, 12, 15, 2, 0)));
        let outlook_style = rule("20260113T020000Z", "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2");
        assert!(on(&outlook_style, utc(2026, 12, 8, 2, 0)) && !on(&outlook_style, utc(2026, 12, 1, 2, 0)));
        let last_friday = rule("20260130T020000Z", "FREQ=MONTHLY;BYDAY=-1FR");
        assert!(on(&last_friday, utc(2026, 12, 25, 2, 0)) && !on(&last_friday, utc(2026, 12, 18, 2, 0)));
        let month_end = rule("20260131T020000Z", "FREQ=MONTHLY;BYMONTHDAY=-1");
        assert!(on(&month_end, utc(2026, 2, 28, 2, 0)));
        let thrice = rule("20261201T020000Z", "FREQ=DAILY;COUNT=3");
        assert!(on(&thrice, utc(2026, 12, 3, 2, 0)) && !on(&thrice, utc(2026, 12, 4, 2, 0)));
        let until = rule("20261201T020000Z", "FREQ=DAILY;UNTIL=20261203T020000Z");
        assert!(on(&until, utc(2026, 12, 3, 2, 0)) && !on(&until, utc(2026, 12, 4, 2, 0)));
        let yearly = rule("20201225T020000Z", "FREQ=YEARLY");
        assert!(on(&yearly, utc(2026, 12, 25, 2, 0)) && !on(&yearly, utc(2026, 11, 25, 2, 0)));
    }

    #[test]
    fn moved_skipped_and_cancelled_occurrences() {
        let ics = cal(
            "BEGIN:VEVENT\nUID:a\nDTSTART:20261201T020000Z\nRRULE:FREQ=DAILY\nEXDATE:20261224T020000Z\nEND:VEVENT
BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261225T020000Z\nDTSTART:20261225T050000Z\nEND:VEVENT
BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261226T020000Z\nDTSTART:20261226T020000Z\nSTATUS:CANCELLED\nEND:VEVENT",
        );
        assert!(on(&ics, utc(2026, 12, 23, 2, 0)));
        assert!(!on(&ics, utc(2026, 12, 24, 2, 0)), "skipped");
        assert!(!on(&ics, utc(2026, 12, 25, 2, 0)) && on(&ics, utc(2026, 12, 25, 5, 0)), "moved");
        assert!(!on(&ics, utc(2026, 12, 26, 2, 0)), "cancelled");
    }

    #[test]
    fn all_day_and_declined_events_stay_quiet() {
        assert!(upcoming(&event("DTSTART;VALUE=DATE:20261228"), utc(2026, 12, 27, 23, 0)).is_empty());
        let ics = cal(
            "X-WR-CALNAME:me@example.com\nBEGIN:VEVENT\nUID:a\nDTSTART:20261228T020000Z
ATTENDEE;CN=\"A: B\";PARTSTAT=DECLINED:mailto:me@example.com\nEND:VEVENT
BEGIN:VEVENT\nUID:b\nDTSTART:20261228T020000Z
ATTENDEE;PARTSTAT=DECLINED:mailto:you@example.com\nEND:VEVENT",
        );
        let found = upcoming(&ics, utc(2026, 12, 28, 1, 0));
        assert_eq!(found.iter().map(|m| m.uid.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn only_known_call_links_open() {
        let yes = |t: &str| call_link(t).is_some();
        assert!(yes("Teams <https://teams.microsoft.com/l/meetup-join/19%3a>"));
        assert!(yes("https://example.com/agenda then https://acme.webex.com/meet/x"));
        assert!(!yes("https://zoom.us@evil.example/j/1"));
        assert!(!yes("https://zoom.us.evil.example/j/1"));
        assert!(!yes("https://evilzoom.us/j/1"));
        assert!(!yes("http://zoom.us/j/1") && !yes("file:///C:/x.exe"));
        assert_eq!(call_link("(https://zoom.us/j/1).").as_deref(), Some("https://zoom.us/j/1"));
    }

    #[test]
    fn calendar_links() {
        assert_eq!(clean_url(" webcal://p01.icloud.com/x ").as_deref(), Some("https://p01.icloud.com/x"));
        assert!(clean_url("http://example.com/a.ics").is_none() && clean_url("file://a.ics").is_none());
        assert!(looks_like_calendar("https://calendar.google.com/calendar/ical/x/private-1/basic.ics"));
        assert!(!looks_like_calendar("https://example.com/") && !looks_like_calendar("hello"));
    }

    #[test]
    fn odd_input_does_not_crash() {
        for body in ["DTSTART:", "DTSTART:2026", "DTSTART:20261301T000000Z", "DTSTART;TZID=X:20261228T0é", "RRULE:FREQ=DAILY;BYDAY=é"] {
            upcoming(&event(body), utc(2026, 12, 28, 0, 0));
        }
        upcoming("END:VEVENT\nBEGIN:VEVENT\n :\nBEGIN:", 0.0);
    }
}
