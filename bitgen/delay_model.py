# SPDX-License-Identifier: GPL-3.0-or-later

def argmin(values):
    if not values:
        return 0
    best_i, best = (0, values[0])
    for i in range(1, len(values)):
        if values[i] < best:
            best_i, best = (i, values[i])
    return best_i
FOUR_DOWN_SLOTS = (((3, 1, 0, 0), (1, 0, 0, 0)), ((3, 4, 0, 0), (1, 1, 0, 0)), ((5, 0, 0, 1), (1, 2, 0, 0)), ((5, 0, 1, 1), (1, 3, 0, 0)))

def slot_scores(slots, crit_of_edge):
    return [max((crit_of_edge(e) for e in slot)) for slot in slots]

def resolve_slots(slots, crit_of_edge):
    return argmin(slot_scores(slots, crit_of_edge))
