// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/bitstream.py

use super::coords;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub words: Vec<u32>,
}

impl Image {
    pub fn new() -> Self {
        Image { words: vec![0; coords::WORDS as usize] }
    }
    pub fn from_words(words: &[u32]) -> Self {
        Image { words: words.to_vec() }
    }
    /// Python: struct.unpack('<nI') raises on a trailing partial word; here that is an Err too.
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() % 4 != 0 {
            return Err(format!("unpack requires a buffer of {} bytes", data.len() / 4 * 4));
        }
        Ok(Image { words: data.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect() })
    }
    pub fn from_template(path: &Path) -> Result<Self, String> {
        let d = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(&d)
    }
    /// Python list indexing: negative indexes count from the end; out of range is an IndexError (panic here).
    fn index(&self, i: i64) -> usize {
        let n = self.words.len() as i64;
        let j = if i < 0 { i + n } else { i };
        assert!(j >= 0 && j < n, "list index out of range");
        j as usize
    }
    pub fn get_word_bit(&self, word_idx: i64, bit: u32) -> u32 {
        (self.words[self.index(word_idx)] >> bit) & 1
    }
    /// Out-of-range indexes (including negative) are ignored, as in Python.
    pub fn set_word_bit(&mut self, word_idx: i64, bit: u32, val: bool) {
        if word_idx < 0 || word_idx >= self.words.len() as i64 {
            return;
        }
        let w = &mut self.words[word_idx as usize];
        if val {
            *w |= 1 << bit;
        } else {
            *w &= !(1 << bit);
        }
    }
    pub fn set_trace_bit(&mut self, x: i64, y: i64, bl: i64, wl: i64, val: bool) {
        let (i, b) = coords::trace_to_word_bit(x, y, bl, wl);
        self.set_word_bit(i, b as u32, val);
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    /// (word, bit) of every differing bit, word-major, bit ascending.
    pub fn diff(&self, other: &Image) -> Vec<(usize, u32)> {
        let mut out = Vec::new();
        for i in 0..self.words.len().min(other.words.len()) {
            let mut x = self.words[i] ^ other.words[i];
            while x != 0 {
                out.push((i, x.trailing_zeros()));
                x &= x - 1;
            }
        }
        out
    }
}

impl Default for Image {
    fn default() -> Self {
        Self::new()
    }
}
