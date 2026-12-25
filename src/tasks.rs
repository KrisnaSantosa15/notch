//! Simple to-do list. A time suffix becomes a reminder: "Team sync 15.30", "Call Dina at 9:00".
//! It can repeat: "Stand-up every weekday 09:30", "Minum obat tiap hari jam 7.00".

use crate::calendar::{local_now, local_to_unix, weekday_of};
use crate::media::unix_now;

const EVERY_DAY: u8 = 0b111_1111;
const WEEKDAYS: u8 = 0b1_1111;

#[derive(Clone)]
pub struct Task {
    pub text: String,
    pub done: bool,
    /// Reminder timestamp (unix seconds).
    pub due: Option<f64>,
    /// Formatted reminder time to display, e.g. "15:30".
    pub label: String,
    pub notified: bool,
    /// Days it comes back on, one bit each from Monday. 0 = only once.
    pub repeat: u8,
}

impl Task {
    pub fn parse(input: &str) -> Option<Task> {
        let all: Vec<&str> = input.split_whitespace().collect();
        let (mut words, mut due, mut label, mut repeat) = (all.clone(), None, String::new(), 0);
        // the days may come after the time ("09:30 every day") or before it
        let after = take_days(&mut words);
        if let Some((h, m)) = take_time(&mut words) {
            repeat = if after != 0 { after } else { take_days(&mut words) };
            due = Some(next_occurrence(h, m, repeat, unix_now()));
            label = format!("{}{h:02}:{m:02}", days_label(repeat));
        } else {
            words = all;
        }
        let text = words.join(" ");
        (!text.is_empty()).then_some(Task { text, done: false, due, label, notified: false, repeat })
    }

    /// Moves a repeating task past the occurrence it is waiting for.
    pub fn advance(&mut self) {
        let time = self.label.rsplit(' ').next().and_then(|t| clock(t, false));
        if let Some((h, m)) = time {
            self.due = Some(next_occurrence(h, m, self.repeat, unix_now().max(self.due.unwrap_or(0.0))));
        }
    }

    /// Rings again in ten minutes. A repeating task keeps its own time after that.
    pub fn snooze(&mut self) {
        self.due = Some(unix_now() + 600.0);
        self.notified = false;
        if self.repeat == 0 {
            self.label = hhmm(local_now() + 600);
        }
    }

    pub fn overdue(&self) -> bool {
        !self.done && self.due.is_some_and(|d| d <= unix_now())
    }
}

/// "15:30", "15.30" (if allow_dot), "9pm", "9:30am" -> (hour, minute) in 24h
fn clock(s: &str, allow_dot: bool) -> Option<(u32, u32)> {
    let s = s.to_lowercase();
    let (s, pm) = match (s.strip_suffix("pm"), s.strip_suffix("am")) {
        (Some(rest), _) => (rest.to_string(), Some(true)),
        (_, Some(rest)) => (rest.to_string(), Some(false)),
        _ => (s, None),
    };
    let (h, m) = match s.split_once(':').or_else(|| allow_dot.then(|| s.split_once('.')).flatten()) {
        Some((h, m)) if m.len() == 2 => (h, m),
        None if pm.is_some() => (s.as_str(), "00"), // bare "9pm"
        _ => return None,
    };
    if h.is_empty() || h.len() > 2 {
        return None;
    }
    let (mut h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    if let Some(pm) = pm {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    (h < 24 && m < 60).then_some((h, m))
}

/// Removes a trailing time, with the "at" / "jam" in front of it.
fn take_time(words: &mut Vec<&str>) -> Option<(u32, u32)> {
    let at = |w: &str| matches!(w.to_lowercase().as_str(), "at" | "jam" | "pukul" | "@");
    let last = words.last().copied()?;
    // "15.30" only counts after at/jam/pukul/@, so "Version 2.10" stays plain text
    let keyword = words.len() >= 2 && at(words[words.len() - 2]);
    let time = clock(last.trim_start_matches('@'), keyword || last.starts_with('@'))?;
    words.pop();
    if words.last().is_some_and(|w| at(w)) {
        words.pop();
    }
    Some(time)
}

/// Removes trailing words like "every weekday" or "tiap senin" and returns the days they mean.
fn take_days(words: &mut Vec<&str>) -> u8 {
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let tail: Vec<&str> = lower.iter().map(String::as_str).collect();
    let every = |w: &str| matches!(w, "every" | "each" | "setiap" | "tiap");
    let (used, days) = match tail.as_slice() {
        [.., "daily" | "everyday"] => (1, EVERY_DAY),
        [.., "weekdays"] => (1, WEEKDAYS),
        [.., e, "hari", "kerja"] if every(e) => (3, WEEKDAYS),
        [.., e, "hari", d] if every(e) && day_named(d) != 0 => (3, day_named(d)),
        [.., e, "day" | "hari"] if every(e) => (2, EVERY_DAY),
        [.., e, "weekday"] if every(e) => (2, WEEKDAYS),
        [.., e, d] if every(e) && day_named(d) != 0 => (2, day_named(d)),
        _ => (0, 0),
    };
    words.truncate(words.len() - used);
    days
}

fn day_named(word: &str) -> u8 {
    const NAMES: [[&str; 3]; 7] = [
        ["mon", "monday", "senin"],
        ["tue", "tuesday", "selasa"],
        ["wed", "wednesday", "rabu"],
        ["thu", "thursday", "kamis"],
        ["fri", "friday", "jumat"],
        ["sat", "saturday", "sabtu"],
        ["sun", "sunday", "minggu"],
    ];
    NAMES.iter().position(|n| n.contains(&word)).map_or(0, |i| 1 << i)
}

fn days_label(repeat: u8) -> &'static str {
    match repeat {
        0 => "",
        EVERY_DAY => "Daily ",
        WEEKDAYS => "Weekdays ",
        d => ["Mon ", "Tue ", "Wed ", "Thu ", "Fri ", "Sat ", "Sun "][d.trailing_zeros() as usize % 7],
    }
}

/// Clock face of a wall time, e.g. "09:05".
pub fn hhmm(wall: i64) -> String {
    let minutes = wall.rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The next time the clock shows h:m after the unix time `after`, on one of the `repeat` days.
fn next_occurrence(h: u32, m: u32, repeat: u8, after: f64) -> f64 {
    let now = local_now();
    let midnight = now - now.rem_euclid(86_400);
    (0..=15)
        .map(|day| midnight + day * 86_400 + h as i64 * 3600 + m as i64 * 60)
        .filter(|wall| repeat == 0 || repeat >> weekday_of(*wall) & 1 == 1)
        .map(local_to_unix)
        .find(|t| *t > after)
        .unwrap_or(after + 86_400.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_time_suffix() {
        let t = Task::parse("Rapat tim jam 15.30").unwrap();
        assert_eq!((t.text.as_str(), t.label.as_str()), ("Rapat tim", "15:30"));
        assert!(t.due.is_some());
        let t = Task::parse("Call Dina at 9:05").unwrap();
        assert_eq!((t.text.as_str(), t.label.as_str()), ("Call Dina", "09:05"));
        let t = Task::parse("Beli kopi").unwrap();
        assert!(t.due.is_none());
        assert!(Task::parse("15:30").is_none());
        assert!(Task::parse("Versi 1.2").unwrap().due.is_none());
        assert!(Task::parse("Version 2.10").unwrap().due.is_none());
        assert_eq!(Task::parse("Gym 9pm").unwrap().label, "21:00");
        assert_eq!(Task::parse("Lunch 12:30pm").unwrap().label, "12:30");
        assert_eq!(Task::parse("Flight 12am").unwrap().label, "00:00");
        assert_eq!(Task::parse("Sync @9.15").unwrap().label, "09:15");
    }

    #[test]
    fn reads_repeating_days() {
        let read = |s: &str| Task::parse(s).map(|t| (t.text.clone(), t.repeat, t.label.clone())).unwrap();
        let want = |text: &str, repeat: u8, label: &str| (text.to_string(), repeat, label.to_string());
        assert_eq!(read("Stand-up every weekday 09:30"), want("Stand-up", WEEKDAYS, "Weekdays 09:30"));
        assert_eq!(read("Stand-up 09:30 every day"), want("Stand-up", EVERY_DAY, "Daily 09:30"));
        assert_eq!(read("Minum obat tiap hari jam 7.00"), want("Minum obat", EVERY_DAY, "Daily 07:00"));
        assert_eq!(read("Rapat setiap hari Senin pukul 10.00"), want("Rapat", 1, "Mon 10:00"));
        assert_eq!(read("Laporan tiap hari kerja 16:00"), want("Laporan", WEEKDAYS, "Weekdays 16:00"));
        assert_eq!(read("Water plants every sun 8am"), want("Water plants", 1 << 6, "Sun 08:00"));
        assert_eq!(read("Smile every day"), want("Smile every day", 0, ""), "no time, no reminder");
        assert!(Task::parse("every day 09:00").is_none());
    }

    #[test]
    fn a_repeating_task_moves_on() {
        let mut t = Task::parse("Stand-up every weekday 09:30").unwrap();
        for _ in 0..5 {
            let before = t.due.unwrap();
            t.advance();
            let gap = (t.due.unwrap() - before) / 3600.0;
            // 1 or 3 days, give or take an hour when the clocks change
            assert!((gap - 24.0).abs() <= 1.0 || (gap - 72.0).abs() <= 1.0, "{gap} h");
        }
        t.snooze();
        assert!((t.due.unwrap() - unix_now() - 600.0).abs() < 2.0);
        assert_eq!(t.label, "Weekdays 09:30");
        let mut once = Task::parse("Call Dina 9:05").unwrap();
        once.snooze();
        assert_eq!(once.label, hhmm(local_now() + 600));
    }
}
