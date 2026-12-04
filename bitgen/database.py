# SPDX-License-Identifier: GPL-3.0-or-later

import os
from pathlib import Path
_REPO = Path(__file__).resolve().parent.parent
FORGEFPGA = Path(os.environ.get('FORGEFPGA') or _REPO / 'db')
DB = FORGEFPGA / 'slg47910'
GRAPH = DB / 'graph.json'
if not GRAPH.is_file():
    raise SystemExit(f'no SLG47910 device database at {DB}: set FORGEFPGA to a Project-Inkwell/forgefpga-db checkout')
