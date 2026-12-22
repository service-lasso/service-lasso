//! API-only JSONL framing. The custody protocol retains its smaller bound.
use std::io::{self, BufRead, Read, Write};
pub const MAX: usize = 8 * 1024 * 1024;
pub const NEGOTIATE: &str = "LASSO_API_EXTENDED_FRAMES";
pub fn read_frame(reader: &mut impl BufRead, limit: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    reader
        .take(limit.min(MAX) as u64)
        .read_until(b'\n', &mut data)?;
    if data.last() != Some(&b'\n') {
        return Err(io::Error::other("incomplete or oversized policy frame"));
    }
    Ok(data)
}
pub fn write_frame(out: &mut impl Write, value: &impl serde::Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    if data.len() >= MAX {
        return Err(io::Error::other("oversized policy frame"));
    }
    out.write_all(&data)?;
    out.write_all(b"\n")?;
    out.flush()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_lines() {
        let mut data = vec![b'x'; MAX - 1];
        data.extend_from_slice(b"\nnext\n");
        assert!(read_frame(&mut data.as_slice(), lasso_process::MAX_FRAME).is_err());
        let mut src = data.as_slice();
        assert_eq!(read_frame(&mut src, MAX).unwrap().len(), MAX);
        assert_eq!(read_frame(&mut src, MAX).unwrap(), b"next\n");
        assert!(read_frame(&mut src, MAX).is_err());
        data[MAX - 1] = b'x';
        assert!(read_frame(&mut data.as_slice(), MAX).is_err());
    }
}
