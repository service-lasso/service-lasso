//! Transient private bytes. No Debug/Serialize implementation or durable writer.
use super::MAX_SEQUENCE;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::VecDeque;

const CAPACITY: usize = 256 * 1024;
const FRAME_BYTES: usize = 3072;
const MAX_FRAMES: usize = 256;
struct Frame {
    sequence: u64,
    bytes: Vec<u8>,
}
impl Drop for Frame {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}
#[derive(Default)]
pub struct Output {
    frames: VecDeque<Frame>,
    bytes: usize,
    latest: u64,
}
impl Output {
    pub fn latest(&self) -> u64 {
        self.latest
    }
    fn next(&mut self) -> Result<u64, &'static str> {
        self.latest = self
            .latest
            .checked_add(1)
            .filter(|n| *n <= MAX_SEQUENCE)
            .ok_or("dependency_blocked")?;
        Ok(self.latest)
    }
    /// A native loss invalidates prior continuity, rather than inventing bytes.
    pub fn append(&mut self, bytes: &[u8], lost: bool) -> Result<(), &'static str> {
        let needed = bytes.len().div_ceil(FRAME_BYTES) as u64 + u64::from(lost);
        if self
            .latest
            .checked_add(needed)
            .is_none_or(|n| n > MAX_SEQUENCE)
        {
            return Err("dependency_blocked");
        }
        if lost {
            self.frames.clear();
            self.bytes = 0;
            self.next()?;
        }
        for chunk in bytes.chunks(FRAME_BYTES) {
            while self.frames.len() >= MAX_FRAMES || self.bytes + chunk.len() > CAPACITY {
                self.bytes -= self
                    .frames
                    .pop_front()
                    .expect("nonempty output")
                    .bytes
                    .len();
            }

            let sequence = self.next()?;
            self.frames.push_back(Frame {
                sequence,
                bytes: chunk.to_vec(),
            });
            self.bytes += chunk.len();
        }
        Ok(())
    }
    pub fn page(&self, after: u64) -> Result<Value, &'static str> {
        if after > self.latest || after > MAX_SEQUENCE {
            return Err("invalid_request");
        }
        let retained = self.frames.front().map_or(self.latest + 1, |f| f.sequence);
        let start = after.max(retained - 1);
        let frames: Vec<_> = self
            .frames
            .iter()
            .filter(|f| f.sequence > start)
            .take(16)
            .map(|f| json!({"sequence":f.sequence,"dataBase64Parts":[STANDARD.encode(&f.bytes)]}))
            .collect();
        let sequence = frames
            .last()
            .map_or(self.latest, |f| f["sequence"].as_u64().unwrap());
        Ok(
            json!({"frames":frames,"sequence":sequence,"latestSequence":self.latest,
            "retainedStart":retained,"gap":after < retained - 1}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_pages_preserve_exact_bytes_and_whole_page_bounds() {
        let mut output = Output::default();
        let original: Vec<_> = (0..100_000).map(|n| (n % 251) as u8).collect();
        output.append(&original, false).unwrap();
        let mut cursor = 0;
        let mut readback = Vec::new();
        loop {
            let page = output.page(cursor).unwrap();
            assert_eq!(page, output.page(cursor).unwrap());
            assert_eq!(page["gap"], false);
            let frames = page["frames"].as_array().unwrap();
            assert!(frames.len() <= 16 && serde_json::to_vec(&page).unwrap().len() < 96 * 1024);
            let before = readback.len();
            for frame in frames {
                let encoded = frame["dataBase64Parts"][0].as_str().unwrap();
                assert!(encoded.len() <= 4096);
                readback.extend(STANDARD.decode(encoded).unwrap());
            }
            assert!(readback.len() - before <= 64 * 1024);
            cursor = page["sequence"].as_u64().unwrap();
            if cursor == output.latest() {
                break;
            }
        }
        assert_eq!(readback, original);
        assert!(output.page(cursor + 1).is_err());
    }
    #[test]
    fn retention_and_native_loss_are_explicit_and_sequences_never_wrap() {
        let mut output = Output::default();
        output
            .append(&vec![9; CAPACITY + 2 * FRAME_BYTES], false)
            .unwrap();
        assert!(output.bytes <= CAPACITY);
        assert_eq!(output.page(0).unwrap()["gap"], true);
        let before_loss = output.latest();
        output.append(&[], true).unwrap();
        let gap = output.page(before_loss).unwrap();
        assert_eq!(gap["gap"], true);
        assert_eq!(gap["sequence"], output.latest());
        assert_eq!(gap["frames"], json!([]));
        output.append(b"new-private-output", false).unwrap();
        let page = output.page(before_loss).unwrap();
        assert_eq!(page["frames"].as_array().unwrap().len(), 1);
        assert_eq!(page["gap"], true);
        output.latest = MAX_SEQUENCE;
        let bytes = output.bytes;
        assert!(output.append(b"refused", false).is_err());
        assert_eq!(output.bytes, bytes);
        assert_eq!(output.latest(), MAX_SEQUENCE);
    }
    #[test]
    fn tiny_native_writes_bound_frame_metadata_as_well_as_payload() {
        let mut output = Output::default();
        for _ in 0..4096 {
            output.append(b"x", false).unwrap();
        }
        assert_eq!(output.frames.len(), MAX_FRAMES);
        assert_eq!(output.bytes, MAX_FRAMES);
        assert_eq!(output.page(0).unwrap()["gap"], true);
        assert_eq!(output.page(4096 - MAX_FRAMES as u64).unwrap()["gap"], false);
    }
}
