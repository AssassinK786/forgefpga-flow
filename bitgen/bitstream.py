# SPDX-License-Identifier: GPL-3.0-or-later

import struct
from pathlib import Path
from . import coords

class Image:

    def __init__(self, words=None):
        self.words = list(words) if words is not None else [0] * coords.WORDS

    @classmethod
    def from_template(cls, path):
        data = Path(path).read_bytes()
        n = len(data) // 4
        return cls(struct.unpack(f'<{n}I', data))

    def get_word_bit(self, word_idx, bit):
        return self.words[word_idx] >> bit & 1

    def set_word_bit(self, word_idx, bit, val):
        if word_idx < 0 or word_idx >= len(self.words):
            return
        if val:
            self.words[word_idx] |= 1 << bit
        else:
            self.words[word_idx] &= ~(1 << bit)

    def set_trace_bit(self, x, y, bl, wl, val):
        word_idx, bit = coords.trace_to_word_bit(x, y, bl, wl)
        self.set_word_bit(word_idx, bit, val)

    def to_bytes(self):
        return struct.pack(f'<{len(self.words)}I', *self.words)

    def diff(self, other):
        out = []
        for i in range(min(len(self.words), len(other.words))):
            x = self.words[i] ^ other.words[i]
            while x:
                b = (x & -x).bit_length() - 1
                out.append((i, b))
                x &= x - 1
        return out
