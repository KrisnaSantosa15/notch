//! Live activities from any script or program: `notch live "Build" 40`, then `notch done "Build"`.
//! The second process hands one short message to the running notch and exits. Nothing listens on the
//! network, and a message can only change what the pill shows.

use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAGIC: usize = 0x4E6F_7463;
const MAX_BYTES: usize = 1024;
const MAX_TITLE: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub state: State,
    /// 0..1, if the script knows how far it is.
    pub progress: Option<f32>,
    pub title: String,
    /// When it was sent, in ms: processes started back to back can overtake each other.
    pub sent: u64,
}

pub struct Activity {
    pub title: String,
    pub state: State,
    pub progress: Option<f32>,
    pub started: Instant,
    /// When it entered its current state, and when it was last heard of.
    pub since: Instant,
    pub updated: Instant,
    pub sent: u64,
}

impl Activity {
    pub fn running(&self) -> bool {
        self.state == State::Running
    }

    /// Worth covering the music for: it just began or just ended.
    pub fn loud(&self) -> bool {
        self.since.elapsed().as_secs_f32() < if self.running() { 3.0 } else { 6.0 }
    }

    /// Ended a while ago, or its script died without saying so.
    pub fn over(&self) -> bool {
        if self.running() { self.updated.elapsed().as_secs() > 3600 } else { !self.loud() }
    }
}

/// Reads `live <title> [percent]`, `done <title>` or `fail <title>`. None for anything else.
pub fn from_args(args: &[String], sent: u64) -> Option<Message> {
    let state = match args.first()?.as_str() {
        "live" => State::Running,
        "done" => State::Done,
        "fail" => State::Failed,
        _ => return None,
    };
    let mut words = &args[1..];
    let mut progress = None;
    if let (State::Running, [title @ .., last]) = (state, words) {
        if let Some(p) = last.trim_end_matches('%').parse::<f32>().ok().filter(|p| p.is_finite() && !title.is_empty()) {
            progress = Some((p / 100.0).clamp(0.0, 1.0));
            words = title;
        }
    }
    Some(Message { state, progress, title: clean(&words.join(" "))?, sent })
}

fn clean(title: &str) -> Option<String> {
    let title: String = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then(|| title.chars().take(MAX_TITLE).collect::<String>().trim_end().to_string())
}

fn encode(m: &Message) -> String {
    let state = match m.state {
        State::Running => "live",
        State::Done => "done",
        State::Failed => "fail",
    };
    format!("{state}\t{}\t{}\t{}", m.progress.unwrap_or(-1.0), m.sent, m.title)
}

fn decode(bytes: &[u8]) -> Option<Message> {
    let mut parts = std::str::from_utf8(bytes).ok()?.splitn(4, '\t');
    let state = match parts.next()? {
        "live" => State::Running,
        "done" => State::Done,
        "fail" => State::Failed,
        _ => return None,
    };
    let progress = parts.next()?.parse::<f32>().ok().filter(|p| (0.0..=1.0).contains(p));
    let sent = parts.next()?.parse().ok()?;
    Some(Message { state, progress, title: clean(parts.next()?)?, sent })
}

/// Hands the message to every running notch. False if there is none.
pub fn send(m: &Message) -> bool {
    let text = encode(m);
    let data = COPYDATASTRUCT { dwData: MAGIC, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
    let mut delivered = false;
    let mut last = HWND::default();
    unsafe {
        while let Ok(hwnd) = FindWindowExW(None, last, w!("NotchPrototype"), None) {
            let mut answer = 0;
            let lp = LPARAM(&data as *const _ as isize);
            SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), lp, SMTO_ABORTIFHUNG, 1000, Some(&mut answer));
            delivered |= answer == 1;
            last = hwnd;
        }
    }
    delivered
}

/// # Safety
/// `lp` must be the LPARAM of a WM_COPYDATA message being handled right now.
pub unsafe fn receive(lp: LPARAM) -> Option<Message> {
    let data = (lp.0 as *const COPYDATASTRUCT).as_ref()?;
    if data.dwData != MAGIC || data.lpData.is_null() || data.cbData as usize > MAX_BYTES {
        return None;
    }
    decode(std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Option<Message> {
        from_args(&line.iter().map(|s| s.to_string()).collect::<Vec<_>>(), 7)
    }

    #[test]
    fn reads_commands() {
        let m = args(&["live", "Build", "40"]).unwrap();
        assert_eq!((m.title.as_str(), m.progress, m.state), ("Build", Some(0.4), State::Running));
        assert_eq!(args(&["live", "cargo", "build", "250%"]).unwrap().progress, Some(1.0));
        assert_eq!(args(&["live", "42"]).unwrap().title, "42", "a lone number is a title");
        assert_eq!(args(&["done", "Chapter", "7"]).unwrap().title, "Chapter 7");
        assert!(args(&["live"]).is_none() && args(&["live", " \n"]).is_none() && args(&["--autostart"]).is_none() && args(&[]).is_none());
    }

    #[test]
    fn survives_the_trip() {
        for line in [vec!["live", "Ünï 日本\tx", "5"], vec!["fail", "Deploy"], vec!["live", &"long ".repeat(100)]] {
            let m = args(&line).unwrap();
            let bytes = encode(&m);
            assert!(bytes.len() <= MAX_BYTES);
            assert_eq!(decode(bytes.as_bytes()), Some(m));
        }
        assert!(decode(b"live\t0\t1").is_none() && decode(&[0xff, 0xfe]).is_none() && decode(b"run\t0\t1\tcalc").is_none());
    }
}
