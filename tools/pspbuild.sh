#!/usr/bin/env bash
# Run pspbuild (github.com/ItsNoHax/pspbuild), the PSP EBOOT and XMB-media toolkit, at the
# revision pinned below. It is installed once into target/pspbuild/<rev>; bumping the revision
# installs the new one beside it.
#
#     tools/pspbuild.sh encrypt plain.EBOOT.PBP -o EBOOT.PBP
#     tools/pspbuild.sh audio snd0 --exact source.wav -o SND0.AT3
#     tools/pspbuild.sh video icon1 source.mp4 -o ICON1.PMF
#     tools/pspbuild.sh inspect EBOOT.PBP
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REV=4ecd6dd632883672231abb524b5f50baedbe1b25
ROOT="$REPO/target/pspbuild/$REV"

if [ ! -x "$ROOT/bin/pspbuild" ]; then
    echo ">> installing pspbuild $REV" >&2
    cargo install -q --locked --git https://github.com/ItsNoHax/pspbuild --rev "$REV" \
        --root "$ROOT" pspbuild >&2
fi
exec "$ROOT/bin/pspbuild" "$@"
