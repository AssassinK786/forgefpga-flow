# SPDX-License-Identifier: GPL-3.0-or-later

import os
import re
from bitgen.database import GRAPH

def formula_bit_27_14(port):
    return 1 if port % 3 == 2 or port in (7, 10) else 0
