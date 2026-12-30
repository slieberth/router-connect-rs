//! Incremental line-oriented terminal normalization for network CLI streams.
//!
//! This is deliberately not a full VT screen emulator. It normalizes common
//! line editing / control sequences while preserving the original byte stream.
//! Cursor columns count Unicode scalar values, not grapheme/display widths.
//! Multi-row screen updates are reported as unsupported.

use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug)]
pub struct TerminalLimits {
    pub max_raw_bytes: usize,
    pub max_line_columns: usize,
    pub max_text_bytes: usize,
}

impl Default for TerminalLimits {
    fn default() -> Self {
        Self {
            max_raw_bytes: 8 * 1024 * 1024,
            max_line_columns: 65_536,
            max_text_bytes: 16 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalStats {
    pub control_sequences: usize,
    pub unsupported_sequences: usize,
    pub incomplete_sequences: usize,
    pub invalid_utf8: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalError {
    RawLimitExceeded,
    LineLimitExceeded,
    TextLimitExceeded,
    Finished,
    Failed,
}

impl fmt::Display for TerminalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RawLimitExceeded => "terminal raw byte limit exceeded",
            Self::LineLimitExceeded => "terminal line column limit exceeded",
            Self::TextLimitExceeded => "terminal normalized text limit exceeded",
            Self::Finished => "terminal parser is already finished",
            Self::Failed => "terminal parser is in a failed state",
        })
    }
}
impl Error for TerminalError {}

#[derive(Default)]
enum State {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    Csi { params: Vec<u8>, overflow: bool },
    ControlString { osc: bool, escape: bool },
}

pub struct TerminalParser {
    limits: TerminalLimits,
    raw: Vec<u8>,
    completed: String,
    line: Vec<char>,
    line_bytes: usize,
    cursor: usize,
    utf8: Vec<u8>,
    state: State,
    stats: TerminalStats,
    finished: bool,
    failed: bool,
}

impl Default for TerminalParser {
    fn default() -> Self { Self::new() }
}

impl TerminalParser {
    pub fn new() -> Self { Self::with_limits(TerminalLimits::default()) }

    pub fn with_limits(limits: TerminalLimits) -> Self {
        Self {
            limits, raw: Vec::new(), completed: String::new(), line: Vec::new(),
            line_bytes: 0, cursor: 0, utf8: Vec::with_capacity(4),
            state: State::Ground, stats: TerminalStats::default(),
            finished: false, failed: false,
        }
    }

    /// The exact input bytes accepted by this parser, including controls.
    /// On a normalization error the accepted chunk is still retained here.
    pub fn raw(&self) -> &[u8] { &self.raw }
    pub fn stats(&self) -> TerminalStats { self.stats }

    /// True while an incomplete UTF-8 scalar or ANSI/control sequence is buffered.
    pub fn has_pending_input(&self) -> bool {
        !self.utf8.is_empty() || !matches!(self.state, State::Ground)
    }

    /// Immutable completed lines (including normalized LF delimiters).
    pub fn completed_text(&self) -> &str { &self.completed }

    /// Current mutable line; it may be edited by later CR, BS or CSI operations.
    pub fn current_line(&self) -> String { self.line.iter().collect() }

    /// Current normalized view. Pending UTF-8/escape sequences are not guessed.
    pub fn text(&self) -> String {
        let mut result = String::with_capacity(self.completed.len() + self.line_bytes);
        result.push_str(&self.completed);
        result.extend(self.line.iter().copied());
        result
    }

    /// Append an arbitrary fragment. Neither UTF-8 nor escape-sequence
    /// boundaries need to align with the input fragments.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
        if self.failed { return Err(TerminalError::Failed); }
        if self.finished { return Err(TerminalError::Finished); }
        if self.raw.len().saturating_add(bytes.len()) > self.limits.max_raw_bytes {
            self.failed = true;
            return Err(TerminalError::RawLimitExceeded);
        }
        self.raw.extend_from_slice(bytes);
        for &byte in bytes {
            if let Err(error) = self.consume(byte) {
                self.failed = true;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Finalize a stream: incomplete UTF-8 is replaced, incomplete control
    /// sequences are dropped and counted. Never finalize between SSH chunks.
    pub fn finish(&mut self) -> Result<(), TerminalError> {
        if self.failed { return Err(TerminalError::Failed); }
        if self.finished { return Ok(()); }
        if let Err(error) = self.flush_utf8() {
            self.failed = true;
            return Err(error);
        }
        if !matches!(self.state, State::Ground) {
            self.stats.incomplete_sequences += 1;
            self.state = State::Ground;
        }
        self.finished = true;
        Ok(())
    }

    fn set_cursor(&mut self, column: usize) -> Result<(), TerminalError> {
        if column > self.limits.max_line_columns { return Err(TerminalError::LineLimitExceeded); }
        self.cursor = column;
        Ok(())
    }

    fn check_text(&self, line_bytes: usize, delimiter: usize) -> Result<(), TerminalError> {
        if self.completed.len().saturating_add(line_bytes).saturating_add(delimiter) > self.limits.max_text_bytes {
            Err(TerminalError::TextLimitExceeded)
        } else { Ok(()) }
    }

    fn write_char(&mut self, ch: char) -> Result<(), TerminalError> {
        // Do not emit decoded C1 controls into the normalized view.
        if ch.is_control() {
            self.stats.unsupported_sequences += 1;
            return Ok(());
        }
        if self.cursor >= self.limits.max_line_columns { return Err(TerminalError::LineLimitExceeded); }
        let padding = self.cursor.saturating_sub(self.line.len());
        let replaced = self.line.get(self.cursor).map(|c| c.len_utf8()).unwrap_or(0);
        let new_bytes = self.line_bytes.saturating_sub(replaced).saturating_add(padding).saturating_add(ch.len_utf8());
        self.check_text(new_bytes, 0)?;
        if self.cursor >= self.line.len() {
            self.line.resize(self.cursor, ' ');
            self.line.push(ch);
        } else {
            self.line[self.cursor] = ch;
        }
        self.line_bytes = new_bytes;
        self.cursor += 1;
        Ok(())
    }

    fn line_feed(&mut self) -> Result<(), TerminalError> {
        self.check_text(self.line_bytes, 1)?;
        self.completed.extend(self.line.drain(..));
        self.completed.push('\n');
        self.line_bytes = 0;
        self.cursor = 0;
        Ok(())
    }

    fn flush_utf8(&mut self) -> Result<(), TerminalError> {
        if !self.utf8.is_empty() {
            self.utf8.clear();
            self.stats.invalid_utf8 += 1;
            self.write_char('\u{fffd}')?;
        }
        Ok(())
    }

    // Decode using std's UTF-8 validation rather than assuming byte widths.
    // Retry a byte that followed an invalid prefix: it may begin a new scalar.
    fn unicode_byte(&mut self, byte: u8) -> Result<(), TerminalError> {
        self.utf8.push(byte);
        loop {
            match std::str::from_utf8(&self.utf8) {
                Ok(valid) => {
                    let chars: Vec<char> = valid.chars().collect();
                    self.utf8.clear();
                    for ch in chars { self.write_char(ch)?; }
                    return Ok(());
                }
                Err(error) => {
                    let Some(len) = error.error_len() else { return Ok(()); };
                    let start = error.valid_up_to();
                    let chars: Vec<char> = std::str::from_utf8(&self.utf8[..start])
                        .expect("validated UTF-8 prefix").chars().collect();
                    self.utf8.drain(..start + len);
                    for ch in chars { self.write_char(ch)?; }
                    self.stats.invalid_utf8 += 1;
                    self.write_char('\u{fffd}')?;
                    if self.utf8.is_empty() { return Ok(()); }
                }
            }
        }
    }

    fn ground(&mut self, byte: u8) -> Result<(), TerminalError> {
        if byte >= 0x80 { return self.unicode_byte(byte); }
        self.flush_utf8()?;
        match byte {
            0x1b => self.state = State::Escape,
            b'\r' => self.cursor = 0,
            b'\n' => self.line_feed()?,
            0x08 => self.cursor = self.cursor.saturating_sub(1),
            b'\t' => self.set_cursor(self.cursor.saturating_add(8 - self.cursor % 8))?,
            0x20..=0x7e => self.write_char(char::from(byte))?,
            _ => {} // BEL, NUL, DEL and other unsupported C0 controls.
        }
        Ok(())
    }

    fn consume(&mut self, byte: u8) -> Result<(), TerminalError> {
        let state = std::mem::take(&mut self.state);
        match state {
            State::Ground => self.ground(byte)?,
            State::Escape => match byte {
                b'[' => self.state = State::Csi { params: Vec::new(), overflow: false },
                b']' => self.state = State::ControlString { osc: true, escape: false },
                b'P' | b'X' | b'^' | b'_' => self.state = State::ControlString { osc: false, escape: false },
                0x20..=0x2f => self.state = State::EscapeIntermediate,
                0x1b => { self.stats.incomplete_sequences += 1; self.state = State::Escape; }
                0x30..=0x7e => { self.stats.control_sequences += 1; self.stats.unsupported_sequences += 1; }
                _ => { self.stats.incomplete_sequences += 1; self.ground(byte)?; }
            },
            State::EscapeIntermediate => match byte {
                0x20..=0x2f => self.state = State::EscapeIntermediate,
                0x30..=0x7e => { self.stats.control_sequences += 1; self.stats.unsupported_sequences += 1; }
                0x1b => { self.stats.incomplete_sequences += 1; self.state = State::Escape; }
                _ => { self.stats.incomplete_sequences += 1; self.ground(byte)?; }
            },
            State::Csi { mut params, mut overflow } => match byte {
                0x40..=0x7e => {
                    self.stats.control_sequences += 1;
                    if overflow { self.stats.unsupported_sequences += 1; }
                    else { self.apply_csi(&params, byte)?; }
                }
                0x20..=0x3f => {
                    if params.len() < 128 { params.push(byte); } else { overflow = true; }
                    self.state = State::Csi { params, overflow };
                }
                0x1b => { self.stats.incomplete_sequences += 1; self.state = State::Escape; }
                0x18 | 0x1a => self.stats.incomplete_sequences += 1, // CAN/SUB
                _ => { self.stats.incomplete_sequences += 1; self.ground(byte)?; }
            },
            State::ControlString { osc, escape } => {
                if (escape && byte == b'\\') || (osc && byte == 0x07) {
                    self.stats.control_sequences += 1;
                } else if byte == 0x18 || byte == 0x1a {
                    self.stats.incomplete_sequences += 1;
                } else {
                    self.state = State::ControlString { osc, escape: byte == 0x1b };
                }
            }
        }
        Ok(())
    }

    fn apply_csi(&mut self, params: &[u8], final_byte: u8) -> Result<(), TerminalError> {
        // SGR and common mode switches do not alter our line text.
        if final_byte == b'm'
            || ((final_byte == b'h' || final_byte == b'l') && (params == b"?2004" || params == b"?25")) {
            return Ok(());
        }
        // Only supported single-number cursor/edit commands; reject any
        // unsupported parameter forms instead of guessing at their meaning.
        let number = if params.is_empty() { Some(0) }
            else { std::str::from_utf8(params).ok().filter(|s| s.bytes().all(|b| b.is_ascii_digit())).and_then(|s| s.parse::<usize>().ok()) };
        let Some(n) = number else { self.stats.unsupported_sequences += 1; return Ok(()); };
        let count = n.max(1);
        match final_byte {
            b'C' | b'a' => self.set_cursor(self.cursor.saturating_add(count))?,
            b'D' => self.cursor = self.cursor.saturating_sub(count),
            b'G' | b'`' => self.set_cursor(count - 1)?,
            b'K' => {
                match n {
                    0 => self.line.truncate(self.cursor.min(self.line.len())),
                    1 => {
                        let end = self.cursor.saturating_add(1).min(self.line.len());
                        self.line[..end].fill(' ');
                    }
                    2 => self.line.clear(),
                    _ => self.stats.unsupported_sequences += 1,
                }
                self.line_bytes = self.line.iter().map(|c| c.len_utf8()).sum();
            }
            _ => self.stats.unsupported_sequences += 1,
        }
        Ok(())
    }
}
