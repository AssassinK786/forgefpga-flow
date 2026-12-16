# SPDX-License-Identifier: GPL-3.0-or-later

# Takes MSYS2 away from a Windows runner, then starts the bundled nextpnr-himbaechel with only its own
# folder and Windows on the PATH.
#   usage: test-package-windows.ps1 <bundled tree>
param([Parameter(Mandatory)][string]$Tree)

$ErrorActionPreference = "Stop"
if (Test-Path C:\msys64) { Rename-Item C:\msys64 C:\msys64.off }

$bin = (Resolve-Path "$Tree\bin").Path
$env:PATH = "$bin;$env:SystemRoot\System32;$env:SystemRoot"
& "$bin\nextpnr-himbaechel.exe" --version
if ($LASTEXITCODE -ne 0) { throw "nextpnr-himbaechel.exe exited with $LASTEXITCODE" }
