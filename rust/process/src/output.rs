//! Private combined line window. Free-form text still requires operator redaction.
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};
const MAX_LINE: usize = 8192;
const MAX_BYTES: usize = 64 * 1024;
const MAX_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub sequence: u64,
    pub observed_ms: u64,
    pub stream: Stream,
    pub text: String,
}
/// Non-text cumulative source totals, independent of retained window contents.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StreamCount {
    pub lines: u64,
    pub records: u64,
    pub eof: bool,
    pub complete: bool,
    #[serde(skip)]
    pending_len: u8,
    #[serde(skip)]
    last_cr: bool,
}
impl StreamCount {
    fn increment(&mut self) {
        if self.lines == 9_007_199_254_740_991 {
            self.complete = false;
        } else {
            self.lines += 1;
        }
    }
    fn record(&mut self) {
        if self.records == 9_007_199_254_740_991 {
            self.complete = false;
        } else {
            self.records += 1;
        }
    }
    fn append(&mut self, bytes: &[u8]) {
        if self.eof {
            self.complete = false;
            return;
        }
        for &b in bytes {
            if b == b'\n' {
                self.record();
                if self.pending_len > 1 || (self.pending_len == 1 && !self.last_cr) {
                    self.increment();
                }
                self.pending_len = 0;
                self.last_cr = false;
            } else {
                self.pending_len = self.pending_len.saturating_add(1).min(2);
                self.last_cr = b == b'\r';
            }
        }
    }
    fn finish(&mut self, clean: bool) {
        if self.eof {
            self.complete = false;
            return;
        }
        self.eof = clean;
        self.complete &= clean;
        if clean && self.pending_len > 0 {
            self.record();
            self.increment();
        }
        self.pending_len = 0;
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LineCounts {
    pub stdout: StreamCount,
    pub stderr: StreamCount,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Window {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<LineCounts>,
    pub dropped: u64,
    pub events: VecDeque<Event>,
}
#[derive(Default)]
struct Line {
    bytes: Vec<u8>,
    suppressed: bool,
    private: bool,
}
impl Line {
    fn finish(&mut self) -> Option<String> {
        // Invalid or overlong input may have hidden the start of a key block.
        // Keep this stream unavailable for the rest of this run.
        if self.suppressed {
            return None;
        }
        let Ok(text) = String::from_utf8(std::mem::take(&mut self.bytes)) else {
            self.suppressed = true;
            return None;
        };
        let mut chars = text.chars().peekable();
        let mut clean = String::new();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for b in chars.by_ref() {
                    if ('@'..='~').contains(&b) {
                        break;
                    }
                }
            } else if !c.is_control() {
                clean.push(c)
            }
        }
        let mut redact = self.private;
        // Process markers in observation order, even when two blocks share a line.
        for segment in clean
            .split("PRIVATE KEY-----")
            .take(clean.matches("PRIVATE KEY-----").count())
        {
            let begin = segment.rfind("-----BEGIN ");
            let end = segment.rfind("-----END ");
            if begin > end {
                self.private = true;
            } else if let Some(pos) = end {
                let kind = &segment[pos + "-----END ".len()..];
                if kind.bytes().all(|b| b.is_ascii_uppercase() || b == b' ') {
                    self.private = false;
                }
            }
            redact = true;
        }
        Some(if redact { "[REDACTED]".into() } else { clean })
    }
}
pub struct Capture {
    lines: [Line; 2],
    window: Window,
    next: u64,
    sizes: VecDeque<usize>,
    total: usize,
}
impl Capture {
    pub fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Self {
            lines: Default::default(),
            window: Window {
                source: format!("{}-{stamp}", std::process::id()),
                counts: Some(LineCounts {
                    stdout: StreamCount {
                        complete: true,
                        ..Default::default()
                    },
                    stderr: StreamCount {
                        complete: true,
                        ..Default::default()
                    },
                }),
                ..Default::default()
            },
            next: 0,
            sizes: VecDeque::new(),
            total: 0,
        }
    }
    pub fn snapshot(&self) -> Window {
        self.window.clone()
    }
    fn counter(&mut self, stream: Stream) -> &mut StreamCount {
        let counts = self.window.counts.as_mut().expect("native capture counts");
        match stream {
            Stream::Stdout => &mut counts.stdout,
            Stream::Stderr => &mut counts.stderr,
        }
    }
    pub fn finish(&mut self, stream: Stream, clean: bool) {
        self.counter(stream).finish(clean);
    }
    pub fn invalidate_counts(&mut self) {
        self.counter(Stream::Stdout).complete = false;
        self.counter(Stream::Stderr).complete = false;
    }
    pub fn append(&mut self, stream: Stream, bytes: &[u8]) {
        self.counter(stream).append(bytes);
        let line = &mut self.lines[usize::from(stream == Stream::Stderr)];
        for &b in bytes {
            if b != b'\n' {
                if line.bytes.len() == MAX_LINE {
                    line.suppressed = true;
                    line.bytes.clear();
                }
                if !line.suppressed {
                    line.bytes.push(b)
                }
                continue;
            }
            self.next = self.next.saturating_add(1);
            let Some(text) = line.finish() else {
                self.window.dropped = self.window.dropped.saturating_add(1);
                continue;
            };
            let Ok(time) = SystemTime::now().duration_since(UNIX_EPOCH) else {
                self.window.dropped = self.window.dropped.saturating_add(1);
                continue;
            };
            let event = Event {
                sequence: self.next,
                observed_ms: time.as_millis() as u64,
                stream,
                text,
            };
            // Conservative JSON bound avoids serializing on the hot output path.
            let size = 128 + event.text.len() * 2;
            while self.total + size > MAX_BYTES || self.sizes.len() >= MAX_EVENTS {
                self.total -= self
                    .sizes
                    .pop_front()
                    .expect("bounded line fits an empty window");
                self.window.events.pop_front();
                self.window.dropped = self.window.dropped.saturating_add(1);
            }
            self.window.events.push_back(event);
            self.sizes.push_back(size);
            self.total += size;
        }
    }
}
impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cumulative_counts_survive_suppression_eviction_and_eof() {
        let mut c = Capture::new();
        c.append(Stream::Stdout, b"\n\r");
        c.append(Stream::Stdout, b"\n \n\r\r\nlast");
        c.append(Stream::Stderr, b"\r");
        let before = c.snapshot().counts.unwrap();
        assert_eq!(before.stdout.lines, 2);
        assert_eq!(before.stderr.lines, 0);
        assert!(!before.stdout.eof);
        c.finish(Stream::Stdout, true);
        c.finish(Stream::Stderr, true);
        let after = c.snapshot().counts.unwrap();
        assert_eq!(after.stdout.lines, 3);
        assert_eq!(before.stdout.records, 4);
        assert_eq!(after.stdout.records, 5);
        assert_eq!(after.stderr.records, 1);
        assert_eq!(after.stderr.lines, 1);
        assert!(after.stdout.eof && after.stdout.complete);
        let mut flood = Capture::new();
        for _ in 0..1001 {
            flood.append(Stream::Stdout, b"one\n");
        }
        flood.append(Stream::Stdout, &vec![b'x'; MAX_LINE + 1]);
        flood.append(Stream::Stdout, b"\nprivate suffix\nlast");
        flood.finish(Stream::Stdout, true);
        let window = flood.snapshot();
        assert!(window.dropped > 0);
        assert_eq!(window.counts.unwrap().stdout.lines, 1004);
    }
    #[test]
    fn count_gap_overflow_and_duplicate_eof_never_claim_complete() {
        let mut c = Capture::new();
        c.counter(Stream::Stdout).lines = 9_007_199_254_740_991;
        c.counter(Stream::Stdout).records = 9_007_199_254_740_991;
        c.append(Stream::Stdout, b"x\n");
        c.finish(Stream::Stdout, true);
        c.finish(Stream::Stderr, false);
        let counts = c.snapshot().counts.unwrap();
        assert!(!counts.stdout.complete);
        assert!(!counts.stderr.complete && !counts.stderr.eof);
        assert_eq!(counts.stdout.lines, 9_007_199_254_740_991);
        assert_eq!(counts.stdout.records, 9_007_199_254_740_991);
        let mut c = Capture::new();
        c.append(Stream::Stdout, b"tail");
        c.finish(Stream::Stdout, true);
        c.finish(Stream::Stdout, true);
        assert_eq!(c.snapshot().counts.as_ref().unwrap().stdout.lines, 1);
        assert!(!c.snapshot().counts.unwrap().stdout.complete);
    }
    #[test]
    fn split_mixed_and_rotated() {
        let mut c = Capture::new();
        c.append(Stream::Stdout, b"start \xe2");
        c.append(Stream::Stderr, b"second\n");
        c.append(Stream::Stdout, b"\x9c\x93\r\nnext");
        let view = c.snapshot();
        assert_eq!(view.events.len(), 2);
        assert_eq!(view.events[0].stream, Stream::Stderr);
        assert_eq!(view.events[1].text, "start ✓");
        c.append(Stream::Stdout, b"\n-----BE\x1b[31mGIN PRIVATE KEY-----\n");
        for _ in 0..500 {
            c.append(Stream::Stdout, b"withheld-material\n");
        }
        c.append(Stream::Stderr, b"independent\n");
        c.append(Stream::Stdout, b"-----END PRIVATE KEY-----\npublic\n");
        let window = c.snapshot();
        assert_eq!(window.source, view.source);
        assert!(window.dropped > 0);
        assert!(window.events.len() <= MAX_EVENTS);
        let text = serde_json::to_string(&window).unwrap();
        assert!(!text.contains("withheld-material"));
        assert!(text.contains("independent"));
        assert!(text.contains("public"));
        assert!(window.events.iter().all(|r| r.observed_ms > 0));
    }
    #[test]
    fn invalid_and_overlong_are_isolated() {
        let mut c = Capture::new();
        c.append(Stream::Stdout, b"\xff\ninvalid suffix\n");
        c.append(Stream::Stderr, &vec![b'x'; MAX_LINE + 1]);
        c.append(Stream::Stderr, b"\npartial\n");
        let w = c.snapshot();
        assert_eq!(w.dropped, 4);
        assert!(w.events.is_empty());
    }
    #[test]
    fn malformed_end_cannot_resume_output() {
        let mut c = Capture::new();
        c.append(Stream::Stdout,b"-----BEGIN RSA PRIVATE KEY-----\n-----END do not close PRIVATE KEY-----\nstill private\n-----END RSA PRIVATE KEY-----\npublic\n");
        assert_eq!(c.snapshot().events[2].text, "[REDACTED]");
        assert_eq!(c.snapshot().events[4].text, "public");
    }
    #[test]
    fn worst_case_frame_fits() {
        let mut c = Capture::new();
        for _ in 0..100 {
            c.append(Stream::Stdout, &vec![b'"'; MAX_LINE]);
            c.append(Stream::Stdout, b"\n");
        }
        assert!(
            serde_json::to_vec(&c.snapshot()).unwrap().len() + 2 * 65536 * 4 + 1024
                < crate::MAX_FRAME
        );
    }
}
