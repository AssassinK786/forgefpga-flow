# SPDX-License-Identifier: GPL-3.0-or-later

def level0_down_value(src_level, src_branch, src_index, src_down):
    lanes = [0, 1, 0, 0, 0]
    if src_down == 1 and src_level == 1:
        if src_branch == 0 and src_index < 2:
            lanes[src_index] ^= 1
        elif src_branch < 4:
            lanes[src_branch + 1] ^= 1
        else:
            return None
    else:
        return None
    return sum((b << i for i, b in enumerate(lanes)))

def level4_down(src_level, src_down, src_branch, src_field4, dest_branch, crit_of_edge=None, s1_override=None):
    from . import delay_model
    if src_level == 1 and src_down == 0:
        return (src_branch, 2)
    if src_level == 3 and src_down == 0:
        return (1 if src_branch > 3 else 0, 1)
    if src_level == 5 and src_down == 1 and (src_branch == 0):
        return (src_field4 + 2, 1)
    if src_level == 5 and src_down == 1 and (src_branch > 0):
        s2 = 0 if src_branch == 3 else src_branch + 2
        if s1_override is not None:
            return (s1_override, s2)
        if crit_of_edge is None:
            return None
        s1 = delay_model.resolve_slots(delay_model.FOUR_DOWN_SLOTS, crit_of_edge)
        return (s1, s2)
    if src_level == 4 and src_down == 0 and (src_branch != dest_branch):
        if s1_override is not None:
            return (s1_override, 5)
        if crit_of_edge is None:
            return (0, 5)
        s1 = delay_model.resolve_slots(delay_model.FOUR_DOWN_SLOTS, crit_of_edge)
        return (s1, 5)
    return None

def level4_down_value(dest_branch, stage1_lane, stage2_lane):
    s1 = [0, 1, 0, 0]
    s2 = [0, 1, 0, 0, 0, 0]
    if stage1_lane is not None and 0 <= stage1_lane < 4:
        s1[stage1_lane] ^= 1
    if stage2_lane is not None and 0 <= stage2_lane < 6:
        s2[stage2_lane] ^= 1
    lanes = s1 + s2
    return sum((b << i for i, b in enumerate(lanes)))
_L1D_STAGE1_DEFAULT = {0: 3, 1: 6, 2: 10, 3: 18}
_L1D_STAGE1_ACTIVE = {0: 3, 1: 0, 2: 6, 3: 10}
_L1D_STAGE2_ACTIVE = 10

def level1_down(src_branch, active):
    if active:
        s1 = _L1D_STAGE1_ACTIVE.get(src_branch)
        if s1 is None:
            return None
        return s1 | _L1D_STAGE2_ACTIVE << 5
    s1 = _L1D_STAGE1_DEFAULT.get(src_branch)
    return None if s1 is None else s1

def level1_down_src5(src_branch, src_index):
    if src_index == 1:
        return 0
    return level1_down(src_branch, False)

def level1_down_src4(src_branch, src_down):
    s1 = [0, 1, 0, 0, 0]
    s2 = [0, 1, 0, 0, 0]
    if src_down == 0:
        s1[2 if src_branch < 4 else 3] ^= 1
        s2lane = 2
    else:
        s1[4] ^= 1
        s2lane = 2 if src_branch > 3 else 3
    s2[s2lane] ^= 1
    v1 = sum((b << i for i, b in enumerate(s1)))
    v2 = sum((b << i for i, b in enumerate(s2)))
    return v1 | v2 << 5

def level1_down_src3(src_branch, src_down, timed=False):
    if src_down == 0:
        s1 = 3 if src_branch < 4 else 0
        s2 = 2 ^ 1 << 2
        return s1 | s2 << 5
    lane = src_branch - 1 if timed and src_branch < 4 else 0
    s1 = 2 ^ 1 << lane
    s2 = 2 ^ 1 << (0 if src_branch < 4 else 4)
    return s1 | s2 << 5

def level3_down(dest_branch, src_level, src_branch, src_index, src_down):
    if src_level == 1 and src_down == 0:
        if src_branch >= 6:
            return None
        lanes = [0, 1, 0, 0, 0, 0, 0, 1, 1, 0]
        lanes[src_branch] ^= 1
        return sum((b << i for i, b in enumerate(lanes)))
    if src_level == 4 and src_down == 0:
        lanes = [0, 1, 0, 0, 0, 0, 0, 1, 1, 0]
        lanes[4 if src_branch < 4 else 5] ^= 1
        return sum((b << i for i, b in enumerate(lanes)))
    if src_level == 3 and src_down == 0:
        if src_branch == dest_branch:
            return None
        lanes = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0]
        lanes[0] ^= 1
        return sum((b << i for i, b in enumerate(lanes)))
    if src_level == 4 and src_down == 1:
        lanes = [0, 1, 0, 0, 0, 0, 0, 1, 0, 0]
        lanes[0] ^= 1
        lanes[6 if src_branch < 4 else 9] ^= 1
        return sum((b << i for i, b in enumerate(lanes)))
    if src_level != 5 or src_down != 1:
        return None
    lanes = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0]
    if src_branch == 0:
        if src_index >= 2:
            return None
        lane = src_index + 1
    elif src_branch <= 3:
        lane = src_branch + 2
    else:
        return None
    if not 0 <= lane < 6:
        return None
    lanes[lane] ^= 1
    return sum((b << i for i, b in enumerate(lanes)))

def level5_up_value(src_level, src_branch, src_index):
    lanes = [0, 1, 0, 0, 0, 1, 0, 0]
    if src_level != 1 or src_index != 0:
        if src_level != 3 or src_index != 0:
            if src_level != 4 or src_index != 0:
                return None
            if src_branch < 4:
                lanes[0] = 1
            else:
                lanes[7] = 1
        elif src_branch < 4:
            lanes[4] = 1
        else:
            lanes[5] = 0
    elif src_branch == 0:
        lanes[6] = 1
    else:
        lanes[src_branch] = 1 - lanes[src_branch]
    return sum((b << i for i, b in enumerate(lanes)))
_L5D_OFF_A = {5: 0, 4: 2, 2: 6, 1: 8}
_L5D_OFF_B = {5: 0, 4: 2, 2: 4, 1: 6}

def level5_down(dest_branch, src_level, src_branch, src_index, src_down):
    if src_down != 0:
        return None
    if dest_branch != 0:
        lanes = [0, 1, 0, 0, 0, 0, 1, 0, 0, 0]
        off = _L5D_OFF_A
    else:
        lanes = [0, 1, 0, 0, 0, 1, 0, 0]
        off = _L5D_OFF_B
    if src_level == 5:
        lane = src_index
    elif src_level == 13:
        d = off.get(src_branch)
        if d is None:
            return None
        lane = src_index + d
    else:
        return None
    if not 0 <= lane < len(lanes):
        return None
    lanes[lane] ^= 1
    return sum((b << i for i, b in enumerate(lanes)))
