// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of tools/mcu_image.py: strip the per-block check words from bitstream_mcu.bin and append 32 zero bytes.

const PREAMBLE: usize = 1280;
const SYNC: usize = 4;
const HEADER_WORDS: usize = 9;
const ROW_WORDS: usize = 11;
const ROWS: usize = 1024;
const TRAILER: usize = 32;

pub fn crc16(words: &[u32]) -> u32 {
    let mut r: u32 = 0;
    for &w in words {
        for b in 0..32 {
            r ^= (w >> b) & 1;
            r = if r & 1 != 0 { (r >> 1) ^ 55109 } else { r >> 1 };
        }
    }
    r
}

/// Python errors are sys.exit(msg) strings.
pub fn convert(image: &[u8], src: &str) -> Result<Vec<u8>, String> {
    let mut blocks = vec![HEADER_WORDS];
    blocks.extend(std::iter::repeat(ROW_WORDS).take(ROWS));
    let expected = PREAMBLE + SYNC + 4 * blocks.iter().map(|n| n + 1).sum::<usize>();
    if image.len() != expected {
        return Err(format!("{src}: {} bytes, not an MCU image with check words ({expected})", image.len()));
    }
    let mut out = image[..PREAMBLE + SYNC].to_vec();
    let mut at = PREAMBLE + SYNC;
    for (k, &n) in blocks.iter().enumerate() {
        let w: Vec<u32> = (0..=n).map(|i| u32::from_le_bytes(image[at + 4 * i..at + 4 * i + 4].try_into().unwrap())).collect();
        let (words, check) = (&w[..n], w[n]);
        let c = crc16(words);
        if c != check {
            let what = if k == 0 { "the header".to_string() } else { format!("row {}", k - 1) };
            return Err(format!("{src}: block {k} ({what}): check word {check:#x}, not {c:#x}"));
        }
        for x in words {
            out.extend_from_slice(&x.to_le_bytes());
        }
        at += 4 * (n + 1);
    }
    out.extend(std::iter::repeat(0u8).take(TRAILER));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(corrupt: Option<usize>) -> Vec<u8> {
        let mut v = vec![0xAAu8; PREAMBLE + SYNC];
        let mut blocks = vec![HEADER_WORDS];
        blocks.extend(vec![ROW_WORDS; ROWS]);
        for (k, n) in blocks.iter().enumerate() {
            let words: Vec<u32> = (0..*n as u32).map(|i| i * 0x01010101 + k as u32).collect();
            for w in &words {
                v.extend_from_slice(&w.to_le_bytes());
            }
            let c = crc16(&words) ^ if corrupt == Some(k) { 1 } else { 0 };
            v.extend_from_slice(&c.to_le_bytes());
        }
        v
    }
    #[test]
    fn roundtrip_size() {
        let out = convert(&image(None), "x").unwrap();
        assert_eq!(out.len(), PREAMBLE + SYNC + 4 * (HEADER_WORDS + ROWS * ROW_WORDS) + TRAILER);
    }
    #[test]
    fn errors() {
        assert!(convert(&[0; 10], "x").unwrap_err().contains("not an MCU image"));
        assert!(convert(&image(Some(0)), "x").unwrap_err().contains("block 0 (the header)"));
        assert!(convert(&image(Some(5)), "x").unwrap_err().contains("block 5 (row 4)"));
    }
}
