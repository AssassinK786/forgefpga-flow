#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Installs YoWASP's Yosys, the version pinned in .github/versions.env, and a `yosys` wrapper for it
# (the name steps.sh calls) in <bin dir>.
#   usage: install-yosys.sh <bin dir>

set -euo pipefail
BIN=${1:?usage: $0 <bin dir>}
. "$(dirname "$0")/../versions.env"

python -m pip install "yowasp-yosys==$YOWASP_YOSYS_VERSION"
mkdir -p "$BIN"
printf '#!/usr/bin/env bash\nexec yowasp-yosys "$@"\n' >"$BIN/yosys"
chmod +x "$BIN/yosys"
