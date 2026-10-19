#!/usr/bin/env bash
# Regenerate assets/SND0.AT3 — the XMB background music — from assets/SND0_source.wav.
#
# ATRAC3 is Sony's codec and nothing packages an encoder for it: ffmpeg knows the format but
# ships decoders only. The encoder here is pspbuild's (`cargo install --locked pspbuild`). It writes what the XMB needs: RIFF/WAVE, LP4 (66 kbps) joint stereo,
# three QMF bands per frame (the XMB is silent on a frame that codes four), and `fact` and `smpl`
# chunks so the music loops rather than stopping after one pass. --exact makes it fail rather than
# cut or otherwise change the source, a seamless loop whose seam any change would break. The result
# is then checked strictly, warnings included: a missing loop point is only a warning, and it is
# the fault the loop chunks exist to fix. The output is replaced only once it passes.
#
# The output is committed, so this only needs running if the source loop changes.
#
# Usage: scripts/encode_music.sh

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

SRC="assets/SND0_source.wav"
OUT="assets/SND0.AT3"

[ -f "$SRC" ] || { echo "missing $SRC" >&2; exit 1; }
command -v pspbuild > /dev/null || { echo "pspbuild not found: cargo install --locked pspbuild" >&2; exit 1; }

TMP="$(mktemp --suffix=.AT3)"
trap 'rm -f "$TMP"' EXIT
pspbuild audio snd0 --exact "$SRC" -o "$TMP"
pspbuild audio inspect --strict "$TMP" > /dev/null
chmod 644 "$TMP"
mv "$TMP" "$OUT"
echo "$SRC -> $OUT"
