# Assets

XMB presentation and music. Cars have their own pipeline; see [Cars](cars.md).

## Layout

```
assets/
  ICON0.png, PIC1.png   XMB icon and background
  PIC0.png              XMB info panel, drawn over PIC1
  ICON1.PMF             XMB animated icon (generated, committed)
  ICON1_source.mp4      animated icon source
  SND0.AT3              XMB music, looping (generated, committed)
  SND0_source.wav       music source
  configs/*.toml        car configs (committed)
  compiled/*.azcar      compiled cars (committed)
  source/*.glb          car source models (not in git)
```

## XMB slots

Configured in `Psp.toml` and packed into the EBOOT by `cargo psp`.

| Slot | File | Format |
|---|---|---|
| `ICON0` | `assets/ICON0.png` | 144 × 80 PNG, 24-bit RGB |
| `PIC1` | `assets/PIC1.png` | 480 × 272 PNG, 24-bit RGB |
| `ICON1` | `assets/ICON1.PMF` | 144 × 80 H.264 PMF, 29.97 fps, 4.8 s seamless loop |
| `PIC0` | `assets/PIC0.png` | 310 × 180 PNG, 32-bit RGBA |
| `SND0` | `assets/SND0.AT3` | ATRAC3 LP4 (66 kbps), 44.1 kHz stereo, RIFF |

ICON0 and PIC1 must have no alpha channel; some firmwares and packers reject it. PIC0 keeps its
alpha: it is an overlay, and the slot is meant to be transparent. To convert RGBA art:

```bash
magick in.png -background black -alpha remove -alpha off -define png:color-type=2 out.png
```

To list what a built EBOOT actually contains, and check its PNG sections' sizes and alpha:

```bash
tools/pspbuild.sh inspect target/mipsel-sony-psp/release/angle-zero.EBOOT.PBP
```

It prints each section's offset, size and kind, a `WARNING:` line for a PNG that is the wrong size
or has transparency, and the `SND0.AT3` and `DATA.PSP` details.

## Animated icon

The XMB plays `ICON1.PMF` in place of `ICON0` while the game is selected. `ICON1_source.mp4` is
its source: 144 frames at 29.97 fps, two passes of a 2.4 s animation, so it loops without a seam.

```bash
scripts/make_icon1.sh
```

The script needs `ffmpeg` with `libx264`. ffmpeg can read PMF but cannot write it, so
[`pspbuild`](https://github.com/ItsNoHax/pspbuild) has ffmpeg encode the H.264 stream and writes
the container itself; its [VIDEO.md](https://github.com/ItsNoHax/pspbuild/blob/main/docs/VIDEO.md)
lists the format rules. Its muxer is a port of the Python one this project used before, and
reproduces that script's output byte for byte; SSB64PSP's icons made that way animate on a PSP
Slim with firmware 6.61.
ffmpeg decoding the result does not prove the XMB will play it: the console's decoder is stricter,
and only a physical PSP shows the animation.

```bash
ffprobe -v error -count_frames -show_entries stream=profile,level,nb_read_frames assets/ICON1.PMF
```

## Music

`SND0_source.wav` is a 20 s seamless loop (144 BPM, Am–F–C–G), 44.1 kHz 16-bit stereo. Do not
fade or trim the ends.

```bash
scripts/encode_music.sh
```

The script encodes with [`pspbuild`](https://github.com/ItsNoHax/pspbuild), run through
`tools/pspbuild.sh`, which installs the pinned revision into `target/` on first use. It needs
nothing installed beyond cargo. `--exact` makes it fail rather than cut or change the source, and
the result replaces `assets/SND0.AT3` only if `pspbuild audio inspect --strict` passes, so a file
with any warning, a missing loop point included, is never written.

### XMB requirements

ffmpeg can decode ATRAC3 but not encode it. A playable, looping `SND0.AT3` must have:

| Property | Required |
|---|---|
| Container | RIFF/WAVE: `fmt `, `fact`, `smpl`, `data` |
| Mode | LP4: 66144 bps, block align 192, joint stereo (LP2 is unproven) |
| `bands_coded` per frame | 3 bands (first frame byte `A2`); a frame coding four (`A3`) makes the XMB silent |
| Loop | `fact` = (loop length, 1024) and a `smpl` loop from 1024, forever. Without both, the XMB plays the track once and stops; `smpl` alone plays nothing |
| Length | at most 55 s |

pspbuild low-passes the source at 15.5 kHz, since the fourth band, where anything higher would go,
is never coded. The loop is exactly the source's length, so the source must be a seamless loop.
Its [AUDIO.md](https://github.com/ItsNoHax/pspbuild/blob/main/docs/AUDIO.md) has the evidence for
each rule.

Check a file, or the copy inside a built EBOOT:

```bash
tools/pspbuild.sh audio inspect --strict assets/SND0.AT3
tools/pspbuild.sh inspect target/mipsel-sony-psp/release/angle-zero.EBOOT.PBP
```

Both end with a verdict; `--strict` makes any difference from the profile above a failure.

### Debugging playback

A `devtools` build tests the file with the console's own decoder at boot and writes
`ms0:/ANGLEZERO/ATRAC.TXT` (`src/psp/atractest.rs`). Healthy output:

```
sceAtracSetDataAndGetID 2 (0x00000002)
bitrate rc 0 value 66
decode rc 0 (0x00000000) samples 955
first frame peak 25084
```

A file can pass this and still be silent in the XMB. Comparing byte-for-byte against a `SND0.AT3`
from a game whose music plays is the most reliable check.

## Art direction

Night touge: moonlit ridge road, sodium lamp pools, red tail-light smear on the apex.

| Use | Colour |
|---|---|
| Sky | `#04060e` → `#132247` |
| Moon | `#e8efff` |
| Sodium lamps | `#ffc478` |
| Tail lights | `#ff3a3a` |
| Accent | `#ff783c` |

Wordmark in a bold condensed grotesque with added tracking; "SEKIRA PASS" subtitle at 6.5 px on the
icon.
