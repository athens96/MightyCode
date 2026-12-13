//! GitHub #96 (MC-358): predictive typing, the local echo mosh made known. On a slow link (an SSH machine far away) a typed character
//! shows faint at the cursor at once, before the far side's echo comes back; when the echo comes, the real output replaces it.
//!
//! The prediction is drawn into the terminal's own stream, so it works the same for every terminal that draws a pane (the Mac's
//! Ghostty, the page's xterm.js on Windows) and nothing of it ever reaches the pane's output, its history or `mighty pane read`:
//! - draw: `ESC 7` (the cursor and its attributes saved), faint on (`CSI 2 m`), the predicted characters, the cursor left after them;
//! - take back: `ESC 8` (the cursor and attributes as they were), `CSI n X` (the n cells erased). Every chunk of real output is
//!   preceded by a take back, so the terminal holds a prediction only between two chunks and the real output lands where it would
//!   have without one. What is still not echoed after the chunk is drawn again at the new cursor.
//!
//! A prediction is drawn only where taking it back is exact, which the predictor knows by reading the output as it goes:
//! - the cursor's column is known, nothing stands to its right on the line, and the prediction stays short of the right margin
//!   (no wrap, no scroll);
//! - no full-screen program (alternate screen), no hidden cursor (a TUI drawing its own), no mouse reporting, no cursor the program
//!   saved itself (`ESC 7` without its `ESC 8`), and the output not stopped inside an escape sequence;
//! - the line does not ask for a secret (password, passphrase, …).
//!
//! Echo that never comes (a password typed with echo off) is the other guard, mosh's epochs: after Enter, a control key, a cursor
//! key or a paste, a new line in the output, and when the pane starts, predictions are only tracked, never drawn, until one of them
//! is confirmed by its echo: the same character printed on the column it was typed for.
//! One that waits too long is dropped and starts a new epoch, so a prompt that does not echo never shows a typed character.
//!
//! [`PredictionMode::Auto`] draws only while the measured echo time (typed character to its echo reaching the pane's flush) is long;
//! [`PredictionMode::Always`] draws whenever it can; [`PredictionMode::Off`] (the default) never tracks anything.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Settings › 일반 › 터미널's 예측 입력.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PredictionMode {
    #[default]
    Off,
    /// Only while the echo is slow ([`SHOW_ABOVE`]).
    Auto,
    Always,
}

impl PredictionMode {
    /// The saved value (`terminalPrediction`): `auto`, `always`, anything else off.
    pub fn from_setting(value: Option<&str>) -> PredictionMode {
        match value {
            Some("auto") => PredictionMode::Auto,
            Some("always") => PredictionMode::Always,
            _ => PredictionMode::Off,
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            PredictionMode::Off => "off",
            PredictionMode::Auto => "auto",
            PredictionMode::Always => "always",
        }
    }
}

/// [`PredictionMode::Auto`] starts drawing once the smoothed echo time is over this; a local shell's echo (the PTY plus the pane's
/// 32 ms flush) stays well under it.
pub const SHOW_ABOVE: Duration = Duration::from_millis(60);
/// … and stops once it falls under this (hysteresis, so a link near the line does not blink).
pub const HIDE_BELOW: Duration = Duration::from_millis(40);
/// The fewest and most a prediction waits for its echo before it is dropped (4× the echo time in between).
const EXPIRE_MIN: Duration = Duration::from_secs(1);
const EXPIRE_MAX: Duration = Duration::from_secs(5);
/// The most characters typed in one input that are predicted (more is a paste) and the most waiting at once.
const TYPED_LIMIT: usize = 16;
const PENDING_LIMIT: usize = 64;
/// The current line kept for the secret check (characters).
const LINE_LIMIT: usize = 256;
/// The longest CSI kept (its parameters); a longer one is still read to its end.
const CSI_LIMIT: usize = 64;

/// Words of a prompt asking for something typed blind (lower case).
const SECRET_WORDS: [&str; 12] = [
    "password",
    "passphrase",
    "passcode",
    "verification code",
    "one-time",
    "otp",
    "pin:",
    "token:",
    "암호",
    "비밀번호",
    "パスワード",
    "密码",
];

/// Where the output reader stands between two characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parse {
    Ground,
    /// After ESC.
    Escape,
    /// After ESC and an intermediate (`ESC ( B`).
    EscapeIntermediate,
    /// Inside `ESC [`, up to its final byte.
    Csi,
    /// Inside an OSC, DCS, SOS, PM or APC string, up to BEL or ST.
    Text,
    /// An ESC inside such a string: `\` ends it.
    TextEscape,
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    ch: char,
    at: Instant,
    epoch: u64,
    /// The column its echo lands on: a matching character printed anywhere else (another program's output) confirms nothing.
    column: usize,
}

/// One terminal pane's predictions (see the module's words).
#[derive(Debug)]
pub struct Predictor {
    mode: PredictionMode,
    columns: usize,
    parse: Parse,
    csi: String,
    alternate: bool,
    hidden: bool,
    mouse: bool,
    /// The program saved the cursor itself (`ESC 7`, `CSI s`, `?1048h`) and has not restored it: the slot is not ours to use.
    saved: bool,
    /// Where the program saved the cursor (column, line end), and whether the cursor left that row since: its restore puts the column
    /// back, and the text drawn between the two stays right of it.
    saved_at: (Option<usize>, Option<usize>),
    left_saved_row: bool,
    /// The cursor's column (0-based) as the output put it; None when it cannot be known (a character of unknown width, a wrap).
    column: Option<usize>,
    /// The cells up to which the cursor's line may hold something; None when unknown. A prediction needs it at or left of the cursor.
    line_end: Option<usize>,
    /// The rows under the cursor are empty (a line feed lands on an empty line), until the cursor moves up or jumps.
    fresh_below: bool,
    /// The current line's printable text, for [`asks_secret`].
    line: String,
    pending: VecDeque<Pending>,
    epoch: u64,
    /// The newest epoch one of whose predictions the echo confirmed: predictions of later epochs are tracked but not drawn.
    confirmed_epoch: u64,
    /// The predicted characters drawn now (after an `ESC 7` and faint).
    drawn: String,
    /// The smoothed echo time.
    srtt: Option<Duration>,
    /// [`PredictionMode::Auto`]: the echo is slow enough to draw.
    slow: bool,
}

impl Predictor {
    pub fn new(columns: usize) -> Predictor {
        Predictor {
            mode: PredictionMode::Off,
            columns: columns.max(2),
            parse: Parse::Ground,
            csi: String::new(),
            alternate: false,
            hidden: false,
            mouse: false,
            saved: false,
            saved_at: (Some(0), Some(0)),
            left_saved_row: false,
            column: Some(0),
            line_end: Some(0),
            fresh_below: true,
            line: String::new(),
            pending: VecDeque::new(),
            // A pane's first characters are not drawn before one is echoed (an SSH login asks for a password first).
            epoch: 1,
            confirmed_epoch: 0,
            drawn: String::new(),
            srtt: None,
            slow: false,
        }
    }

    pub fn mode(&self) -> PredictionMode {
        self.mode
    }

    /// The mode from now on. Off forgets what was tracked; a prediction drawn goes with the next [`Predictor::input`] or output.
    pub fn set_mode(&mut self, mode: PredictionMode) {
        if mode == PredictionMode::Off {
            self.pending.clear();
            self.epoch += 1;
        }
        self.mode = mode;
    }

    /// Whether a prediction is drawn now.
    pub fn drawing(&self) -> bool {
        !self.drawn.is_empty()
    }

    /// Whether a prediction is drawn or waits for its echo (the clock has something to do).
    pub fn waiting(&self) -> bool {
        !self.drawn.is_empty() || !self.pending.is_empty()
    }

    /// The smoothed echo time measured so far.
    pub fn echo_time(&self) -> Option<Duration> {
        self.srtt
    }

    /// What the user typed (the pane's `input`), before it goes to the shell; returns what to write to the terminal now.
    pub fn input(&mut self, text: &str, now: Instant) -> String {
        if self.mode == PredictionMode::Off {
            return self.render();
        }
        let count = text.chars().count();
        if count > 0 && count <= TYPED_LIMIT && text.chars().all(|c| (' '..='~').contains(&c)) {
            if let (true, Some(column)) = (self.usable(), self.column) {
                for ch in text.chars() {
                    if self.pending.len() < PENDING_LIMIT {
                        let column = column + self.pending.len();
                        self.pending.push_back(Pending { ch, at: now, epoch: self.epoch, column });
                    }
                }
            } else {
                self.pending.clear();
                self.epoch += 1;
            }
        } else if text == "\x7f" || text == "\x08" {
            // A backspace takes back the last prediction; with none waiting it erases what the far side has, which is not predicted.
            if self.pending.pop_back().is_none() {
                self.epoch += 1;
            }
        } else {
            // Enter, a control or cursor key, a paste, text of other scripts: what follows waits for an echo before it is drawn.
            self.epoch += 1;
        }
        self.render()
    }

    /// A chunk of the shell's output about to be written to the terminal: returns what to write before it (the prediction taken
    /// back) and after it (what is still not echoed, drawn again).
    pub fn output(&mut self, text: &str, now: Instant) -> (String, String) {
        let before = self.retract();
        for ch in text.chars() {
            self.read(ch, now);
        }
        (before, self.render())
    }

    /// The pane's clock: a prediction whose echo never came is dropped (echo is off), and taken back if drawn.
    pub fn tick(&mut self, now: Instant) -> String {
        let expire = self.srtt.map_or(EXPIRE_MIN, |srtt| (srtt * 4).clamp(EXPIRE_MIN, EXPIRE_MAX));
        if self.pending.front().is_some_and(|front| now.saturating_duration_since(front.at) > expire) {
            self.pending.clear();
            self.epoch += 1;
        }
        self.render()
    }

    /// The terminal changed its grid: the prediction is taken back, and nothing is drawn again until a carriage return says where the
    /// cursor stands (the terminal may have reflowed the line).
    pub fn resize(&mut self, columns: usize) -> String {
        let out = self.retract();
        self.columns = columns.max(2);
        self.column = None;
        self.line_end = None;
        self.pending.clear();
        self.epoch += 1;
        out
    }

    /// The terminal was reset (a restart): nothing is drawn, and the screen is a new one.
    pub fn reset(&mut self) {
        let (mode, columns, srtt, slow) = (self.mode, self.columns, self.srtt, self.slow);
        *self = Predictor::new(columns);
        self.mode = mode;
        self.srtt = srtt;
        self.slow = slow;
    }

    /// Whether a prediction may be tracked (and drawn, given the epoch and the mode).
    fn usable(&self) -> bool {
        self.mode != PredictionMode::Off
            && self.parse == Parse::Ground
            && !self.alternate
            && !self.hidden
            && !self.mouse
            && !self.saved
            && matches!((self.column, self.line_end), (Some(column), Some(end)) if end <= column && column + 1 < self.columns)
            && !asks_secret(&self.line)
    }

    fn shows(&self) -> bool {
        self.usable() && (self.mode == PredictionMode::Always || self.slow)
    }

    /// The predictions to draw now: the waiting ones of confirmed epochs, from the first, short of the right margin.
    fn wanted(&self) -> String {
        if !self.shows() {
            return String::new();
        }
        let room = self.columns.saturating_sub(self.column.unwrap_or(0) + 1);
        self.pending.iter().take_while(|pending| pending.epoch <= self.confirmed_epoch).take(room).map(|pending| pending.ch).collect()
    }

    /// What brings the terminal from what is drawn to what is wanted.
    fn render(&mut self) -> String {
        let wanted = self.wanted();
        if wanted == self.drawn {
            return String::new();
        }
        if !self.drawn.is_empty() && wanted.starts_with(&self.drawn) {
            // The cursor stands after the drawn ones, still faint: the new ones follow.
            let rest = wanted[self.drawn.len()..].to_string();
            self.drawn = wanted;
            return rest;
        }
        let mut out = self.retract();
        if !wanted.is_empty() {
            out.push_str("\x1b7\x1b[2m");
            out.push_str(&wanted);
            self.drawn = wanted;
        }
        out
    }

    fn retract(&mut self) -> String {
        if self.drawn.is_empty() {
            return String::new();
        }
        let cells = self.drawn.chars().count();
        self.drawn.clear();
        format!("\x1b8\x1b[{cells}X")
    }

    fn confirm(&mut self, ch: char, now: Instant) {
        if self.pending.front().is_none_or(|front| front.ch != ch || self.column != Some(front.column)) {
            return;
        }
        let Some(front) = self.pending.pop_front() else { return };
        self.confirmed_epoch = self.confirmed_epoch.max(front.epoch);
        let sample = now.saturating_duration_since(front.at);
        let srtt = match self.srtt {
            Some(srtt) => (srtt * 7 + sample) / 8,
            None => sample,
        };
        self.srtt = Some(srtt);
        if srtt > SHOW_ABOVE {
            self.slow = true;
        } else if srtt < HIDE_BELOW {
            self.slow = false;
        }
    }

    /// One character of the output, through the reader.
    fn read(&mut self, ch: char, now: Instant) {
        match self.parse {
            Parse::Ground => self.ground(ch, now),
            Parse::Escape => self.escape(ch),
            Parse::EscapeIntermediate => {
                if !(' '..='/').contains(&ch) {
                    self.parse = Parse::Ground;
                }
            }
            Parse::Csi => match ch {
                '@'..='~' => {
                    self.parse = Parse::Ground;
                    let params = std::mem::take(&mut self.csi);
                    self.csi_final(&params, ch);
                }
                '\x1b' => self.parse = Parse::Escape,
                '\x18' | '\x1a' => self.parse = Parse::Ground,
                _ => {
                    if self.csi.len() < CSI_LIMIT {
                        self.csi.push(ch);
                    }
                }
            },
            Parse::Text => match ch {
                '\x07' | '\x18' | '\x1a' => self.parse = Parse::Ground,
                '\x1b' => self.parse = Parse::TextEscape,
                _ => {}
            },
            Parse::TextEscape => {
                if ch == '\\' {
                    self.parse = Parse::Ground;
                } else {
                    self.escape(ch);
                }
            }
        }
    }

    fn ground(&mut self, ch: char, now: Instant) {
        match ch {
            '\x1b' => self.parse = Parse::Escape,
            '\r' => {
                self.column = Some(0);
                self.line.clear();
            }
            '\n' | '\x0b' | '\x0c' => self.line_feed(),
            '\x08' => self.column = self.column.map(|column| column.saturating_sub(1)),
            // A tab moves the cursor and writes nothing.
            '\t' => self.column = self.column.map(|column| ((column / 8 + 1) * 8).min(self.columns - 1)),
            c if c < ' ' || c == '\x7f' => {}
            c => {
                self.confirm(c, now);
                if self.line.chars().count() < LINE_LIMIT {
                    self.line.push(c);
                }
                match (self.column, width(c)) {
                    (Some(column), Some(width)) if column + width < self.columns => {
                        // A space over the line's last character blanks it (a shell's `\b \b` erase); any other character widens it.
                        self.line_end = self.line_end.map(|end| match c {
                            ' ' if end == column + 1 => column,
                            ' ' => end,
                            _ => end.max(column + width),
                        });
                        self.column = Some(column + width);
                    }
                    _ => {
                        // A character of unknown width, or the line wrapped: where the cursor is stays unknown until a carriage return,
                        // and what the line holds until it is erased.
                        self.column = None;
                        self.line_end = None;
                    }
                }
            }
        }
    }

    fn line_feed(&mut self) {
        // The predictions were for the line that ended, and what is typed on the next one (another prompt, perhaps one that does
        // not echo) waits for its own echo.
        self.pending.clear();
        self.epoch += 1;
        self.left_saved_row = true;
        self.line.clear();
        self.line_end = if self.fresh_below { self.column } else { None };
    }

    fn escape(&mut self, ch: char) {
        self.parse = Parse::Ground;
        match ch {
            '[' => {
                self.csi.clear();
                self.parse = Parse::Csi;
            }
            ']' | 'P' | 'X' | '^' | '_' => self.parse = Parse::Text,
            '7' => self.save_cursor(),
            '8' => self.restore_cursor(),
            'c' => self.full_reset(),
            'E' => {
                self.column = Some(0);
                self.line_feed();
            }
            'D' => self.line_feed(),
            'M' => self.jumped(),
            ' '..='/' => self.parse = Parse::EscapeIntermediate,
            _ => {}
        }
    }

    /// The cursor moved to a row whose content is not known.
    fn jumped(&mut self) {
        self.left_saved_row = true;
        self.line_end = None;
        self.fresh_below = false;
    }

    /// The program saved the cursor (`ESC 7`, `CSI s`, `?1048h`).
    fn save_cursor(&mut self) {
        self.saved = true;
        self.saved_at = (self.column, self.line_end);
        self.left_saved_row = false;
    }

    /// … and restored it: the column comes back; the line keeps what was drawn meanwhile (a line editor's text right of the cursor
    /// and its hint), and is unknown if the cursor left the row.
    fn restore_cursor(&mut self) {
        self.saved = false;
        let (column, end) = self.saved_at;
        self.column = column;
        self.line_end = match (self.left_saved_row, end, self.line_end) {
            (false, Some(before), Some(now)) => Some(before.max(now)),
            _ => None,
        };
    }

    fn full_reset(&mut self) {
        self.alternate = false;
        self.hidden = false;
        self.mouse = false;
        self.saved = false;
        self.column = Some(0);
        self.line_end = Some(0);
        self.fresh_below = true;
        self.line.clear();
    }

    fn csi_final(&mut self, params: &str, last: char) {
        if params.chars().any(|c| (' '..='/').contains(&c)) {
            // An intermediate (`CSI 2 SP q`, the cursor's shape): nothing that moves the cursor.
            return;
        }
        let marker = params.chars().next().filter(|c| matches!(c, '?' | '>' | '<' | '='));
        let numbers: Vec<usize> = params
            .trim_start_matches(['?', '>', '<', '='])
            .split(';')
            .map(|part| part.split(':').next().unwrap_or("").parse().unwrap_or(0))
            .collect();
        let raw = numbers.first().copied().unwrap_or(0);
        let count = raw.max(1);
        if marker == Some('?') {
            if matches!(last, 'h' | 'l') {
                let set = last == 'h';
                for number in &numbers {
                    match number {
                        47 | 1047 | 1049 => self.alternate = set,
                        25 => self.hidden = !set,
                        1000..=1003 | 1005 | 1006 | 1015 | 1016 => self.mouse = set,
                        1048 if set => self.save_cursor(),
                        1048 => self.restore_cursor(),
                        _ => {}
                    }
                }
            }
            return;
        }
        if marker.is_some() {
            return;
        }
        let last_column = self.columns - 1;
        match last {
            'K' if raw == 0 || raw == 2 => self.line_end = self.column,
            'J' if raw != 1 => {
                self.line_end = self.column;
                self.fresh_below = true;
            }
            'C' | 'a' => self.column = self.column.map(|column| (column + count).min(last_column)),
            'D' => self.column = self.column.map(|column| column.saturating_sub(count)),
            'G' | '`' => self.column = Some((count - 1).min(last_column)),
            'H' | 'f' => {
                self.column = Some((numbers.get(1).copied().unwrap_or(0).max(1) - 1).min(last_column));
                self.jumped();
            }
            'A' | 'B' | 'd' | 'e' => self.jumped(),
            'E' | 'F' | 'r' => {
                self.column = Some(0);
                self.jumped();
            }
            '@' => {
                if let (Some(column), Some(end)) = (self.column, self.line_end)
                    && end > column
                {
                    self.line_end = Some((end + count).min(self.columns));
                }
            }
            'P' => {
                if let (Some(column), Some(end)) = (self.column, self.line_end)
                    && end > column
                {
                    self.line_end = Some(end.saturating_sub(count).max(column));
                }
            }
            's' if params.is_empty() => self.save_cursor(),
            'u' if params.is_empty() => self.restore_cursor(),
            _ => {}
        }
    }
}

/// Whether the line asks for something typed blind.
fn asks_secret(line: &str) -> bool {
    let lower = line.to_lowercase();
    SECRET_WORDS.iter().any(|word| lower.contains(word))
}

/// The cells a character takes, where every terminal agrees; None for the rest (emoji, symbols whose width varies).
fn width(ch: char) -> Option<usize> {
    let code = ch as u32;
    match code {
        0x20..=0x7e => Some(1),
        // Combining marks.
        0x300..=0x36f => Some(0),
        // Latin-1, Latin Extended, IPA, Greek, Cyrillic.
        0xa0..=0x2ff | 0x370..=0x52f => Some(1),
        // Hangul Jamo, CJK, Hangul syllables, CJK compatibility, full-width forms.
        0x1100..=0x115f
        | 0x2e80..=0x303e
        | 0x3041..=0x33ff
        | 0x3400..=0x4dbf
        | 0x4e00..=0x9fff
        | 0xa000..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe4f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x20000..=0x3fffd => Some(2),
        // Punctuation (not the zero-width ones), arrows, box drawing, the prompts' Powerline glyphs, ❯ and ➜.
        0x2010..=0x2027 | 0x2030..=0x205e | 0x2190..=0x21ff | 0x2500..=0x259f | 0xe0a0..=0xe0d4 | 0x276f | 0x279c => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAW: &str = "\x1b7\x1b[2m";

    fn retract(cells: usize) -> String {
        format!("\x1b8\x1b[{cells}X")
    }

    struct Clock(Instant);

    impl Clock {
        fn at(&self, millis: u64) -> Instant {
            self.0 + Duration::from_millis(millis)
        }
    }

    /// A predictor in `mode` at a fresh prompt `$ `, its first epoch confirmed by an echoed `x` that the shell then erased.
    fn at_prompt(mode: PredictionMode) -> (Predictor, Clock) {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(80);
        predictor.set_mode(mode);
        predictor.output("$ ", clock.at(0));
        predictor.input("x", clock.at(0));
        predictor.output("x\x08\x1b[K", clock.at(100));
        assert!(!predictor.drawing());
        (predictor, clock)
    }

    #[test]
    fn off_never_draws_or_tracks() {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(80);
        predictor.output("$ ", clock.at(0));
        for (at, ch) in ["a", "b", "c"].iter().enumerate() {
            assert_eq!(predictor.input(ch, clock.at(at as u64)), "");
        }
        assert_eq!(predictor.output("abc", clock.at(200)), (String::new(), String::new()));
        assert_eq!(predictor.echo_time(), None);
    }

    #[test]
    fn a_pane_draws_nothing_before_its_first_echo() {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(80);
        predictor.set_mode(PredictionMode::Always);
        predictor.output("$ ", clock.at(0));
        assert_eq!(predictor.input("l", clock.at(0)), "");
        // The echo confirms the epoch: what was typed after it shows.
        assert_eq!(predictor.input("s", clock.at(10)), "");
        assert_eq!(predictor.output("l", clock.at(100)), (String::new(), format!("{DRAW}s")));
    }

    #[test]
    fn typed_characters_show_faint_and_the_echo_replaces_them() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        assert_eq!(predictor.input("l", clock.at(200)), format!("{DRAW}l"));
        // The next one follows the drawn one: the cursor stands after it, still faint.
        assert_eq!(predictor.input("s", clock.at(210)), "s");
        // The echo of `l`: both taken back before it, `s` drawn again after it.
        assert_eq!(predictor.output("l", clock.at(300)), (retract(2), format!("{DRAW}s")));
        assert_eq!(predictor.output("s", clock.at(310)), (retract(1), String::new()));
        assert!(!predictor.drawing());
    }

    #[test]
    fn output_without_the_echo_takes_the_prediction_back_and_draws_it_again() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("a", clock.at(200));
        // Unrelated output (an escape sequence only): taken back before it, drawn again after it.
        assert_eq!(predictor.output("\x1b]0;title\x07", clock.at(250)), (retract(1), format!("{DRAW}a")));
    }

    #[test]
    fn enter_starts_an_epoch_that_waits_for_its_echo() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("l", clock.at(200));
        predictor.output("l", clock.at(300));
        assert_eq!(predictor.input("\r", clock.at(310)), "");
        // Typed while the command runs: tracked, not drawn.
        assert_eq!(predictor.input("p", clock.at(320)), "");
        assert_eq!(predictor.output("\r\nfile\r\n$ ", clock.at(400)), (String::new(), String::new()));
        assert!(!predictor.drawing());
    }

    #[test]
    fn a_password_prompt_never_shows_what_is_typed() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("\r", clock.at(200));
        predictor.output("\r\n[sudo] password for me: ", clock.at(300));
        for (at, ch) in ["s", "e", "c"].iter().enumerate() {
            assert_eq!(predictor.input(ch, clock.at(400 + at as u64)), "");
        }
        assert!(!predictor.drawing());
    }

    #[test]
    fn an_echo_that_never_comes_ends_the_prediction() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        assert_eq!(predictor.input("a", clock.at(200)), format!("{DRAW}a"));
        assert_eq!(predictor.tick(clock.at(600)), "");
        assert_eq!(predictor.tick(clock.at(1300)), retract(1));
        // A new epoch: nothing shows until an echo comes again.
        assert_eq!(predictor.input("b", clock.at(1400)), "");
    }

    #[test]
    fn full_screen_programs_hidden_cursors_and_mouse_reporting_stop_predictions() {
        for (enter, leave) in [("\x1b[?1049h", "\x1b[?1049l"), ("\x1b[?25l", "\x1b[?25h"), ("\x1b[?1000h", "\x1b[?1000l")] {
            let (mut predictor, clock) = at_prompt(PredictionMode::Always);
            predictor.output(enter, clock.at(150));
            assert_eq!(predictor.input("j", clock.at(200)), "", "{enter:?}");
            predictor.output(leave, clock.at(300));
            predictor.input("a", clock.at(400));
            predictor.output("a", clock.at(500));
            assert_eq!(predictor.input("b", clock.at(600)), format!("{DRAW}b"), "{leave:?}");
        }
    }

    #[test]
    fn text_to_the_right_of_the_cursor_stops_predictions_until_it_is_erased() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        // An autosuggestion: grey text, the cursor moved back over it.
        predictor.output("g\x1b[90mit status\x1b[39m\x1b[9D", clock.at(150));
        assert_eq!(predictor.input("i", clock.at(200)), "");
        predictor.output("\x1b[K", clock.at(300));
        predictor.input("t", clock.at(400));
        predictor.output("t", clock.at(500));
        assert_eq!(predictor.input("s", clock.at(600)), format!("{DRAW}s"));
    }

    #[test]
    fn a_chunk_ending_inside_an_escape_sequence_draws_nothing_until_it_ends() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.output("\x1b[3", clock.at(150));
        assert_eq!(predictor.input("a", clock.at(200)), "");
        predictor.output("1m", clock.at(300));
        predictor.input("b", clock.at(400));
        predictor.output("b", clock.at(500));
        assert_eq!(predictor.input("c", clock.at(600)), format!("{DRAW}c"));
    }

    #[test]
    fn backspace_takes_back_the_last_prediction() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("a", clock.at(200));
        predictor.input("b", clock.at(210));
        assert_eq!(predictor.input("\x7f", clock.at(220)), format!("{}{DRAW}a", retract(2)));
        // With nothing waiting, a backspace starts an epoch.
        predictor.output("ab\x08 \x08", clock.at(300));
        assert_eq!(predictor.input("\x7f", clock.at(310)), "");
        assert_eq!(predictor.input("c", clock.at(320)), "");
    }

    #[test]
    fn predictions_stop_short_of_the_right_margin() {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(10);
        predictor.set_mode(PredictionMode::Always);
        predictor.output("$ ", clock.at(0));
        predictor.input("x", clock.at(0));
        predictor.output("x", clock.at(100));
        assert_eq!(predictor.input("abcdefghij", clock.at(200)), format!("{DRAW}abcdef"));
    }

    #[test]
    fn a_cursor_the_program_saved_is_left_alone() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.output("\x1b7", clock.at(150));
        assert_eq!(predictor.input("a", clock.at(200)), "");
        predictor.output("\x1b8", clock.at(300));
        predictor.input("b", clock.at(400));
        predictor.output("b", clock.at(500));
        assert_eq!(predictor.input("c", clock.at(600)), format!("{DRAW}c"));
    }

    #[test]
    fn a_resize_takes_the_prediction_back_until_a_carriage_return() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("a", clock.at(200));
        assert_eq!(predictor.resize(60), retract(1));
        assert_eq!(predictor.input("b", clock.at(300)), "");
        predictor.output("\r\x1b[K$ ", clock.at(400));
        predictor.input("c", clock.at(500));
        predictor.output("c", clock.at(600));
        assert_eq!(predictor.input("d", clock.at(700)), format!("{DRAW}d"));
    }

    #[test]
    fn auto_draws_only_while_the_echo_is_slow() {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(80);
        predictor.set_mode(PredictionMode::Auto);
        predictor.output("$ ", clock.at(0));
        // A local shell: the echo within a few milliseconds.
        let mut at = 0;
        for _ in 0..8 {
            assert_eq!(predictor.input("a", clock.at(at)), "");
            predictor.output("a", clock.at(at + 5));
            at += 50;
        }
        assert!(predictor.echo_time().is_some_and(|time| time < HIDE_BELOW));
        // A far machine: 200 ms echoes; once the smoothed time is over the line, typed characters show.
        let mut shown = false;
        for _ in 0..8 {
            shown |= !predictor.input("b", clock.at(at)).is_empty();
            predictor.output("b", clock.at(at + 200));
            at += 300;
        }
        assert!(shown);
        assert_eq!(predictor.input("c", clock.at(at)), format!("{DRAW}c"));
    }

    #[test]
    fn wide_characters_in_the_prompt_keep_the_column() {
        let clock = Clock(Instant::now());
        let mut predictor = Predictor::new(20);
        predictor.set_mode(PredictionMode::Always);
        // `~/한글 ❯ `: 2 + 4 + 3 = 9 cells, 10 left before the margin's last cell.
        predictor.output("~/한글 ❯ ", clock.at(0));
        predictor.input("x", clock.at(0));
        predictor.output("x\x08\x1b[K", clock.at(100));
        assert_eq!(predictor.input("abcdefghijklmn", clock.at(200)), format!("{DRAW}abcdefghij"));
    }

    #[test]
    fn an_emoji_of_unknown_width_stops_predictions_until_the_next_line() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.output("🚀 ", clock.at(150));
        assert_eq!(predictor.input("a", clock.at(200)), "");
        predictor.output("\r\n$ ", clock.at(300));
        predictor.input("b", clock.at(400));
        predictor.output("b", clock.at(500));
        assert_eq!(predictor.input("c", clock.at(600)), format!("{DRAW}c"));
    }

    #[test]
    fn switching_off_takes_the_prediction_back_with_the_next_input() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("a", clock.at(200));
        predictor.set_mode(PredictionMode::Off);
        assert_eq!(predictor.input("b", clock.at(210)), retract(1));
    }

    #[test]
    fn another_programs_output_confirms_nothing_at_a_blind_prompt() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        for (at, ch) in "./deploy.sh".chars().enumerate() {
            predictor.input(&ch.to_string(), clock.at(200 + at as u64));
            predictor.output(&ch.to_string(), clock.at(300 + at as u64));
        }
        predictor.input("\r", clock.at(400));
        predictor.output("\r\nAPI key: ", clock.at(500));
        assert_eq!(predictor.input("s", clock.at(600)), "");
        // A background job's line, which happens to hold an `s`, lands at the cursor.
        assert_eq!(predictor.output("[server] listening\r\n", clock.at(650)), (String::new(), String::new()));
        let mut shown = String::new();
        for (at, ch) in "ecret42".chars().enumerate() {
            shown.push_str(&predictor.input(&ch.to_string(), clock.at(700 + at as u64)));
        }
        assert_eq!(shown, "");
        // Even on the same line: an `s` printed off the typed column is not its echo.
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("\r", clock.at(200));
        predictor.output("\r\nKey: ", clock.at(300));
        predictor.input("s", clock.at(400));
        predictor.output("\x1b7\x1b[1;40Hs\x1b8", clock.at(450));
        assert_eq!(predictor.input("e", clock.at(500)), "");
    }

    #[test]
    fn a_blind_prompt_after_a_one_key_prompt_draws_nothing() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("\r", clock.at(200));
        predictor.output("\r\nUse saved login? [y/n] ", clock.at(300));
        predictor.input("n", clock.at(400));
        // The program echoes the key and asks the next question, which reads without echo.
        predictor.output("n\r\nKey: ", clock.at(500));
        let mut shown = String::new();
        for (at, ch) in "hunter2".chars().enumerate() {
            shown.push_str(&predictor.input(&ch.to_string(), clock.at(600 + at as u64)));
        }
        assert_eq!(shown, "");
    }

    #[test]
    fn text_a_line_editor_draws_between_its_cursor_save_and_restore_stays_right_of_the_cursor() {
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.input("l", clock.at(200));
        // reedline's repaint: home, clear, prompt, `l`, save, the grey hint `s -la`, restore.
        predictor.output("\x1b[?25l\x1b[1;1H\x1b[J> l\x1b7\x1b[90ms -la\x1b[0m\x1b8\x1b[?25h", clock.at(300));
        assert_eq!(predictor.input("x", clock.at(400)), "");
        assert_eq!(predictor.tick(clock.at(5_000)), "");
        // `CSI s` / `CSI u` the same.
        let (mut predictor, clock) = at_prompt(PredictionMode::Always);
        predictor.output("\x1b[sgit st\x1b[u", clock.at(200));
        assert_eq!(predictor.input("o", clock.at(300)), "");
    }

    #[test]
    fn the_setting_reads_back() {
        for mode in [PredictionMode::Off, PredictionMode::Auto, PredictionMode::Always] {
            assert_eq!(PredictionMode::from_setting(Some(mode.setting())), mode);
        }
        assert_eq!(PredictionMode::from_setting(None), PredictionMode::Off);
        assert_eq!(PredictionMode::from_setting(Some("fast")), PredictionMode::Off);
    }
}
