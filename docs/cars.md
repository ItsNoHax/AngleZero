# Cars

Cars are compiled offline from glTF models into `.azcar` files. The host does all the expensive
work (parsing, visibility, decimation, texture packing); the PSP validates the file once and hands
its buffers to the GE. Adding a car requires no Rust changes.

```
assets/source/bmw_3-series_e36.glb   source model, unmodified, not in git
assets/configs/bmw_e36.toml          what the compiler cannot measure
assets/compiled/bmw_e36.azcar        compiled car, committed
```

## Adding a car

```bash
# 1. List compiled cars and source models without a config.
scripts/cars.sh list

# 2. Inspect the model. Reports only; converts nothing.
cargo run --release -p anglezero-asset -- inspect assets/source/your_car.glb
cargo run --release -p anglezero-asset -- inspect --deep assets/source/your_car.glb

# 3. Write assets/configs/your_car.toml (start with `name` and `source`).

# 4. Compile and read the report.
scripts/cars.sh build your_car

# 5. Render the result and its silhouette.
cargo run --release -p anglezero-asset --bin azview -- \
    assets/compiled/your_car.azcar /tmp/car.png --yaw 210 --pitch 14 --dist 6
cargo run --release -p anglezero-asset --bin azview -- \
    assets/compiled/your_car.azcar /tmp/sil.png --silhouette --yaw 270 --pitch 6

# 6. Check lamps and silhouette coverage across the fleet.
scripts/lights_check.py
scripts/silhouette_check.py
```

Steps 2–5 usually take several iterations. The `/add-car` Claude Code skill automates the loop.

Copy the result to `PSP/GAME/AngleZero/CARS/` on the memory stick. The title screen lists every
`.azcar` found there, sorted by filename.

## Limits

| Limit | Value | Enforced by |
|---|---|---|
| File size | 1.25 MB (`azcar::MAX_CAR_BYTES`) | Compiler refuses to write larger files |
| Cars on the stick | 128 (`catalogue::MAX_ENTRIES`) | Catalogue |
| Cars in memory | 1 displayed + 1 loading | Car arena, `src/psp/car.rs` |

Current cars are 0.7–1.0 MB. Load time is the practical cost: a car streams in 32 KB chunks,
one per frame (~29 frames on hardware).

## Inspecting a source model

`inspect` reads accessor bounds only and runs in milliseconds. Check:

| Question | How to tell | Fix |
|---|---|---|
| Units | Report guesses from the bounding box. A 0.04-unit-long car is in centimetres | `scale` |
| Facing | Not derivable from bounds. Headlights should be at +Z | `[spawn] yaw = 180` |
| Wheels | Four similar parts at mirrored X and two Z stations | `[wheels] match` |
| Part structure | One node per part, or one merged mesh per material | Handled automatically; merged wheels are split geometrically |
| Lattices (grilles, meshes) | More vertices than triangles | `[reduce.parts]` |

A car facing backwards looks correct on the title screen and wrong from the chase camera. Wheels
are classified after `[spawn] yaw` is applied, so the steering wheels are always the headlight end.

`inspect --material <name>` lists every part using a material, with node names, bounds and source
UV ranges.

## Configuration

Only configure what the compiler cannot measure. Most cars need `name`, `source`, `scale`,
`triangles`, `lods` and `[wheels] match`.

```toml
name = "Abarth 500"
source = "2014_abarth_500_1.4_16v.glb"
scale = 100.0
triangles = 24000
lods = [3000, 1200]
silhouette = 1400

[wheels]
match = ["Abarth_500_2014_Wheel"]

[reduce]
drop = ["Base_Geo_lodA_Base_Geo_lodA"]   # display plinth
```

### Top level

| Key | Default | Description |
|---|---|---|
| `name` | required | Title-screen name (shown uppercase) |
| `source` | — | Model filename in `assets/source/`. Used by `scripts/cars.sh`; `convert` rejects a mismatch |
| `scale` | 1.0 | Uniform scale to metres |
| `triangles` | 10,000 | LOD0 budget. All current cars use 24,000 (one uses 32,000) |
| `lods` | `[]` | Coarser budgets, nearest first. Current cars use `[3000, 1200]` |
| `silhouette` | 1,000 | Silhouette triangle budget, not counting its wheels. Raise for a car with a big aero kit |

### `[spawn]`

| Key | Description |
|---|---|
| `yaw` | Degrees about Y for a model not facing +Z |
| `offset_x`, `offset_y`, `offset_z` | Shift after grounding and wheelbase centring. Rarely needed |

### `[wheels]`

| Key | Description |
|---|---|
| `match` | Node-name fragments identifying wheel parts (tyre, rim, disc, caliper), matched on node and parent; a rim nested deeper is taken in if it sits centred in a found wheel |
| `radius` | Override the rolling radius measured from the hub height |
| `[wheels.front_left] node` (and `front_right`, `rear_left`, `rear_right`) | Name one corner explicitly |

### `[reduce]`

Weights multiply a category's share of the triangle budget.

| Key | Default | Description |
|---|---|---|
| `body`, `window`, `tyre`, `chrome` | 1.0 | Category weights |
| `interior`, `light`, `wheel` | tuned defaults | Category weights; `wheel` stacks on top of the part's category |
| `trim` | unset | Weight for chrome that is not on a wheel, in place of `chrome`. Rims keep `chrome × wheel` |
| `drop_hidden` | true | Drop parts the visibility sweep never sees |
| `drop` | `[]` | Node-name fragments to remove entirely |
| `two_sided` | `[]` | Node-name fragments to draw two-sided whole, when the sweep leaves a needed back face culled |

`[reduce.parts]` weights individual parts by node-name fragment (matched against node and parent,
case-insensitive; matches multiply):

```toml
[reduce.parts]
"amdb11_brakedisc" = 0.4
"amdb11_rim" = 6.0
```

### `[materials]`

| Key | Description |
|---|---|
| `body`, `window`, `tyre`, `interior`, `light`, `chrome` | Material-name fragments forcing a category |
| `palette` | Materials whose texture is a swatch palette; sampled at compile time into vertex colours |
| `[[materials.colour]]` | Override a material's colour (see below) |
| `[[materials.lift]]` | Brighten a material's image, optionally inside a UV box (see below) |

```toml
[[materials.colour]]
match = ["material"]              # material-name fragments
rgb = [185, 188, 196]             # sRGB 0–255
flat = true                       # optional: discard the texture
inside = { min = [-0.06, 0.57, 2.12], max = [0.06, 0.70, 2.30] }   # optional: car-space box
```

`[[materials.lift]]` multiplies the texels of a material's image, as stored (sRGB), clamped at
white: `by = 3` takes 38 to 114. For chrome a model makes from a dark base colour and a high
metalness, which the renderer, drawing base colour only, shows dark. `uv` limits it to a box of the
source image (0–1, V down), read off the image, so lamp detail in the same image is not lifted. The
image's tile is shared, so any other material over the same image is lifted too; the report says so.

```toml
[[materials.lift]]
match = ["LightA"]
by = 3.0
uv = { min = [0.0, 0.37], max = [0.27, 0.70] }   # optional
```

`inside` uses compiled car space (metres, Y up, Z forward, wheels on the ground), the same as
`azview --look`. Vertex colours interpolate across triangles, so make the box tighter than the
feature and constrain it on the axis that separates it from its neighbours.

### `[lights]`

| Key | Default | Description |
|---|---|---|
| `enabled` | true | `false` removes all lamps |
| `steer` | false | Headlights turn with the front wheels |
| `range` | 40 | Headlight throw, m |
| `spread` | 3.8 | Beam half-width where it lands, m |

Per-lamp tables: `headlight_left`, `headlight_right`, `tail_left`, `tail_right`, `brake_left`,
`brake_right`, `reverse_left`, `reverse_right`.

| Key | Description |
|---|---|
| `node` | Node-name fragment for the lens. Position and size are still measured |
| `at` | `[x, y, z]` placement when the model has nothing to point at |
| `radius` | Glow radius, m |
| `color` | `[r, g, b]` |
| `intensity` | Brightness multiplier |

```toml
[lights.headlight_left]
node = "HL_Glass_ONM"
[lights.headlight_right]
node = "HL_Glass_ONM"
```

The same fragment for both sides is normal; parts are split at the centreline first. `node` matches
parts in any category.

### `[handling]`

Omitted keys use the game's reference car.

| Key | Unit |
|---|---|
| `mass` | kg |
| `inertia` | kg·m² (derived from mass if omitted) |
| `front_axle`, `rear_axle` | m from centre of mass |
| `engine` | N at full throttle from rest |
| `top_speed` | m/s where drive force has tailed off |
| `brake` | N |
| `steer_lock` | rad at standstill |
| `grip` | multiplier; < 1 slides earlier |

## Compiler

### Pipeline

1. **Load and weld.** Vertices weld on position, colour and UV. Exact duplicate triangles with the
   same winding are removed (they create non-manifold edges that block decimation). Reversed
   duplicates are kept; they are intentional two-sided sheets.
2. **Categorise** materials into `body`, `window`, `tyre`, `interior`, `light`, `chrome` by
   keyword match on material and node names. A material flagged `BLEND`/`MASK` is only sorted as
   glass if its texels say so (see **Blend flags**), and inside a wheel the tyre is whatever
   reaches the outer radius (see **Wheels and camber**).
3. **Visibility sweep.** 72 viewpoints. A coarse 128 px pass measures each part's screen share; a
   512 px pass decides whether a part exists at all and whether culling it opens holes.
   A part the sweep never sees is dropped, unless it is the car's underside (see **Underside**).
   This sweep and the silhouette's run their views across every core (`visibility::sweep`). The
   per-thread results are merged only by union or integer sum, so the output is byte-identical
   whatever the thread count. A car compiles in 2–3 s and the whole fleet in about a minute; on
   one core it was about 14 s a car, three quarters of it in these sweeps.
4. **Rejoin split parts.** Within a draw-call bucket, parts with the same material and parent node
   whose shared border is at least 40 % of the smaller one's edge are merged into one part before
   welding. Exporters split a primitive at 65k vertices (RAV4 paint) or write one surface as two
   primitives (Lada tread); decimated apart, the shared border opens into see-through slivers.
   The joined part's pixels are summed, its `[reduce.parts]` weight is the pixel-weighted mean,
   and it is two-sided if any half was. The report prints a `Rejoined:` line when this happens.
5. **Allocate** the budget by measured pixels × category weight × part weight.
6. **Decimate** each part to its share with meshoptimizer's attribute-aware simplifier. At LOD0 a
   tyre's bead may be held still where it meets the rim (see **Tyre bead**).
7. **Build LODs, silhouette, texture atlas and lamp records**, then write the file.

### Budget allocation

- **Two passes.** Parts that stop short of their share (the simplifier cannot improve them further)
  are pinned at what they used; the surplus goes to parts limited by their target.
- **Mirrored corners are averaged** before allocation, so four wheels get equal shares despite the
  sweep seeing the near side more.
- **5 % tolerance** on "filled its share", because mirrored geometry decimates in slightly different
  orders.
- **Pins are levelled per category** at the best any corner reached, so one wheel stopping early
  does not cap its mirror images.

### Error threshold

The simplifier's "free" error limit is `min(5 mm, 0.2 % of the part's extent)`. A flat absolute
limit erased badges and small trim entirely.

### Decimation fallbacks

meshoptimizer's `Prune` removes whole disconnected components and can empty a part made of many
small shells. When it does, the part is simplified again without pruning. Vertex clustering
(`simplify_sloppy`) is a last resort only at LOD0; see **Levels of detail** for the coarse levels.

### Tyre bead

A tyre and its rim are separate parts whose surfaces overlap by a few millimetres at the lip, and
each is decimated on its own, so collapsing either edge opens hairline light lines or puts tyre
shards over the lip (the Lada's lip overlaps its bead by about 8 mm). At LOD0, tyre vertices within
5 mm (`BEAD_LOCK`) of another part of the same wheel are locked, so they are neither moved nor
collapsed. Nothing is split. The lock applies only when:

- the locked vertices reach at least half-way round the axle (`BEAD_RING`). A few vertices near a
  spoke are not a bead, and locking them only reorders the collapses (on the E36 that put new
  shards over the lip);
- the tyre's target is at least 4× the locked count (`BEAD_LOCK_SHARE`). A rim that sits close to
  the whole bead locks a third of the tyre and starves the tread (RAV4: 982 → 483 triangles).

On the current fleet this holds the Lada, 350Z, AE86 and Golf R32. `AZ_PARTS=1` prints `LOCK`
lines with the count and coverage for every tyre part that has vertices near its rim.

### Back-face culling

The GE culls back faces and source models' `doubleSided` flags are unreliable. The 512 px sweep
renders each view culled and unculled, and marks triangles whose culling exposes something behind
them. A part is drawn with culling off (`MESH_TWO_SIDED`) when more than `TWO_SIDED_SHARE` (15 %)
of its triangles are marked.

Parts are never split into culled and unculled pieces: decimating the halves independently opens
cracks along the seam.

### Levels of detail

| Level | Used from | Budget (typical) |
|---|---|---|
| LOD0 | 0 m | 24,000 |
| LOD1 | 18 m | 3,000 |
| LOD2 | 45 m | 1,200 |

Each level is decimated from the welded original, not from the level above, and is held to its
budget. The coarse levels are built by `compile::spend_coarse`, not by LOD0's allocator:

- **Draw calls** share the budget by pixels × category weight, to the power 0.8, and a wheel's
  draw call, where the wheels are not generated, may claim at most 1/40 of the level. The category weight is the default times the
  square root of the config's ratio to it (`COARSE_WEIGHT_POWER`): config weights are tuned for
  LOD0, and taken whole the E36's `chrome = 12` gave its rims more of LOD1 than its body, and
  `interior = 2.0` gave the NSX's and RX-7's cabins a fifth of LOD2.
- **Parts** within a draw call share it by measured pixels to the power 0.6, which keeps the order
  and narrows the gap, so floors, grille backings and bumper centres (undercounted by a sweep that
  mostly sees tops and sides) keep enough to stay closed. When the per-part floor (2 triangles)
  adds up to more than the draw call has, the least-seen parts are left out rather than every part
  being pinned at the floor. LOD0's allocator pinned them all, which is why the M5 wrote 4,106 and
  2,976 triangles against 3,000 and 1,200 with its paint shell at four triangles.
- **The cabin's ceiling is lowered by a pixel**, so a headliner moved by decimation does not come
  up through the roof (the Delta's LOD2 roof drew black).
- **Collapse error is capped at one pixel** at the level's distance (7.6 cm at 18 m, 19 cm at
  45 m, from the 60° field of view over 272 lines). An open limit let pruning remove door skins and
  bonnets whole.
- **Clustering** (`simplify_sloppy`) is the fallback when collapse stalls, which on large parts it
  usually does (a border loop can shrink but not close). Its triangles that bridge atlas islands get
  the texture's local colour baked into their vertices and sample a white texel, instead of
  stretching the atlas. A clustered part is drawn two-sided.
- **Stalled parts are judged.** When collapse stalls, three answers are compared: collapse at a
  looser limit (2–16 pixels), clustering, and leaving the part out. Each is scored on a half-pixel
  grid at the level's distance two ways: by its outline against the part's own over nine
  projections (`simplify::coverage_difference`), and in place (`simplify::Scene`) — against LOD0's
  whole car (glass and wheels left out) from thirteen directions at or above the car, counting the
  cells the part was frontmost in and the answer leaves empty, and the cells the answer covers
  more than a cell in front of the rest. The in-place count weighs 1.8 to one
  (`JUDGE_IN_PLACE`); the lowest total is kept, and an answer within 10% of the best that spends
  more triangles is preferred to it (`JUDGE_TIE`). The outline alone left the S14's headlamp
  surround and the S15's intake backing out, their clustered spill being almost all behind the
  paint; in place alone, parts hidden at LOD0 behind something the level coarsens (the 720S's
  second paint shell, the Charger's grille surround behind a black grille that is twelve triangles
  at LOD2) were misjudged. The Charger's grille surround is still left out, so the grille behind
  it shows. A part left out hands its share back to its draw call, which is shared again.
- **Coarse parts are relit from their own faces.** A welded vertex's light averages every face
  that met there, so the corner vertices a coarse level keeps carry the grey of a panel edge and
  spread it across the panel; white bonnets and flanks drew grey. Collapsed parts take the light of
  their area-weighted face normals; clustered parts, whose faces flip, keep the brighter of old and
  new.
- **The level is held to its budget.** If what the parts return adds up to more than the level, it
  is built again asking for less by the overshoot.
- **Wheels are generated**, not decimated: a drum at the rolling radius and width, 16 sides at
  LOD1 and 10 at LOD2, with a painted face. LOD0's wheel is rasterised face on, from outside,
  textured, and the face is cut into rings and sectors each drawn in the lit mean of what LOD0
  shows there (a cell with nothing of the wheel in it is the dark of the arch). LOD1 has three
  rings (hub, spokes, lip) of 16–24 sectors, the count a multiple of the spoke count found from
  the strongest harmonic round the spoke ring, and the phase the one that separates them most;
  LOD2 has one ring of 10. The model's rim used to be kept and decimated at LOD1, but at a
  fortieth of the level it clustered into a pale blob on most cars (Golf R, 350Z, Xsara, S15, E30),
  and a one-piece wheel got a flat disc. The tyre colour is the mean of the cells tread-reaching
  parts win. A level too small to spend a third of itself on the wheels, or an atlas with no white
  tile, keeps the decimated wheels.

`AZ_PARTS=1` prints every coarse part's target and result, marks the ones that were clustered or judged out, and prints a `JUDGE` line with each stalled part's candidates.

### Wheels and camber

Wheel radius comes from hub height above the ground. Camber is measured from the heaviest part of
the wheel (the axle is the smallest eigenvector of the vertex covariance), wheel vertices are
stored upright, and the angle is stored in `WheelDef::camber`. The renderer applies steer, then
camber, then spin.

**Which parts are the tyre** is decided by geometry, not by triangle count (`wheels::rubber_of`).
Radii are measured about the axle (the wheel's thinnest dimension) from the centre of the
assembly. A part that reaches 90 % of the wheel's outer radius (`RUBBER_REACH`) is tyre, however
many parts the tyre is cut into: one ring, a tread band and its block patch (Lada), or 25 slabs
and two sidewalls (M5, RS6, EK9). Rim lips in this fleet reach 0.58–0.85, rubber 0.91–1.0. A
part that stops short of that, such as an inner bead shell (720S and R34 `TireBlur`, 0.81–0.83), is
also tyre when it wears a material that only rubber wears and never reaches inside 70 % of the
radius (`BEAD_BAND`). A one-material wheel (M5) gets no bead rule, so its rim barrels stay chrome.
Everything else in the wheel is `chrome`. `[materials] tyre` / `chrome` still override.

**Rims nested deeper than the parent.** `[wheels] match` is checked against a part's node and
parent. After the wheels are found, a part whose grandparent or any higher ancestor matches is
taken into a wheel if it lies inside that wheel's box (padded by a tenth of its size) and is
centred on its axle (`wheels::adopt_nested`). This takes the NSX's `off1_`/`off2_` and the S14's
`Rim_C1`/`Rim_B_1` rims with no extra patterns. Callipers nested the same way (Murciélago) sit off
the axle and stay in the body, so they do not spin.

### Blend flags

A material flagged `BLEND` or `MASK` with a base-colour alpha of 1 and an image is checked against
its own texels (`opacity.rs`): four samples per triangle, weighted by area, at the UVs its parts
use. If at least 95 % of that surface samples alpha ≥ 230 (`OPAQUE_SHARE`, `OPAQUE_TEXEL`), and
neither the material name, the node nor the parent says glass (the `window` words), the flag is
ignored and the part is sorted by the remaining rules as if it were opaque. For such a material a
name outranks an emissive factor, so a cabin with backlit dials is `interior`, not `light`. The
report gives these parts the reason "blends, but its texels are opaque".

This restores the cabins of the EK9, Mini and Charger, and covers the interiors that nine configs
name by hand. The Civic EJ's cabin comes back too, but its material samples the swatch strip of a
label sheet and needs `[materials] palette`; until then it draws striped. Glass is unaffected: untextured lenses (`red_glass`, alpha 0.25) are never
measured, and the fleet's textured windows sample 0–27 % opaque. Engine bays whose alpha has a
band of half-transparent texels (RX7 84 %, Murciélago 72 %) stay in `window`; a config still has
to name those. A material with no name to go on lands in `body`.

### Underside

The visibility sweep looks from +4° to +34°, so a floor pan covered by the cabin floor owns no
pixels. A part the sweep calls hidden is kept when all of these hold (`visibility::underside`):
it lies inside the plan footprint of the parts the sweep did see and does not reach below them (a
plinth or ground plane does), its lowest point is in the bottom third of the car's height, and a
second sweep from below (−4°, −16°, −34°, 256 px, opaque parts only) gives it at least 1 % of
everything seen from there. That sweep runs only when some hidden part passes the plan and height
tests. A kept part has no pixels, so it costs only the 4-triangle part floor and stays out of the
silhouette. On the fleet this keeps the Golf R32's floor pan (71 triangles) and the 350Z's chassis
tray (14); bolts and brackets behind wheels own a few hundredths of a percent and are still
dropped. The report says `N of them (T triangles) kept anyway: they are the underside`.

### Lights

Lamp position and size come from the **mean and spread** of each lens's vertices, not a bounding
box. Each corner is split into connected lenses first; the lamp is the lens with the most geometry.

A lens's kind comes from its name where clear, otherwise from which end of the car it is on, and
the config overrides both.

Detection prefers no lamp to a wrong lamp:

- Lenses on the centreline are ignored.
- Unpaired lamps are ignored.
- A left/right pair must mirror; otherwise both positions are reported and neither is used.
- Brake lamps are never inferred. Unnamed brake lamps fall back to tail lamps lit brighter.

**Reversing lamps** are derived when a car has tail lamps and no named reversing lamps: 0.85 × the
tail lamp's distance from centreline, same height, 4 cm further back, radius 0.16 m. These values
come from the one model (E39) that names its reversing lenses. Config entries override them.

Lit lens colour is scaled so its brightest channel reaches full brightness. Neutral (grey or white)
surfaces keep their authored brightness.

Lamps are transformed by the car's full yaw, pitch and roll. Glows sit 3 cm proud of the lens and
use `sceGuDepthOffset` to stay in front of the body.

Runtime cost: two additive draw calls per frame for all cars. Beams are drawn within
`lights::BEAM_FAR` (70 m), glows within `lights::LAMP_FAR` (330 m). In PPSSPP's software
rasteriser, glows cost ~13 ms and beams ~7 ms per frame for one car, almost entirely fill;
hardware figures may differ.

### Silhouette

A flat stand-in drawn while the car loads. It is stored immediately after the 112-byte header so
the first chunk contains it.

- Built from every part except the wheels', whatever its category, excluding parts the sweep
  never saw. Wings, splitters and skirts are often `chrome`, and a cabin can be `window` or
  `interior` depending on the config, so a category list lost aero kits and made the silhouette
  depend on how the cabin was categorised.
- Welded on position (5 mm) into one mesh.
- **Hidden surfaces are removed** before and after simplifying: the shell is rendered flat and
  unculled from 264 directions all round (768 px), and a triangle that is never the nearest
  surface is dropped. Seats behind glass, inner skins and floor pans cost nothing.
- **Simplified by half-edge collapse under plane quadrics** (`simplify::collapse`), with no
  topology kept, so a collapse may run one part into another. Open edges and folds sharper than
  about 78° are held by extra planes, which keeps thin parts — wing blades, fins, splitter
  lips — at their full extent. Vertex clustering, used before, snapped the shell to a uniform
  grid of about 25 cm at this budget and lost everything thinner than a cell.
- Wheels are generated 12-sided cylinders at the measured radius.
- `silhouette` is the triangle budget for the shell. The default suits the fleet. The NSX, M5 and
  Abarth carry 1,400 from when the budget set the clustering grid; only the NSX, for its aero kit,
  still measurably gains from it (1.1% mean missing at 1,000, 0.2% at 1,400).

Typically 13–17 KB per car at the default budget, about 20 KB at 1,400; the console draws it
from the first 32 KB chunk, header included. `scripts/silhouette_check.py` measures how much of
each car its silhouette fails to cover. Cars compiled before silhouettes existed load without one.

### Texture atlas

One 256 × 256 texture per car. The grid has one tile per source image, shared by every material
that samples it, plus one shared tile holding a texel per flat colour, and is the smallest square
that fits. Each tile has a one-texel gutter so the car can be sampled bilinearly. The report line
says how many tiles and how wide the grid is.

- The geometry is built against a second, per-material layout (one tile per textured material,
  as the packer used to lay it out), and UVs are moved into the shipped layout only as the file is
  written. The weld and the simplifier read the UVs, and building in the shared layout changed
  which triangles survive on every car with a shared image, so packing never changes geometry.
- A material named `flat` or `palette` gives up its use of an image; another material over the
  same image keeps the tile.

- Untextured materials sample white, so vertex colour alone determines their appearance.
- UVs outside [0, 1] are clamped.
- `convert --atlas out.png` writes the atlas for inspection.

## `azview`

Renders a compiled car with the console's rules: opaque then blended meshes, per-mesh culling,
16-bit depth over 0.4–2400 m, bilinear textures.

```bash
cargo run --release -p anglezero-asset --bin azview -- <car.azcar> <out.png> [options]
```

| Option | Description |
|---|---|
| `--yaw`, `--pitch`, `--dist`, `--fov` | Camera (defaults 210°, 14°, 7 m, 45°) |
| `--look x,y,z` | Orbit target in car space |
| `--size WxH` | Output size (default 960x640) |
| `--lod N` | Level to draw |
| `--only <name>`, `--hide <name>` | Filter by material or mesh name fragment |
| `--mesh N` | Draw only mesh N (repeatable) |
| `--by-mesh` | Colour by mesh |
| `--no-cull` | Disable culling. Anything that appears is being culled away |
| `--no-tex` | Vertex colour only |
| `--white` | Pale background, to tell black parts from holes |
| `--lamps`, `--lamp <kind>` | Draw lamp glows (all, or `headlight`/`tail`/`brake`/`reverse`) |
| `--silhouette` | Draw the silhouette instead |

### Golden renders

`scripts/car_goldens.py` renders every car (or the ones named) with `azview` on a fixed grid —
eight headings × five heights from −35° to 80° — for LOD0, every lower level the file carries, and
the silhouette. Output goes to `captures/goldens/<car>/`:

| File | Contents |
|---|---|
| `lod0.png`, `lod1.png`, … `sil.png` | Contact sheet per variant; headings across, heights down |
| `detail.png` | Each wheel in place and alone, cabin through the glass, `--only interior`, `--no-cull` and `--no-tex` views |
| `match_<variant>.png` | Variant over LOD0 per view: red = LOD0 draws and the variant does not, blue = the reverse |
| `match.txt` | Mean and worst missing fraction per variant |

The whole fleet takes about 80 seconds. `--out DIR --compare REF` renders into `DIR` and lists
every view that differs from `REF`, writing a `_diff.png` beside each. Render the previous
commit's `.azcar` files into one directory and the current ones into another to tell a
regression from an old fault.

## Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| Car is huge or tiny | Wrong units | `scale` |
| Car drives backwards | Model faces −Z | `[spawn] yaw = 180` |
| No headlights | Lenses categorised as glass, or unpaired | `[lights.headlight_*] node` |
| Lamps on the wrong panel | Detector picked the wrong lens | `[lights]` entries; check with render mode 15 |
| Part missing entirely | Dropped by visibility sweep (see `Visibility:` in the report). Floor pans seen only from below are kept automatically (**Underside**) | `drop_hidden = false` to confirm; `[reduce.parts]` |
| Cabin or engine bay empty, or drawn as glass | Material flagged `BLEND`. Automatic when ≥ 95 % of its surface samples opaque texels (**Blend flags**); below that it stays glass | `[materials] interior = [...]`, plus `[reduce] interior` |
| Rim stays still while the tyre turns | Rim nested below the node `match` names. Automatic when it is centred in a found wheel (**Wheels and camber**) | Add its node to `[wheels] match` |
| Rim drawn as tyre, or tread starved as wheel hardware | Tyre picked wrongly. Now by outer radius, not by weight | `[materials] tyre` / `chrome` |
| Grille or mesh is a flat slab | Lattice lost the allocation | `[reduce.parts]` weight |
| Wheel is a disc, no spokes | Brake hardware behind the spokes took the share | Weight the rim up and hardware down, or `drop` it |
| Alloy cuts through tyre | Tyre starved (often by a high `chrome` weight) | Lower `chrome`, raise `tyre`/`wheel` |
| Body trim, grille or ducts collapse, but raising `chrome` bloats the rims | `chrome` weights rims too | `[reduce] trim` for the body's chrome; then `[reduce.parts]` inside the call |
| Chrome trim or lamp bezel draws dark | Model makes chrome with metalness; renderer draws base colour only | `[[materials.lift]]` with a `uv` box on the dark region |
| Category warning persists at high triangle counts | Source geometry problem, not budget | Accept or fix the model |
| Wrong colour on one material | Model is wrong | `[[materials.colour]]` |
| Colour flips when atlas changes | Texture is a matcap | `[[materials.colour]]` with `flat = true` |
| Adjacent colours bleed together | Texture is a swatch palette | `[materials] palette` |
| Fine texture detail is blocky | Too few texels | Check the atlas with `--atlas` |
| Car renders as stray pixels | Renderer, not asset (see [PSP notes](psp-notes.md)) | — |

To find which material owns a surface, paint a candidate an unmistakable colour and recompile:

```toml
[[materials.colour]]
match = ["candidate_material"]
rgb = [255, 0, 255]
```

## Benchmarking

Render modes 13 and 14 draw four and eight different cars (see
[Diagnostics](diagnostics.md#render-modes)):

```bash
scripts/psp_glitch.py --node 1200 --burst 60 --frames 12 --mode 14 --label eight-cars
```

Vertex and draw-call counts in the trace are exact. PPSSPP timings are only useful relative to each
other; use the on-device `CAR` and `US` counters for real figures.

## Licences

Source models are not in git. The credit line is read from each model's `asset.extras` and drawn on
the title screen, so attribution ships inside every `.azcar`.

| Car | Model | Author | Licence |
|---|---|---|---|
| BMW 3-Series E36 | [Sketchfab](https://sketchfab.com/3d-models/bmw-3-series-e36-street-13d0a12ecda04317b96ce1e618300412) | [Black Snow](https://sketchfab.com/BlackSnow02) | CC-BY-4.0 |
| BMW 5-Series E39 | [Sketchfab](https://sketchfab.com/3d-models/bmw-e39-free-531a5a93da5d493d9918eb36f011c20d) | [Black Snow](https://sketchfab.com/BlackSnow02) | CC-BY-4.0 |
| Mercedes-Benz 190E (W201) | [Sketchfab](https://sketchfab.com/3d-models/1982-mercedes-w201-9b2ea34482654173a7f421aab8f1b287) | [Dave Love](https://sketchfab.com/Tyler_Dave) | CC-BY-4.0 |
| Toyota AE86 Trueno | [Sketchfab](https://sketchfab.com/3d-models/toyota-ae86-trueno-da86f9fb5e6149878b433f8a2b81443a) | [StanBox](https://sketchfab.com/StanBox) | CC-BY-NC-4.0 |
| Nissan Skyline R34 GT-R | [Sketchfab](https://sketchfab.com/3d-models/2002-nissan-skyline-gt-r-v-spec-ii-nur-r34-778a13fa476c4806b9df75a87a6ecf7c) | [OUTPISTON](https://sketchfab.com/outpiston) | CC-BY-NC-SA-4.0 |
| Nissan Silvia S15 (Vertex Edge) | [Sketchfab](https://sketchfab.com/3d-models/2010-vertex-edge-nissan-s15-silvia-1edf4f37e6284bdaa6df0f9572389875) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Volkswagen Golf R Mk7.5 | [Sketchfab](https://sketchfab.com/3d-models/2019-volkswagen-golf-r-ae63f9a1b236480588bd2e8dcce7b7b2) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Dodge Charger R/T 1969 | [Sketchfab](https://sketchfab.com/3d-models/1969-dodge-charger-rt-261de8013c4e4fb0884a8106bd3212a7) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Honda Civic Type R EK9 | [Sketchfab](https://sketchfab.com/3d-models/2000-honda-civic-type-r-ek9-4012706636b843d49ad3974af8fba593) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Abarth 500 | [Sketchfab](https://sketchfab.com/search?q=abarth+500+ddiaz) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| BMW E30 (Pandem) | [Sketchfab](https://sketchfab.com/search?q=pandem+e30+ddiaz) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-4.0 |
| Nissan 350Z (Rachel's) | [Sketchfab](https://sketchfab.com/search?q=rachel+350z+ddiaz) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Mazda RX-7 (VeilSide C-II) | [Sketchfab](https://sketchfab.com/3d-models/1993-veilside-c-ii-mazda-rx-7-fast-furious-e145e48775b8460da9de844769cc407b) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Honda Civic EJ (ViS Racing) | [Sketchfab](https://sketchfab.com/3d-models/1993-honda-civic-coupe-vis-racing-fast-furious-c4c2acfb6fe9444c85364ddd8c8454b0) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Lancia Delta HF Integrale Evo 2 | [Sketchfab](https://sketchfab.com/3d-models/1994-lancia-delta-hf-integrale-evo-2-227eb681355d468d96726b419adaf519) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Volkswagen Golf R32 Mk4 | [Sketchfab](https://sketchfab.com/3d-models/2002-volkswagen-golf-r32-mk4-57fa4f06ba3e4eb09572796a4d76f546) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Citroen Xsara WRC | [Sketchfab](https://sketchfab.com/3d-models/2005-citroen-xsara-wrc-sebastien-loeb-edd3efd463b24035aa231de33ed59aaa) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Honda NSX (Rocket Bunny) | [Sketchfab](https://sketchfab.com/3d-models/2015-rocket-bunny-racing-honda-nsx-e30ef65ebbcc4526bc727edcce93c9b3) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| McLaren 720S (LB-Works) | [Sketchfab](https://sketchfab.com/3d-models/2017-mclaren-720s-lbworks-97ea6542578c4ae1a0045c80551bd903) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-4.0 |
| Nissan Silvia S14 (Vertex Ridge) | [Sketchfab](https://sketchfab.com/3d-models/2018-vertex-ridge-s14-silvia-kouki-c5958cec759f41bbb770fca138bdb6ce) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Audi RS6 Avant | [Sketchfab](https://sketchfab.com/3d-models/2020-audi-rs6-avant-980dbda2cbbb4bae8decaed2fa80aa0c) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Lamborghini Murcielago (LB Silhouette Works) | [Sketchfab](https://sketchfab.com/3d-models/2024-lbsilhouette-works-murcielago-gt-evo-64f859d01c9345429874513cf561ec12) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| BMW M5 Sedan | [Sketchfab](https://sketchfab.com/3d-models/2025-bmw-m5-sedan-4ab34c43bada482b8e467be97ebaeba3) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Toyota RAV4 (2010) | [Sketchfab](https://sketchfab.com/3d-models/2010-rav4-limited-edition-450e36f0992c4ae09bd6c8d509a51a77) | [Teddy168](https://sketchfab.com/Teddy168) | CC-BY-4.0 |
| Mini Cooper S (F56) | [Sketchfab](https://sketchfab.com/3d-models/2014-mini-cooper-s-f56-bec89391257c426d824a8b0434bbcf6b) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Exotic Rides W70 (2016) | [Sketchfab](https://sketchfab.com/3d-models/2016-exotic-rides-w70-9c2b97cd6e104671a2f90992c64cc849) | [Ddiaz Design](https://sketchfab.com/ddiaz-design) | CC-BY-NC-SA-4.0 |
| Lada 2109 Sputnik | [Sketchfab](https://sketchfab.com/3d-models/lada-2109-sputnik-instagram-404b8c9d153b4e99a24eb16601ce7397) | [Bogdan Styopin](https://sketchfab.com/boom.dam) | CC-BY-4.0 |

20 of 27 models are non-commercial (19 also share-alike). Only these may ship in a commercial
release: E36, E39, 190E, E30 (Pandem), 720S, RAV4, Lada 2109. Share-alike terms extend to derived
works, which includes the compiled `.azcar`.
