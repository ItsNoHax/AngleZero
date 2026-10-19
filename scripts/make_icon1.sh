#!/usr/bin/env bash
# Regenerate assets/ICON1.PMF — the animated XMB icon — from assets/ICON1_source.mp4.
#
# The encoder is pspbuild's (`cargo install --locked pspbuild`). It has ffmpeg
# (with libx264, which must be installed) encode the H.264 stream and writes the PSMF container
# itself: ffmpeg can read PMF but has no muxer for it.
#
# The output is committed, so this only needs running if the source video changes.
#
# Usage: scripts/make_icon1.sh

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

SRC="assets/ICON1_source.mp4"
OUT="assets/ICON1.PMF"

[ -f "$SRC" ] || { echo "missing $SRC" >&2; exit 1; }
command -v pspbuild > /dev/null || { echo "pspbuild not found: cargo install --locked pspbuild" >&2; exit 1; }

pspbuild video icon1 "$SRC" -o "$OUT"
