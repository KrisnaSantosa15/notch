//! State and input: hover, clicks, file drags, typing, timers, lyrics, and reminders.

use crate::*;
use std::mem::discriminant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const SHELF_VISIBLE: usize = 5;
const TASKS_VISIBLE: usize = 3;
const CLIPS_VISIBLE: usize = 3;
const MAX_CLIPS: usize = 30;
/// Seconds a cover takes to turn over.
pub(crate) const FLIP: f32 = 0.5;

impl App {
    fn current_live(&self) -> Live {
        if let Some(hud) = self.hud {
            Live::Hud(hud)
        } else if self.alert {
            Live::Alert
        } else if self.reminder.is_some() {
            Live::Reminder
        } else if self.download.is_some() {
            Live::Download
        } else if self.activity.as_ref().is_some_and(|a| a.loud()) {
            Live::Activity
        } else if self.meeting_urgent() {
            Live::Meeting
        } else if self.welcome_tour {
            Live::Welcome
        } else if self.activity.is_some() {
            Live::Activity
        } else if self.focus.running() {
            Live::Timer
        } else if self.lyric_text().is_some_and(|t| !t.is_empty()) && self.info.playing {
            Live::Lyric
        } else if self.info.has_session {
            Live::Media
        } else if self.meeting.is_some() {
            Live::Meeting
        } else {
            Live::Idle
        }
    }

    /// Just announced, or about to start: covers music. In between the music has the pill.
    fn meeting_urgent(&self) -> bool {
        self.meeting.as_ref().is_some_and(|(m, since)| since.elapsed().as_secs() < 15 || m.start - media::unix_now() <= 120.0)
    }

    /// The pill is taken by something with an end, so music (or the timer) moves to the bubble.
    fn busy(&self) -> bool {
        self.focus.running() || self.activity.is_some()
    }

    pub(crate) fn has_second(&self) -> bool {
        self.busy() && self.info.has_session || self.activity.is_some() && self.focus.running()
    }

    /// Lyric line currently being sung (if lyrics are enabled and found).
    pub(crate) fn lyric_text(&self) -> Option<&str> {
        let lyrics = lyrics_of(&self.lyrics).filter(|_| self.lyrics_on)?;
        Some(lyrics.lines.get(self.lyric_line?)?.1.as_str())
    }

    /// True when music is actively playing with synced lyrics enabled and available.
    pub(crate) fn has_active_lyrics(&self) -> bool {
        self.info.playing && self.lyrics_on && lyrics_of(&self.lyrics).is_some()
    }

    /// True when maximized-window Slim Dodge is active and lyrics are playing,
    /// rendering a compact 22dp lyric pill so lyrics stay readable while leaving
    /// browser tabs underneath clickable.
    pub(crate) fn is_compact_lyric(&self, live: Live) -> bool {
        !self.open
            && !self.hovering
            && self.slim
            && (live == Live::Lyric || (live == Live::Media && self.has_active_lyrics()))
    }

    fn live_width(&mut self, live: Live) -> f32 {
        match live {
            Live::Hud(Hud::Caps(_) | Hud::Layout(_)) => 280.0,
            Live::Hud(_) => 300.0,
            Live::Alert => 270.0,
            Live::Reminder => 380.0,
            Live::Download => 350.0,
            Live::Activity => 300.0,
            Live::Meeting if self.meeting.as_ref().is_some_and(|(m, _)| m.join.is_some()) => 390.0,
            Live::Meeting => 330.0,
            Live::Welcome => 340.0,
            Live::Timer => 236.0,
            Live::Media | Live::Lyric => {
                if self.hover_ready && !self.open && self.info.has_session {
                    330.0
                } else if live == Live::Lyric {
                    let text = self.lyric_text().unwrap_or("").to_string();
                    let s = self.scale;
                    let compact = self.is_compact_lyric(live);
                    let font_sz = if compact { 11.5 } else { 13.0 };
                    let pad = if compact { 90.0 } else { 108.0 };
                    let min_w = if compact { 210.0 } else { 236.0 };
                    let max_w = if compact { 440.0 } else { 470.0 };
                    let w = self.fonts.as_mut().map_or(0.0, |f| f.measure(&text, font_sz * s, true) / s);
                    (w + pad).clamp(min_w, max_w)
                } else if self.is_compact_lyric(live) {
                    210.0
                } else {
                    236.0
                }
            }
            Live::Idle => self.config.notch.closed_width,
        }
    }

    pub(crate) fn play_sound(&self, sound: system::Sound) {
        if self.config.behavior.sound_effects {
            system::play_sound(sound);
        }
    }

    /// Toggle notch between open and closed state (e.g. from hotkey or tray).
    pub(crate) fn toggle_open(&mut self) {
        self.open = !self.open;
        if self.open {
            // hovering stays false so the next mouse move arms WM_MOUSELEAVE and the notch can auto-close
            self.go_to_live_tab();
        } else {
            self.pinned = false;
            self.hovering = false;
            self.hover_ready = false;
            self.hover = None;
            self.press = None;
            self.stop_editing();
        }
        self.retarget();
    }

    /// Opening from an alert lands on the tab it is about.
    fn go_to_live_tab(&mut self) {
        if self.alert && self.config.tabs.focus {
            self.tab = Tab::Focus;
        }
        if (self.reminder.is_some() || self.live == Live::Meeting) && self.config.tabs.tasks {
            self.tab = Tab::Tasks;
        }
        self.alert = false;
        self.reminder = None;
    }

    pub(crate) fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
        self.play_sound(system::Sound::Pop);
        if self.pinned && !self.open {
            self.open = true;
            self.retarget();
        } else {
            self.redraw();
        }
    }

    pub(crate) fn on_escape(&mut self) {
        if self.editing {
            self.draft.clear();
            self.stop_editing();
            return;
        }
        if self.open {
            self.open = false;
            self.pinned = false;
            self.hovering = false;
            self.hover_ready = false;
            self.hover = None;
            self.press = None;
            self.retarget();
        }
    }

    pub(crate) fn show_welcome(&mut self) {
        self.welcome_tour = true;
        self.welcome_since = Instant::now();
        self.open = false;
        self.pinned = false;
        self.hovering = false;
        self.hover_ready = false;
        self.play_sound(system::Sound::Chime);
        self.update_live_timer();
        self.retarget();
        self.redraw();
    }

    pub(crate) fn is_slim(&self, live: Live) -> bool {
        !self.open
            && !self.hovering
            && self.slim
            && !self.has_active_lyrics()
            && !(live == Live::Activity && self.activity.as_ref().is_some_and(|a| a.loud()))
            && !(live == Live::Meeting && self.meeting_urgent())
            && !matches!(
                live,
                Live::Hud(_) | Live::Alert | Live::Reminder | Live::Download | Live::Welcome | Live::Lyric
            )
    }

    /// Recalculate notch target dimensions and start its animation.
    pub(crate) fn retarget(&mut self) {
        let live = self.current_live();
        if discriminant(&live) != discriminant(&self.live) {
            self.live_since = Instant::now(); // new content fades in
        }
        self.live = live;
        let (w, h, r) = if self.open {
            (self.config.notch.open_width, self.config.notch.open_height, self.config.notch.open_radius)
        } else if self.is_slim(live) {
            (104.0, 5.0, 2.5)
        } else if self.is_compact_lyric(live) {
            (self.live_width(live), 22.0, 9.5)
        } else {
            (self.live_width(live), self.config.notch.closed_height, self.config.notch.corner_radius)
        };
        // the pill swells a little under the cursor, before it decides to open
        let lift = self.hovering && !self.open;
        let (w, h) = if lift { (w + 8.0, h + 2.0) } else { (w, h) };
        let split = !self.open && h > 26.0 && self.has_second();
        self.bubble.to = if split { liquid::BUBBLE_TRAVEL } else { 0.0 };
        self.w.to = w;
        self.h.to = h;
        self.r.to = r;
        self.start_animation();
        self.update_live_timer();
        if self.open != self.esc_hotkey {
            self.esc_hotkey = self.open;
            unsafe {
                if self.open {
                    let _ = RegisterHotKey(self.hwnd, HOTKEY_ESC, MOD_NOREPEAT, VK_ESCAPE.0 as u32);
                } else {
                    let _ = UnregisterHotKey(self.hwnd, HOTKEY_ESC);
                }
            }
        }
    }

    pub(crate) fn start_animation(&mut self) {
        if !self.animating {
            self.animating = true;
            self.last_frame = Instant::now();
            frames::run(true);
        }
    }

    /// Sparks spill out from under the notch.
    pub(crate) fn celebrate(&mut self, n: usize) {
        if self.calm || self.hidden {
            return;
        }
        let half = self.w.x / 2.0;
        let cx = self.pw as f32 / self.scale / 2.0;
        let seed = (media::unix_now() * 1e6) as u64;
        self.sparks.extend(liquid::burst(n, cx - half, cx + half, self.h.x, self.accent(), seed));
        self.start_animation();
    }

    /// Small outward pulse, indicating updated content.
    fn bump(&mut self) {
        if !self.open {
            self.w.v += 60.0;
            self.retarget();
        }
    }

    /// Equalizer and power HUD animations only run while visible in the closed notch.
    fn update_live_timer(&mut self) {
        let power_hud = matches!(self.live, Live::Hud(Hud::Power(_, _)));
        let music = self.open && self.tab == Tab::Music && self.info.playing && !self.hidden;
        let spinning = self.live == Live::Activity
            && !self.calm
            && !self.is_slim(self.live)
            && self.activity.as_ref().is_some_and(|a| a.running() && a.progress.is_none());
        let want = music
            || !self.open
            && !self.hidden
            && (self.welcome_tour
                || power_hud
                || spinning
                || ((matches!(self.live, Live::Media | Live::Lyric)
                    || (self.busy() && self.info.has_session))
                    && self.info.playing));
        // slim and compact bars have no equalizer worth listening for
        audio::listen(
            self.config.behavior.audio_reactive
                && self.info.playing
                && (music || want && (matches!(self.live, Live::Media | Live::Lyric) || self.busy())),
        );
        // the open panel is 15 times larger and its light moves slowly: fewer frames will do
        let pace = if music { 50 } else { 33 } * want as u32;
        if pace != self.live_timer {
            self.live_timer = pace;
            unsafe {
                if want {
                    SetTimer(self.hwnd, TIMER_LIVE, pace, None);
                } else {
                    let _ = KillTimer(self.hwnd, TIMER_LIVE);
                }
            }
        }
    }

    pub(crate) fn content_alpha(&self) -> f32 {
        (self.live_since.elapsed().as_secs_f32() / 0.22).min(1.0)
    }

    pub(crate) fn line_alpha(&self) -> f32 {
        (self.line_since.elapsed().as_secs_f32() / 0.22).min(1.0)
    }

    /// Motion that outlives the springs: drag-in ripples, the ringing reminder bell, the task bell popping in.
    fn still_moving(&self) -> bool {
        let ringing = self.live == Live::Reminder && self.live_since.elapsed().as_secs_f32() < 1.2;
        let popping = self.draft_time_since.is_some_and(|t| t.elapsed().as_secs_f32() < 0.35);
        let landing = self.live == Live::Activity
            && self.activity.as_ref().is_some_and(|a| !a.running() && a.since.elapsed().as_secs_f32() < 0.4);
        self.drag_in || ringing || popping || landing || !self.sparks.is_empty() || self.flip.is_some() || (self.live == Live::Lyric && self.line_alpha() < 1.0)
    }

    /// A last frame can still be queued after the motion ends; ignore it.
    pub(crate) fn on_frame(&mut self) {
        if self.animating {
            self.animate();
        }
    }

    fn animate(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        // Snappy, solid Apple-grade spring: high stiffness, critically damped (zero jelly wobbling)
        let zeta = if self.open { 0.88 } else { 0.94 };
        let steps = (dt * 240.0).ceil().max(1.0);
        for _ in 0..steps as u32 {
            for s in [&mut self.w, &mut self.h, &mut self.r] {
                s.step(dt / steps, zeta);
            }
            self.scroll.step(dt / steps, 0.92);
            self.bubble.step(dt / steps, 0.72);
        }
        liquid::step(&mut self.sparks, dt);
        if self.flip.as_ref().is_some_and(|(_, since)| since.elapsed().as_secs_f32() > FLIP) {
            self.flip = None;
        }
        let springs = [self.w, self.h, self.r, self.scroll, self.bubble];
        if springs.iter().all(Spring::done) && self.content_alpha() >= 1.0 && !self.still_moving() {
            for s in [&mut self.w, &mut self.h, &mut self.r, &mut self.scroll, &mut self.bubble] {
                s.snap();
            }
            self.animating = false;
            frames::run(false);
        }
        self.render();
    }

    fn hit_rect(&self, x: f32, y: f32) -> Option<(Action, sk::Rect)> {
        self.hits
            .iter()
            .find(|(_, r)| x >= r.left() && x <= r.right() && y >= r.top() && y <= r.bottom())
            .copied()
    }

    // ---- Mouse ---------------------------------------------------------------------------

    /// Returns the list of files if the user starts dragging a Shelf item out.
    pub(crate) fn on_mouse_move(&mut self, x: f32, y: f32, left_down: bool) -> Option<Vec<String>> {
        let (x, y) = (x / self.scale, y / self.scale);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLOSE);
        }
        if !self.hovering {
            self.hovering = true;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            if !self.open {
                self.retarget();
            }
            if !self.open && self.config.behavior.hover_to_open {
                let delay = self.config.behavior.hover_delay_ms;
                if delay == 0 {
                    self.open_on_hover();
                } else {
                    unsafe {
                        SetTimer(self.hwnd, TIMER_HOVER, delay, None);
                    }
                }
            }
        }

        if let (true, Some((Action::ShelfItem(i), px, py))) = (left_down, self.press) {
            if (x - px).hypot(y - py) > 5.0 {
                self.press = None;
                return self.shelf.get(i).map(|item| vec![item.path.clone()]);
            }
        }

        if let (true, Some((Action::DownloadOpen, px, py))) = (left_down, self.press) {
            if (x - px).hypot(y - py) > 5.0 {
                self.press = None;
                return self.download.take().map(|(path, _)| vec![path]);
            }
        }

        let moved = self.mouse_pos.is_none_or(|(px, py)| (px - x).hypot(py - y) > 3.0);
        if moved {
            self.mouse_pos = Some((x, y));
            self.last_active = Instant::now();
            if self.open || self.live == Live::Idle {
                self.redraw();
            }
        }

        let hover = self.hit_rect(x, y).map(|(a, _)| a);
        if hover != self.hover {
            self.hover = hover;
            self.redraw();
        }
        None
    }

    fn open_on_hover(&mut self) {
        // these pills have buttons of their own; a click beside them opens the notch
        let has_buttons = matches!(self.live, Live::Download | Live::Reminder | Live::Meeting);
        if !self.hovering || self.open || !self.config.behavior.hover_to_open || has_buttons {
            return;
        }
        self.hover_ready = true;
        if self.welcome_tour {
            self.welcome_tour = false;
            self.welcomed = true;
            self.save();
        }
        if self.info.has_session {
            self.retarget();
        } else {
            self.open = true;
            self.go_to_live_tab();
            self.retarget();
        }
    }

    pub(crate) fn on_mouse_leave(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HOVER);
        }
        self.hovering = false;
        self.hover_ready = false;
        self.mouse_pos = None;
        self.hover = None;
        self.press = None;
        if !self.open {
            self.retarget();
        }
        if !self.pinned {
            // small delay so the notch doesn't flicker when the mouse grazes the edge
            unsafe { SetTimer(self.hwnd, TIMER_CLOSE, self.config.behavior.auto_close_delay_ms, None) };
        }
        self.redraw();
    }

    pub(crate) fn on_press(&mut self, x: f32, y: f32) {
        let (x, y) = (x / self.scale, y / self.scale);
        self.press = self.hit_rect(x, y).map(|(a, _)| (a, x, y));
    }

    pub(crate) fn on_middle_click(&mut self) {
        if !self.open && self.info.has_session {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_HOVER);
            }
            self.play_sound(system::Sound::Pop);
            self.media.send(media::Cmd::Toggle);
            self.info.playing = !self.info.playing;
            self.update_live_timer();
            self.redraw();
        }
    }

    pub(crate) fn on_click(&mut self, x: f32, y: f32) {
        if self.welcome_tour {
            self.welcome_tour = false;
            self.welcomed = true;
            self.save();
        }
        let (x, y) = (x / self.scale, y / self.scale);
        let pressed = self.press.take();
        let Some((action, rect)) = self.hit_rect(x, y) else {
            if !self.open {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_HOVER);
                }
                self.open = true;
                self.hovering = true;
                self.hover_ready = true;
                self.go_to_live_tab();
                self.retarget();
            }
            self.stop_editing();
            return;
        };
        if pressed.map(|p| p.0) != Some(action) {
            return; // button was pressed in one spot and released in another
        }
        if !matches!(action, Action::TaskInput | Action::TaskSubmit) {
            self.stop_editing();
        }
        match action {
            Action::Tab(tab) => {
                self.play_sound(system::Sound::Pop);
                if tab == Tab::Settings && self.open && self.tab == Tab::Settings {
                    self.tab = self.first_enabled_tab();
                } else {
                    self.tab = tab;
                }
                if !self.open {
                    self.open = true;
                    self.hovering = true;
                    self.hover_ready = true;
                }
                self.save();
            }
            Action::Prev => self.media.send(media::Cmd::Prev),
            Action::Next => self.media.send(media::Cmd::Next),
            Action::Toggle => {
                self.play_sound(system::Sound::Pop);
                self.media.send(media::Cmd::Toggle);
                self.info.playing = !self.info.playing; // update immediately, corrected by media thread
            }
            Action::LyricsToggle => {
                self.play_sound(system::Sound::Pop);
                self.lyrics_on = !self.lyrics_on;
                self.media.set_lyrics(self.lyrics_on);
                self.lyric_layout = None;
                self.save();
            }
            Action::SeekBar => {
                let frac = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
                self.seek(frac * self.info.duration);
            }
            Action::SeekLine(i) => {
                if let Some(t) = lyrics_of(&self.lyrics).and_then(|l| l.lines.get(i)).map(|l| l.0) {
                    self.seek(t);
                }
            }
            Action::FocusToggle => {
                self.play_sound(system::Sound::Pop);
                self.focus.toggle();
            }
            Action::FocusReset => {
                self.play_sound(system::Sound::Pop);
                self.focus.reset();
            }
            Action::Preset(m) => {
                self.play_sound(system::Sound::Pop);
                self.focus = Focus::new(m);
                self.save();
            }
            Action::DownloadOpen => {
                if let Some((path, _)) = self.download.take() {
                    if downloads::runs_code(&path) {
                        shelf::reveal(&path);
                    } else {
                        shelf::open(&path);
                    }
                }
            }
            Action::DownloadShelf => {
                if let Some((path, _)) = self.download.take() {
                    self.on_drop(vec![path]);
                }
            }
            Action::MeetingJoin | Action::MeetingDismiss => {
                if let Some((m, _)) = self.meeting.take() {
                    if let (Action::MeetingJoin, Some(link)) = (action, &m.join) {
                        shelf::open(link);
                    }
                    self.play_sound(system::Sound::Pop);
                    self.meetings_seen.push((m.uid, m.start));
                }
            }
            Action::NextMeetingJoin => {
                if let Some(m) = self.meetings.first() {
                    if let Some(link) = &m.join {
                        shelf::open(link);
                    }
                    self.meetings_seen.push((m.uid.clone(), m.start));
                    self.sync_meeting();
                }
            }
            Action::ReminderDone | Action::ReminderSnooze => {
                let task = self.reminder.take().and_then(|(text, label)| {
                    self.tasks.iter_mut().find(|t| !t.done && t.text == text && t.label == label)
                });
                if let Some(task) = task {
                    if action == Action::ReminderSnooze {
                        task.snooze();
                        self.play_sound(system::Sound::Pop);
                    } else {
                        task.done = task.repeat == 0; // a repeating one already waits for its next day
                        self.happy_until = Some(Instant::now() + Duration::from_millis(2500));
                        self.play_sound(system::Sound::Chime);
                        self.celebrate(40);
                    }
                    self.save();
                }
            }
            Action::ShelfItem(i) => {
                if let Some(item) = self.shelf.get(i) {
                    shelf::open(&item.path);
                }
            }
            Action::ShelfRemove(i) => {
                if i < self.shelf.len() {
                    self.play_sound(system::Sound::Pop);
                    self.shelf.remove(i);
                    self.clamp_scroll();
                    self.save();
                }
            }
            Action::ShelfClear => {
                self.play_sound(system::Sound::Pop);
                self.shelf.clear();
                self.shelf_scroll = 0;
                self.save();
            }
            Action::TaskToggle(i) => {
                let mut toggled = None;
                if let Some(t) = self.tasks.get_mut(i) {
                    if t.repeat != 0 {
                        t.advance(); // done for this time: on to the next one
                        toggled = Some(true);
                    } else {
                        t.done = !t.done;
                        toggled = Some(t.done);
                    }
                }
                if let Some(done) = toggled {
                    if done {
                        self.happy_until = Some(Instant::now() + Duration::from_millis(2500));
                        self.celebrate(24);
                    }
                    self.save();
                    self.play_sound(if done {
                        system::Sound::Chime
                    } else {
                        system::Sound::Pop
                    });
                }
            }
            Action::TaskRemove(i) => {
                if i < self.tasks.len() {
                    self.play_sound(system::Sound::Pop);
                    self.tasks.remove(i);
                    self.clamp_scroll();
                    self.save();
                }
            }
            Action::TaskInput => self.start_editing(),
            Action::TaskSubmit => self.on_char(0x0D),
            Action::ClipCopy(i) => {
                if let Some(text) = self.clips.get(i).cloned() {
                    if system::set_clipboard_text(self.hwnd, &text) {
                        self.play_sound(system::Sound::Pop);
                        self.clip_copied = Some((0, Instant::now()));
                    }
                }
            }
            Action::ClipRemove(i) => {
                if i < self.clips.len() {
                    self.play_sound(system::Sound::Pop);
                    self.clips.remove(i);
                    self.clamp_scroll();
                }
            }
            Action::ClipClear => {
                self.play_sound(system::Sound::Pop);
                self.clips.clear();
                self.clip_scroll = 0;
            }
            Action::OpenUpdate => {
                if let Some(info) = update::UPDATE_AVAILABLE.read().ok().and_then(|u| u.clone()) {
                    shelf::open(&info.url);
                }
            }
            Action::TogglePin => self.toggle_pin(),
            Action::SettingsAccent(i) => {
                match i {
                    0 => self.config.theme.accent_mode = "album_art".to_string(),
                    1 => {
                        self.config.theme.accent_mode = "custom".to_string();
                        self.config.theme.custom_accent = "#3B82F6".to_string();
                    }
                    2 => {
                        self.config.theme.accent_mode = "custom".to_string();
                        self.config.theme.custom_accent = "#10B981".to_string();
                    }
                    3 => {
                        self.config.theme.accent_mode = "custom".to_string();
                        self.config.theme.custom_accent = "#8B5CF6".to_string();
                    }
                    4 => {
                        self.config.theme.accent_mode = "custom".to_string();
                        self.config.theme.custom_accent = "#F97316".to_string();
                    }
                    _ => {
                        self.config.theme.accent_mode = "custom".to_string();
                        self.config.theme.custom_accent = "#EF4444".to_string();
                    }
                }
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsToggleSound => {
                self.config.behavior.sound_effects = !self.config.behavior.sound_effects;
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsToggleFullscreen => {
                self.config.behavior.auto_hide_fullscreen = !self.config.behavior.auto_hide_fullscreen;
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsToggleSlim => {
                self.config.behavior.auto_slim_maximized = !self.config.behavior.auto_slim_maximized;
                self.slim = self.config.behavior.auto_slim_maximized
                    && system::maximized_on_monitor(self.hwnd, self.backdrop);
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.retarget();
                self.redraw();
            }
            Action::SettingsToggleHover => {
                self.config.behavior.hover_to_open = !self.config.behavior.hover_to_open;
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsToggleAutostart => {
                let on = system::autostart();
                system::set_autostart(!on);
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsPage => {
                self.more_settings = !self.more_settings;
                self.play_sound(system::Sound::Pop);
            }
            Action::SettingsToggleDownloads | Action::SettingsToggleReactive | Action::SettingsToggleActivities => {
                let b = &mut self.config.behavior;
                let option = match action {
                    Action::SettingsToggleDownloads => &mut b.download_pill,
                    Action::SettingsToggleReactive => &mut b.audio_reactive,
                    _ => &mut b.live_activities,
                };
                *option = !*option;
                self.config.save();
                self.sync_sources();
                self.play_sound(system::Sound::Pop);
            }
            Action::SettingsToggleCalendar => {
                let c = &mut self.config.calendar;
                if !c.active().is_empty() {
                    c.enabled = false;
                } else {
                    // a freshly copied link wins over the remembered one
                    if let Some(link) = system::clipboard_text(self.hwnd).filter(|t| calendar::looks_like_calendar(t)) {
                        c.url = link.trim().to_string();
                    }
                    c.enabled = true;
                }
                self.config.save();
                self.sync_sources();
                self.play_sound(system::Sound::Pop);
            }
            Action::SettingsCyclePosition => {
                self.config.notch.cycle_position();
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.pos = self.compute_window_pos();
                self.redraw();
            }
            Action::SettingsCycleMonitor => {
                self.config.notch.cycle_monitor();
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.pos = self.compute_window_pos();
                self.redraw();
            }
            Action::SettingsToggleTab(i) => {
                match i {
                    0 => self.config.tabs.media = !self.config.tabs.media,
                    1 => self.config.tabs.focus = !self.config.tabs.focus,
                    2 => self.config.tabs.shelf = !self.config.tabs.shelf,
                    3 => self.config.tabs.tasks = !self.config.tabs.tasks,
                    _ => {
                        self.config.tabs.clipboard = !self.config.tabs.clipboard;
                        self.sync_clipboard_listener();
                    }
                }
                self.config.save();
                self.play_sound(system::Sound::Pop);
                self.redraw();
            }
            Action::SettingsResetDefaults => {
                // the calendar link is not a preference, and hard to get back
                let calendar = std::mem::take(&mut self.config.calendar);
                self.config = config::Config { calendar, ..Default::default() };
                self.config.save();
                self.sync_sources();
                self.sync_clipboard_listener();
                self.play_sound(system::Sound::Pop);
                self.relayout();
                self.retarget();
                self.start_animation();
                self.redraw();
            }
            Action::SettingsOpenConfig => {
                if let Some(path) = config::path() {
                    shelf::open(&path.to_string_lossy());
                }
                self.play_sound(system::Sound::Pop);
            }
            Action::SettingsOpenWidgets => {
                if let Some(dir) = widgets::ensure_dir_and_sample() {
                    shelf::open(&dir.to_string_lossy());
                }
                self.play_sound(system::Sound::Pop);
            }
        }
        self.sync_lyric();
        self.retarget();
    }

    fn seek(&mut self, t: f64) {
        self.media.send(media::Cmd::Seek(t));
        // update immediately; media thread will correct if the player rejects it
        self.info.position = t;
        self.info.position_at = media::unix_now();
    }

    pub(crate) fn on_wheel(&mut self, delta: i16) {
        let step = if delta > 0 { -1 } else { 1 };
        if self.open && matches!(self.tab, Tab::Shelf | Tab::Tasks | Tab::Clipboard) {
            match self.tab {
                Tab::Shelf => self.shelf_scroll = self.shelf_scroll.saturating_add_signed(step),
                Tab::Tasks => self.task_scroll = self.task_scroll.saturating_add_signed(step),
                Tab::Clipboard => self.clip_scroll = self.clip_scroll.saturating_add_signed(step),
                _ => {}
            }
            self.clamp_scroll();
            self.redraw();
            return;
        }

        // Shift + Wheel scrubs currently playing media (±5s)
        let is_shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        if is_shift && self.info.has_session && self.info.duration > 0.0 {
            let scrub = if delta > 0 { 5.0 } else { -5.0 };
            let target = (self.info.position + scrub).clamp(0.0, self.info.duration);
            self.seek(target);
            self.play_sound(system::Sound::Tick);
            return;
        }

        // Wheel over notch adjusts master volume with haptic feedback
        if let Some((level, muted)) = system::nudge_volume(delta as f32 / 120.0 * 0.04) {
            self.play_sound(system::Sound::Tick);
            self.show_hud(Hud::Volume(level, muted));
            self.redraw();
        }
    }

    fn clamp_scroll(&mut self) {
        self.shelf_scroll = self.shelf_scroll.min(self.shelf.len().saturating_sub(SHELF_VISIBLE));
        self.task_scroll = self.task_scroll.min(self.tasks.len().saturating_sub(self.tasks_visible()));
        self.clip_scroll = self.clip_scroll.min(self.clips.len().saturating_sub(CLIPS_VISIBLE));
    }

    /// The next meeting takes one of the rows in the Tasks tab.
    pub(crate) fn tasks_visible(&self) -> usize {
        TASKS_VISIBLE - usize::from(!self.meetings.is_empty())
    }

    /// Starts and stops everything that listens outside the notch, to match the settings.
    pub(crate) fn sync_sources(&mut self) {
        if self.config.behavior.download_pill {
            downloads::start(self.hwnd.0 as isize, WM_APP_DOWNLOAD);
        } else {
            downloads::stop();
            self.download = None;
        }
        if !self.config.behavior.live_activities {
            self.activity = None;
        }
        // an empty link must not wipe the meeting of NOTCH_DEMO
        if !(self.config.calendar.active().is_empty() && calendar::status() == calendar::Status::Off) {
            calendar::follow(self.config.calendar.active());
            self.on_calendar();
        }
        self.update_live_timer();
    }

    pub(crate) fn sync_clipboard_listener(&mut self) {
        if self.config.tabs.clipboard != self.clip_listening {
            self.clip_listening = self.config.tabs.clipboard;
            system::set_clipboard_listener(self.hwnd, self.clip_listening);
            if self.clip_listening {
                self.on_clipboard_update();
            }
        }
    }

    pub(crate) fn on_clipboard_update(&mut self) {
        if !self.config.tabs.clipboard {
            return;
        }
        let Some(text) = system::clipboard_text(self.hwnd) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        self.clips.retain(|c| c != &text);
        self.clips.insert(0, text);
        self.clips.truncate(MAX_CLIPS);
        self.clamp_scroll();
        if self.open && self.tab == Tab::Clipboard {
            self.redraw();
        }
    }

    // ---- Shelf: drag and drop in / out ---------------------------------------------------

    pub(crate) fn on_drag_enter(&mut self) {
        self.drag_in = true;
        self.open = true;
        if self.config.tabs.shelf {
            self.tab = Tab::Shelf;
        }
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CLOSE);
        }
        self.play_sound(system::Sound::Pop);
        self.retarget();
        self.start_animation();
    }

    pub(crate) fn on_drag_leave(&mut self) {
        self.drag_in = false;
        self.schedule_close(260);
        self.redraw();
    }

    pub(crate) fn on_drop(&mut self, paths: Vec<String>) {
        self.drag_in = false;
        let px = (48.0 * self.scale) as u32;
        for path in paths {
            if !self.shelf.iter().any(|i| i.path == path) {
                self.shelf.push(shelf::Item::new(path, px, self.hwnd, WM_APP_THUMB));
            }
        }
        self.shelf_scroll = self.shelf.len().saturating_sub(SHELF_VISIBLE);
        self.play_sound(system::Sound::Drop);
        self.save();
        self.schedule_close(1400); // let the result stay visible for a moment
        self.retarget();
    }

    pub(crate) fn on_thumb_ready(&mut self) {
        let mut updated = false;
        for (path, pixmap) in shelf::take_ready_thumbs() {
            if let Some(item) = self.shelf.iter_mut().find(|i| i.path == path) {
                item.thumb = Some(pixmap);
                updated = true;
            }
        }
        if updated && self.open && self.tab == Tab::Shelf {
            self.redraw();
        }
    }

    pub(crate) fn after_drag_out(&mut self) {
        // files that were moved (not copied) no longer exist at their original path
        self.shelf.retain(|i| std::path::Path::new(&i.path).exists());
        self.clamp_scroll();
        self.save();
        self.hovering = false;
        self.hover_ready = false;
        self.schedule_close(400);
        self.redraw();
    }

    fn schedule_close(&self, ms: u32) {
        if !self.hovering && !self.pinned {
            unsafe { SetTimer(self.hwnd, TIMER_CLOSE, ms.max(self.config.behavior.auto_close_delay_ms), None) };
        }
    }

    // ---- Typing new tasks ----------------------------------------------------------------

    fn start_editing(&mut self) {
        self.editing = true;
        self.caret = true;
        unsafe {
            // the notch is normally never active; take keyboard focus specifically for typing
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
            SetTimer(self.hwnd, TIMER_CARET, 530, None);
        }
    }

    pub(crate) fn stop_editing(&mut self) {
        if !self.editing {
            return;
        }
        self.editing = false;
        self.surrogate = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CARET);
        }
        self.schedule_close(260);
        self.redraw();
    }

    pub(crate) fn on_char(&mut self, c: u32) {
        if !self.editing {
            return;
        }
        if (0xD800..=0xDBFF).contains(&c) {
            self.surrogate = Some(c as u16);
            return;
        }
        let prev_surrogate = self.surrogate.take();
        match c {
            0x08 => {
                self.draft.pop();
            }
            0x0D => {
                if let Some(task) = tasks::Task::parse(&self.draft) {
                    self.tasks.push(task);
                    self.draft.clear();
                    self.task_scroll = self.tasks.len().saturating_sub(self.tasks_visible());
                    self.save();
                }
            }
            0x1B => {
                self.draft.clear();
                self.stop_editing();
                return;
            }
            0x16 => {
                if let Some(text) = system::clipboard_text(self.hwnd) {
                    self.draft += text.lines().next().unwrap_or("");
                }
            }
            0xDC00..=0xDFFF => {
                if let Some(hi) = prev_surrogate {
                    if let Some(Ok(ch)) = char::decode_utf16([hi, c as u16]).next() {
                        self.draft.push(ch);
                    }
                }
            }
            c if c >= 0x20 && c != 0x7F => {
                if let Some(ch) = char::from_u32(c) {
                    self.draft.push(ch);
                }
            }
            _ => {}
        }
        self.draft = self.draft.chars().take(120).collect();
        let has_time = tasks::Task::parse(&self.draft).is_some_and(|t| t.due.is_some());
        if has_time != self.draft_time_since.is_some() {
            self.draft_time_since = has_time.then(Instant::now);
            if has_time {
                self.start_animation();
            }
        }
        self.caret = true;
        unsafe { SetTimer(self.hwnd, TIMER_CARET, 530, None) };
        self.redraw();
    }

    // ---- Downloads -----------------------------------------------------------------------

    pub(crate) fn on_download(&mut self) {
        // several at once: the latest one is the one being waited for
        if let Some(path) = downloads::take().pop() {
            self.show_download(path.to_string_lossy().into_owned());
        }
    }

    pub(crate) fn show_download(&mut self, path: String) {
        self.download = Some((path, Instant::now()));
        self.live_since = Instant::now();
        self.play_sound(system::Sound::Drop);
        self.bump();
        self.retarget();
    }

    // ---- Live activities -----------------------------------------------------------------

    pub(crate) fn on_activity(&mut self, m: activity::Message) {
        if !self.config.behavior.live_activities {
            return;
        }
        let now = Instant::now();
        let known = self.activity.as_ref().filter(|a| a.title == m.title);
        if known.is_some_and(|a| m.sent < a.sent) {
            return; // overtaken by a newer message
        }
        let started = known.filter(|a| a.running()).map_or(now, |a| a.started);
        let running = m.state == activity::State::Running;
        if let Some(a) = self.activity.as_mut().filter(|a| a.title == m.title && a.running() && running) {
            (a.progress, a.updated, a.sent) = (m.progress, now, m.sent);
            self.update_live_timer();
            self.redraw();
            return;
        }
        self.activity = Some(activity::Activity {
            title: m.title,
            state: m.state,
            progress: m.progress,
            started,
            since: now,
            updated: now,
            sent: m.sent,
        });
        self.live_since = now;
        match m.state {
            activity::State::Running => {}
            activity::State::Done => {
                self.happy_until = Some(now + Duration::from_secs(9));
                self.play_sound(system::Sound::Chime);
                self.celebrate(60);
            }
            activity::State::Failed => self.play_sound(system::Sound::Drop),
        }
        self.bump();
        self.retarget();
    }

    // ---- Meetings ------------------------------------------------------------------------

    pub(crate) fn on_calendar(&mut self) {
        self.meetings = calendar::meetings();
        self.sync_meeting();
        self.clamp_scroll();
        self.redraw();
    }

    /// Counts down the first meeting that starts within ten minutes, until five minutes into it.
    pub(crate) fn sync_meeting(&mut self) {
        let now = media::unix_now();
        self.meetings.retain(|m| m.end.max(m.start + 60.0) > now);
        let seen = &self.meetings_seen;
        let next = self.meetings.iter().find(|m| {
            m.start - now <= 600.0 && now < m.start + 300.0 && !seen.iter().any(|(uid, start)| *uid == m.uid && *start == m.start)
        });
        let same = match (next, &self.meeting) {
            (Some(a), Some((b, _))) => a.uid == b.uid && a.start == b.start,
            (None, None) => true,
            _ => false,
        };
        if same {
            // the title or the link may have been edited meanwhile
            if let (Some(next), Some((m, _))) = (next, self.meeting.as_mut()) {
                *m = next.clone();
            }
            return;
        }
        self.meeting = next.map(|m| (m.clone(), Instant::now()));
        if self.meeting.is_some() {
            self.play_sound(system::Sound::Chime);
            self.bump();
        }
        self.retarget();
    }

    // ---- HUD, power, timers --------------------------------------------------------------

    fn show_hud(&mut self, hud: Hud) {
        let fresh = self.hud.is_none();
        self.hud = Some(hud);
        unsafe { SetTimer(self.hwnd, TIMER_HUD, 1800, None) };
        if fresh {
            self.bump();
        }
        self.retarget();
    }

    pub(crate) fn on_power(&mut self) {
        let now = system::battery();
        if let (Some((was_ac, was_pct)), Some((ac, pct))) = (self.battery, now) {
            let low_crossed = !ac && ((was_pct > 20 && pct <= 20) || (was_pct > 10 && pct <= 10));
            if was_ac != ac || low_crossed {
                if ac || low_crossed {
                    self.play_sound(system::Sound::Chime);
                }
                self.show_hud(Hud::Power(ac, pct));
            }
        }
        self.battery = now;
    }

    pub(crate) fn on_timer(&mut self, id: usize) {
        match id {
            TIMER_LIVE => self.redraw(),
            TIMER_TICK => self.on_tick(),
            TIMER_CARET => {
                self.caret = !self.caret;
                self.redraw();
            }
            TIMER_LYRIC => self.sync_lyric(),
            _ => {
                unsafe {
                    let _ = KillTimer(self.hwnd, id);
                }
                match id {
                    TIMER_CLOSE if self.editing || self.drag_in || self.pinned => return,
                    TIMER_CLOSE => {
                        self.open = false;
                        self.hover_ready = false;
                        self.hover = None;
                    }
                    TIMER_HUD => {
                        self.hud = None;
                        self.redraw();
                    }
                    // don't take the buttons away from under the cursor
                    TIMER_ALERT if self.reminder.is_some() && self.hovering => {
                        unsafe { SetTimer(self.hwnd, TIMER_ALERT, 2000, None) };
                        return;
                    }
                    TIMER_ALERT => {
                        self.alert = false;
                        self.reminder = None;
                    }
                    TIMER_BLINK => self.blink = false,
                    TIMER_VOLUME => {
                        if let Some((level, muted)) = system::volume() {
                            self.show_hud(Hud::Volume(level, muted));
                        }
                    }
                    TIMER_HOVER => {
                        self.open_on_hover();
                        return;
                    }
                    TIMER_CAPS => self.show_hud(Hud::Caps(system::caps_lock())),
                    _ => {}
                }
                self.retarget();
            }
        }
    }

    fn notify(&mut self) {
        unsafe {
            SetTimer(self.hwnd, TIMER_ALERT, 8000, None);
        }
        self.bump();
        self.retarget();
    }

    fn on_tick(&mut self) {
        self.tick += 1;
        let minute = unsafe { GetLocalTime() }.wMinute;
        let mut dirty = minute != self.minute;
        self.minute = minute;

        let caps = system::caps_lock();
        if self.tick > 1 && caps != self.caps {
            self.caps = caps;
            self.show_hud(Hud::Caps(caps));
            dirty = true;
        }

        if self.focus.running() {
            dirty = true;
            if self.focus.remaining() <= 0.0 {
                self.focus.reset();
                self.alert = !self.open;
                self.happy_until = Some(Instant::now() + Duration::from_millis(4000));
                self.play_sound(system::Sound::Chime);
                self.notify();
                self.celebrate(90);
            }
        }
        if self.happy_until.is_some_and(|t| Instant::now() >= t) {
            self.happy_until = None;
            dirty = true;
        }
        if self.clip_copied.is_some_and(|(_, t)| t.elapsed().as_secs_f32() >= 1.4) {
            self.clip_copied = None;
            dirty = true;
        }

        // the download pill waits while the cursor is on it
        if self.download.as_ref().is_some_and(|(_, since)| since.elapsed().as_secs() >= 7) && !self.hovering {
            self.download = None;
            self.retarget();
        }

        if self.activity.as_ref().is_some_and(|a| a.over()) {
            self.activity = None;
        }
        self.sync_meeting();
        // elapsed time and countdown move every second
        dirty |= !self.open && matches!(self.live, Live::Activity | Live::Meeting);

        // task reminder
        let now = media::unix_now();
        if let Some(task) = self.tasks.iter_mut().find(|t| !t.done && !t.notified && t.due.is_some_and(|d| d <= now)) {
            self.reminder = (!self.open).then(|| (task.text.clone(), task.label.clone()));
            if task.repeat != 0 {
                task.advance();
            } else {
                task.notified = true;
            }
            self.save();
            self.play_sound(system::Sound::Chime);
            self.notify();
            dirty = true;
        }

        if self.open && self.info.playing {
            dirty = true; // progress bar moves
        }
        if self.live == Live::Idle && self.tick.is_multiple_of(5) {
            self.blink = true;
            unsafe { SetTimer(self.hwnd, TIMER_BLINK, 140, None) };
            dirty = true;
        }
        if self.tick.is_multiple_of(30) {
            self.on_power();
        }

        // walks the camera/mic consent registry trees: every 3 s is plenty for an indicator
        if self.tick.is_multiple_of(3) {
            let privacy = system::privacy_status();
            if privacy != self.privacy {
                self.privacy = privacy;
                self.bump();
                dirty = true;
            }
        }

        // CPU/RAM are only shown in the open header
        if self.open && self.tick.is_multiple_of(2) {
            let stats = (system::cpu_usage(), system::ram_usage());
            if stats != self.stats {
                self.stats = stats;
                dirty = true;
            }
        }

        // keyboard layout changed within the same window (not from switching apps)
        let keyboard = system::keyboard_layout();
        if keyboard.0 == self.keyboard.0 && keyboard.1 != self.keyboard.1 && keyboard.1 != 0 {
            self.show_hud(Hud::Layout(keyboard.1));
        }
        self.keyboard = keyboard;

        // Follow active window or cursor monitor when configured
        if !self.open && !self.hovering {
            let new_pos = self.compute_window_pos();
            if new_pos.x != self.pos.x || new_pos.y != self.pos.y {
                self.pos = new_pos;
                dirty = true;
            }
        }

        // step aside during games, fullscreen video, or presentations
        let hide = if self.config.behavior.auto_hide_fullscreen {
            system::fullscreen(self.hwnd, self.backdrop)
        } else {
            false
        };
        let slim = !hide
            && self.config.behavior.auto_slim_maximized
            && system::maximized_on_monitor(self.hwnd, self.backdrop);
        if slim != self.slim {
            self.slim = slim;
            if !self.open {
                self.retarget();
            }
        }
        if hide != self.hidden {
            self.hidden = hide;
            if hide && self.open {
                self.open = false;
                self.pinned = false;
                self.hovering = false;
                self.hover_ready = false;
                self.retarget();
            }
            unsafe {
                let _ = ShowWindow(self.hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            self.blur_shape = None;
            system::set_blur_shape(self.backdrop, None); // reappears on the next render
            self.update_live_timer();
            dirty = true;
        }

        self.sync_lyric();
        if self.current_live() != self.live {
            self.retarget(); // something stopped being urgent
        }
        if dirty {
            self.redraw();
        }
    }

    pub(crate) fn on_media(&mut self) {
        let info = self.media.state.lock().unwrap().clone();
        let new_track = info.has_session && (info.title != self.info.title || !self.info.has_session);
        let same_art = match (&self.info.art, &info.art) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_art && info.art.is_some() && self.info.has_session && !self.calm {
            self.flip = Some((self.info.art.clone(), Instant::now()));
        }
        self.info = info;
        // lyrics column layout is recalculated automatically by view.rs if lyrics change
        self.lyrics = self.media.lyrics.lock().unwrap().clone();
        if new_track {
            self.lyric_line = None;
            self.bump();
        }
        self.sync_lyric();
        self.retarget();
    }

    /// How much of the current lyric line has been sung (0..1).
    pub(crate) fn sung(&self) -> f32 {
        let Some((lyrics, i)) = lyrics_of(&self.lyrics).zip(self.lyric_line) else { return 1.0 };
        let Some((start, text)) = lyrics.lines.get(i) else { return 1.0 };
        let gap = lyrics.lines.get(i + 1).map_or(6.0, |(next, _)| next - start);
        // lines are only timed at their start: assume a singing pace, but finish before the next one
        let pace = 0.7 + text.chars().count() as f64 * 0.095;
        let length = pace.min(gap * 0.92).max(0.3);
        ((self.info.position_now() + 0.1 - start) / length).clamp(0.0, 1.0) as f32
    }

    /// Match current lyric line with track position, then set a timer for the next line.
    /// This keeps lyrics synced without continuous repainting.
    pub(crate) fn sync_lyric(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_LYRIC);
        }
        let Some(lyrics) = lyrics_of(&self.lyrics).filter(|_| self.lyrics_on && self.info.has_session).cloned() else {
            if self.lyric_line.take().is_some() {
                self.retarget();
            }
            return;
        };
        let pos = self.info.position_now() + 0.2;
        let line = lyrics.index_at(pos);
        if line != self.lyric_line {
            self.lyric_line = line;
            self.line_since = Instant::now(); // new line fades in
            self.retarget();
        }
        if self.info.playing {
            let next = line.map_or(0, |i| i + 1);
            if let Some((t, _)) = lyrics.lines.get(next) {
                let ms = ((t - pos) * 1000.0).clamp(30.0, 60_000.0) as u32;
                unsafe { SetTimer(self.hwnd, TIMER_LYRIC, ms, None) };
            }
        }
    }

    fn save(&self) {
        let files: Vec<String> = self.shelf.iter().map(|i| i.path.clone()).collect();
        store::save(self.welcomed, self.tab.as_str(), self.lyrics_on, self.focus.minutes, &files, &self.tasks);
    }

    /// Redraw only when not animating (animation already draws every frame).
    pub(crate) fn redraw(&mut self) {
        if !self.animating && !self.hidden {
            self.render();
        }
    }

    pub(crate) fn compute_window_pos(&self) -> POINT {
        let margin = (12.0 * self.scale).round() as i32;
        let island_y = if self.config.notch.is_island() {
            (6.0 * self.scale).round() as i32
        } else {
            0
        };
        if let Some(mr) = system::target_monitor_rect(self.hwnd, &self.config.notch.monitor) {
            let mon_w = mr.right - mr.left;
            let x = match self.config.notch.position.to_ascii_lowercase().as_str() {
                "left" => mr.left + margin,
                "right" => mr.right - self.pw as i32 - margin,
                _ => mr.left + (mon_w - self.pw as i32) / 2,
            };
            POINT { x, y: mr.top + island_y }
        } else {
            let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let x = match self.config.notch.position.to_ascii_lowercase().as_str() {
                "left" => margin,
                "right" => screen_w - self.pw as i32 - margin,
                _ => (screen_w - self.pw as i32) / 2,
            };
            POINT { x, y: island_y }
        }
    }

    /// Calculate DPI scale, prepare bitmap, and position the window on the target monitor.
    pub(crate) fn relayout(&mut self) {
        unsafe {
            self.scale = GetDpiForWindow(self.hwnd) as f32 / 96.0;
            let canvas_w = (self.config.notch.open_width + 80.0).max(CANVAS_W);
            let canvas_h = (self.config.notch.open_height + 40.0).max(CANVAS_H);
            self.pw = (canvas_w * self.scale).ceil() as u32;
            self.ph = (canvas_h * self.scale).ceil() as u32;

            if !self.bmp.is_invalid() {
                SelectObject(self.mem_dc, self.old_bmp);
                let _ = DeleteObject(self.bmp);
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: self.pw as i32,
                    biHeight: -(self.ph as i32), // negative = top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            self.bmp = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .expect("CreateDIBSection failed");
            self.bits = bits as *mut u8;
            self.old_bmp = SelectObject(self.mem_dc, self.bmp);
        }
        self.pos = self.compute_window_pos();
        self.blur_shape = None;
        system::set_blur_shape(self.backdrop, None);
        self.lyric_layout = None;
        self.render();
    }

    /// Glass blur shape tracks the notch. Only sent to Windows when changed.
    pub(crate) fn update_blur(&mut self, x0: f32, x1: f32, h: f32, r: f32, open: f32) {
        let s = self.scale;
        // slightly smaller than the notch: smooth edges are drawn by the main window
        let shape = (open > 0.02 && !self.hidden).then(|| {
            let left = (x0 * s).round() as i32 + 1;
            let right = (x1 * s).round() as i32 - 1;
            (self.pos.x + left, self.pos.y, right - left, (h * s).round() as i32 - 1, (r * s).round() as i32)
        });
        if shape != self.blur_shape {
            self.blur_shape = shape;
            system::set_blur_shape(self.backdrop, shape);
        }
    }

    /// Copy pixels (premultiplied RGBA) to Windows bitmap (BGRA) and present.
    pub(crate) fn present(&self, pm: &sk::Pixmap) {
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, (self.pw * self.ph * 4) as usize) };
        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(pm.data().as_chunks::<4>().0) {
            *d = [s[2], s[1], s[0], s[3]];
        }
        let size = SIZE { cx: self.pw as i32, cy: self.ph as i32 };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&self.pos),
                Some(&size),
                self.mem_dc,
                Some(&origin),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}
