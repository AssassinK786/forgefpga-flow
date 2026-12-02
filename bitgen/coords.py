# SPDX-License-Identifier: GPL-3.0-or-later

WORDS = 11264
ROWS = 1024

def trace_to_bs(x, y, bl, wl):
    X_bs = y
    Y_bs = wl
    if x % 2 == 0 or x in (1, 31):
        P = (31 - x) * 11 + (10 - bl)
    else:
        P = (31 - x) * 11 + bl
    pos_bs = P // 32
    serial = P % 32
    bit_bs = serial // 8 * 8 + (7 - serial % 8)
    return (X_bs, Y_bs, pos_bs, bit_bs)

def bs_to_word_idx(x_bs, y_bs, pos_bs):
    return x_bs * 32 * 11 + y_bs * 11 + pos_bs

def trace_to_word_bit(x, y, bl, wl):
    X_bs, Y_bs, pos_bs, bit_bs = trace_to_bs(x, y, bl, wl)
    return (bs_to_word_idx(X_bs, Y_bs, pos_bs), bit_bs)
