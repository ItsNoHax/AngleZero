//! Finding the wheels, and working out which corner each one is.
//!
//! Wheels have to leave the body mesh: they steer and they spin, and a wheel welded into the shell
//! can do neither. What makes that awkward is that a wheel is not one object. On the E36 each
//! corner is a tyre, a rim, a brake disc and a caliper — four separate nodes that must all turn
//! together — and the four corners are told apart only by where they sit.
//!
//! So identification is two questions. Which parts belong to a wheel at all, which comes from the
//! config because no naming convention survives contact with a second model; and which corner each
//! belongs to, which comes from the geometry, because that is a question the geometry answers
//! better than any name.

use crate::compile::rotate_y;
use crate::config::CarConfig;
use crate::mat::Bounds;
use crate::model::{Part, SourceModel};

/// The four corners in the order the format numbers them.
pub const CORNER_NAMES: [&str; 4] = ["wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"];

pub struct Wheel {
    pub corner: u8,
    /// Where the axle is, in the model's space at the time of identification.
    pub hub: [f32; 3],
    pub radius: f32,
    pub width: f32,
    /// Indices into `SourceModel::parts`.
    pub parts: Vec<usize>,
    /// The parts that are the tyre: those reaching out to the wheel's outer radius. See
    /// [`rubber_of`].
    pub rubber: Vec<usize>,
    /// How far the wheel leans, in radians about the model's Z axis, measured off the tyre.
    ///
    /// Several of these cars are stanced and carry five or six degrees of it. It has to be
    /// measured rather than assumed away, because the renderer spins a wheel about its axle and a
    /// wheel whose axle is baked in at an angle sweeps a cone instead of turning.
    pub camber: f32,
}

#[derive(Default)]
pub struct Found {
    pub wheels: Vec<Wheel>,
    pub warnings: Vec<String>,
}

impl Found {
    /// Which wheel a part belongs to, or `None` for the body.
    pub fn corner_of(&self, part: usize) -> Option<u8> {
        self.wheels
            .iter()
            .find(|w| w.parts.contains(&part))
            .map(|w| w.corner)
    }
}

/// Cuts merged wheel geometry into one part per corner, in place.
///
/// The E36 needs none of this: its wheels are twelve separate nodes and the only question is which
/// corner each belongs to. The AE86 is the other kind of model entirely — one node called
/// `ae86-Body` with everything under it split by material rather than by object, so all four tyres
/// are a single 98,000-triangle mesh and all four rims are another. Node names cannot separate
/// what the exporter never separated.
///
/// Geometry can. A wheel is at a corner by definition, so each triangle goes to the quadrant its
/// centroid falls in, about the middle of everything the wheel patterns matched. Parts that were
/// already one wheel each land wholly in one quadrant and are left untouched, which is why this
/// can run on every model rather than only on the ones that need it.
fn split_merged_wheels(model: &mut SourceModel, matched: &[usize]) {
    let mut all = Bounds::EMPTY;
    for &i in matched {
        let b = model.parts[i].bounds();
        all.add(b.min);
        all.add(b.max);
    }
    let mid_x = (all.min[0] + all.max[0]) * 0.5;
    let mid_z = (all.min[2] + all.max[2]) * 0.5;

    let mut added: Vec<Part> = Vec::new();
    for &i in matched {
        let part = &model.parts[i];
        let mut quadrant: Vec<Vec<u32>> = vec![Vec::new(); 4];
        for t in part.indices.chunks_exact(3) {
            let c = centroid(part, t);
            let q = ((c[0] > mid_x) as usize) | (((c[2] > mid_z) as usize) << 1);
            quadrant[q].extend_from_slice(t);
        }
        if quadrant.iter().filter(|q| !q.is_empty()).count() < 2 {
            continue;
        }

        // The first non-empty quadrant keeps the part; the rest become new ones. Each is compacted
        // to only the vertices it actually uses, or four copies of a 65,000-vertex tyre mesh would
        // be carried through the whole pipeline.
        let mut pieces = quadrant.into_iter().filter(|q| !q.is_empty());
        let first = pieces.next().expect("at least two non-empty quadrants");
        let rest: Vec<Vec<u32>> = pieces.collect();
        for indices in rest {
            added.push(extract(&model.parts[i], &indices));
        }
        model.parts[i] = extract(&model.parts[i], &first);
    }
    model.parts.extend(added);
}

/// A part made of just the triangles listed, with the vertices they use and no others.
fn extract(part: &Part, indices: &[u32]) -> Part {
    let mut remap = vec![u32::MAX; part.positions.len()];
    let mut out = Part {
        node: part.node.clone(),
        parent: part.parent.clone(),
        ancestors: part.ancestors.clone(),
        material: part.material,
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::with_capacity(indices.len()),
    };
    for &i in indices {
        let old = i as usize;
        if remap[old] == u32::MAX {
            remap[old] = out.positions.len() as u32;
            out.positions.push(part.positions[old]);
            if let Some(n) = part.normals.get(old) {
                out.normals.push(*n);
            }
            if let Some(uv) = part.uvs.get(old) {
                out.uvs.push(*uv);
            }
        }
        out.indices.push(remap[old]);
    }
    out
}

fn centroid(part: &Part, t: &[u32]) -> [f32; 3] {
    let (a, b, c) = (
        part.positions[t[0] as usize],
        part.positions[t[1] as usize],
        part.positions[t[2] as usize],
    );
    [
        (a[0] + b[0] + c[0]) / 3.0,
        (a[1] + b[1] + c[1]) / 3.0,
        (a[2] + b[2] + c[2]) / 3.0,
    ]
}

/// Splits the model's parts into four wheels and everything else.
///
/// Returns no wheels rather than wrong ones. A car with its wheels left in the body still drives
/// and still looks like itself standing still; a car with a wheel identified as the wrong corner
/// steers with one rear wheel, which is much harder to see and much worse.
pub fn identify(model: &mut SourceModel, config: &CarConfig) -> Found {
    let mut found = Found::default();

    // Config first: an explicitly named corner is never overruled by geometry.
    if let Some(corners) = config.named_corners() {
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); 4];
        for (i, part) in model.parts.iter().enumerate() {
            for (corner, fragment) in corners.iter().enumerate() {
                if matches(&part.node, fragment) || matches(&part.parent, fragment) {
                    groups[corner].push(i);
                    break;
                }
            }
        }
        for (corner, parts) in groups.iter().enumerate() {
            if parts.is_empty() {
                found.warnings.push(format!(
                    "no part matches the {} wheel's node `{}`; wheels left in the body",
                    CORNER_NAMES[corner], corners[corner]
                ));
                return Found {
                    wheels: Vec::new(),
                    warnings: found.warnings,
                };
            }
        }
        found.wheels = groups
            .into_iter()
            .enumerate()
            .map(|(corner, parts)| measure(model, corner as u8, parts))
            .collect();
        return found;
    }

    if config.wheels.patterns.is_empty() {
        found
            .warnings
            .push("no wheel nodes detected: the config names none, so the wheels cannot turn".into());
        return found;
    }

    let matched = matching(model, &config.wheels.patterns);
    if matched.is_empty() {
        found.warnings.push(format!(
            "no wheel nodes detected: nothing matches {:?}",
            config.wheels.patterns
        ));
        return found;
    }

    // A model may have all four wheels in one mesh. Cut them apart before asking which corner each
    // is, since otherwise the answer is "all of them".
    split_merged_wheels(model, &matched);
    let matched = matching(model, &config.wheels.patterns);

    // Corners are decided in the orientation the car ends up in, not the one it was modelled in.
    //
    // `[spawn] yaw` is the documented answer to a model whose idea of straight ahead is not the
    // game's, and it is applied to the geometry further down the pipeline — so a car authored
    // nose-to--Z has its nose turned to +Z well after this runs. Classifying the raw centres would
    // label the corner that finishes at the front as a rear one, and the corner label is not
    // cosmetic: `steers` is set from it, and the tyre marks come out from under whichever pair is
    // called the rear.
    //
    // That combination is the worst kind of wrong available here — a car that looks completely
    // correct and turns its back wheels, which is what this function's "no wheels rather than
    // wrong ones" rule exists to avoid, and it would have been introduced by taking the fix the
    // documentation offers for a backwards model. The E39 is the first car to need that fix and
    // the reason this was found.
    //
    // `rotate_y` returns its argument untouched at a yaw of zero, so every car that does not use
    // the option classifies exactly as it did before.
    let yaw = config.spawn.yaw.to_radians();

    // Split about the middle of what matched, not about the origin: a model can be off-centre, and
    // the wheels are the most symmetric thing on a car, so their own extent is the best axis.
    let mut all = Bounds::EMPTY;
    for &i in &matched {
        let b = model.parts[i].bounds();
        all.add(rotate_y(b.min, yaw));
        all.add(rotate_y(b.max, yaw));
    }
    let mid_x = (all.min[0] + all.max[0]) * 0.5;
    let mid_z = (all.min[2] + all.max[2]) * 0.5;

    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); 4];
    for &i in &matched {
        let c = rotate_y(centre(&model.parts[i].bounds()), yaw);
        // The car faces +Z with +Y up, which in a right-handed frame puts +X on its left.
        let left = c[0] > mid_x;
        let front = c[2] > mid_z;
        groups[match (front, left) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        }]
        .push(i);
    }

    if let Some(empty) = groups.iter().position(|g| g.is_empty()) {
        found.warnings.push(format!(
            "wheel parts matched {} of 4 corners — nothing landed in the {} — so the wheels are \
             left in the body",
            groups.iter().filter(|g| !g.is_empty()).count(),
            CORNER_NAMES[empty]
        ));
        return found;
    }

    found.wheels = groups
        .into_iter()
        .enumerate()
        .map(|(corner, parts)| measure(model, corner as u8, parts))
        .collect();
    // Measured again with what was taken in, so the hub, the width and the tyre see the whole
    // assembly. Only when something was: every other car keeps the numbers it had.
    if adopt_nested(model, &config.wheels.patterns, &mut found.wheels) {
        found.wheels = found
            .wheels
            .drain(..)
            .map(|w| measure(model, w.corner, w.parts))
            .collect();
    }
    found
}

/// Measures a corner: where its axle is, and how big the tyre is.
fn measure(model: &SourceModel, corner: u8, parts: Vec<usize>) -> Wheel {
    let mut all = Bounds::EMPTY;
    for &i in &parts {
        let b = model.parts[i].bounds();
        all.add(b.min);
        all.add(b.max);
    }

    // The rolling radius comes off the largest part rather than the assembly, because a caliper or
    // a bolt head sticking proud of the tread would otherwise inflate it, and a radius too large
    // makes the wheels scrub the road at a speed that does not match the car's.
    //
    // The heaviest part, which is not always the tyre: the 720S, NSX, S14, RAV4, Golf R32 and others
    // have a rim heavier than their rubber, and which parts are tyre is `rubber` below. It is still
    // what measures the wheel, because every car's radius and lean were signed off against it, the
    // hub's height stands in for a radius measured short (see `rolling_radius`), and a disc of
    // spokes gives the same axle as a ring of tread.
    let tyre = parts.iter().copied().max_by_key(|&i| model.parts[i].triangles());
    let tyre_bounds = tyre.map(|i| model.parts[i].bounds()).unwrap_or(all);
    let s = tyre_bounds.size();
    let radius = (s[1] + s[2]) * 0.25;

    let rubber = rubber_of(model, &parts, &all);
    Wheel {
        corner,
        hub: centre(&all),
        radius,
        width: all.size()[0],
        camber: tyre.map(|i| camber_of(&model.parts[i])).unwrap_or(0.0),
        parts,
        rubber,
    }
}

/// How close to a wheel's outer radius a part has to reach to be part of its tyre, as a fraction of
/// that radius.
///
/// The line falls in a wide gap. Across the fleet, rubber reaches 0.91 (the M5's sidewalls, whose
/// shoulder the tread slabs cover) to 1.0; the outermost rim lips reach 0.58 (E30) to 0.85 (the
/// 350Z's hub-and-rim). Even a stretched tyre on a deep rim puts the lip under 0.85, because the
/// sidewall is never thinner than that.
pub const RUBBER_REACH: f32 = 0.9;

/// The parts of a wheel that are its tyre, by where they are rather than by how heavy they are.
///
/// A tyre is the outside of a wheel: whatever reaches the outer radius is rubber, and everything
/// short of it — rim, spokes, disc, caliper, nuts — is hardware. That holds however the tyre is cut
/// up: one ring (most cars), a tread band and its block patch (the Lada), or twenty-five tread slabs
/// and two sidewalls (the M5, RS6, EK9), each of which reaches the radius on its own. Weight cannot
/// say any of that, and on a third of the fleet the heaviest part of a wheel was its rim.
///
/// Distances are measured about the axle, taken as the assembly's thinnest dimension: a wheel is
/// always wider across its face than through it, and that holds in whatever frame the model came.
/// Where nothing has vertices — an empty assembly — the answer is empty and the caller's fallbacks
/// stand.
fn rubber_of(model: &SourceModel, parts: &[usize], all: &Bounds) -> Vec<usize> {
    let size = all.size();
    let axle = (0..3)
        .min_by(|&a, &b| size[a].partial_cmp(&size[b]).unwrap_or(core::cmp::Ordering::Equal))
        .unwrap_or(0);
    let hub = centre(all);
    let reach = |i: usize| -> f32 {
        model.parts[i]
            .positions
            .iter()
            .map(|v| {
                let mut d2 = 0.0;
                for k in 0..3 {
                    if k != axle {
                        d2 += (v[k] - hub[k]) * (v[k] - hub[k]);
                    }
                }
                d2
            })
            .fold(0.0f32, f32::max)
            .sqrt()
    };
    let reaches: Vec<f32> = parts.iter().map(|&i| reach(i)).collect();
    let outer = reaches.iter().copied().fold(0.0f32, f32::max);
    if outer <= 0.0 {
        return Vec::new();
    }
    let mut rubber: Vec<usize> = parts
        .iter()
        .zip(&reaches)
        .filter(|(_, r)| **r >= RUBBER_REACH * outer)
        .map(|(i, _)| *i)
        .collect();
    // The bead. A tyre modelled as several shells can have one that stops short of the tread — the
    // 720S's and R34's inner `TireBlur` ring reaches 0.83 and 0.81 — and that is no further out than
    // a deep rim's lip, so reach alone cannot take it. What can is that it is the same rubber: it
    // wears a material the tread wears and nothing inside the band wears, and it lies wholly in the
    // band outside the rim, never reaching in past [`BEAD_BAND`] of the radius. The M5's wheel is
    // one material from hub to tread, so its material says nothing and its rim barrels, which sit in
    // the same band, stay hardware.
    let nearest = |i: usize| -> f32 {
        model.parts[i]
            .positions
            .iter()
            .map(|v| {
                (0..3)
                    .filter(|&k| k != axle)
                    .map(|k| (v[k] - hub[k]) * (v[k] - hub[k]))
                    .sum::<f32>()
            })
            .fold(f32::MAX, f32::min)
            .sqrt()
    };
    let inner: Vec<bool> = parts.iter().map(|&i| nearest(i) < BEAD_BAND * outer).collect();
    let rubber_only = |m: usize| {
        rubber.iter().any(|&i| model.parts[i].material == m)
            && !parts.iter().zip(&inner).any(|(&i, &deep)| deep && model.parts[i].material == m)
    };
    let beads: Vec<usize> = parts
        .iter()
        .zip(&inner)
        .filter(|(&i, &deep)| !deep && !rubber.contains(&i) && rubber_only(model.parts[i].material))
        .map(|(&i, _)| i)
        .collect();
    rubber.extend(beads);
    rubber.sort_unstable();
    rubber
}

/// How far in a part may reach and still be the tyre's own bead, as a fraction of the outer radius.
/// Rubber in this fleet stops at 0.71 (the M5's sidewalls) to 0.77 (the 720S's bead ring).
pub const BEAD_BAND: f32 = 0.7;

/// Parts the patterns name only through a grandparent or further up, taken into the wheel they sit
/// inside.
///
/// The matcher reads a part's own name and its parent's, which is all most exporters need. Some nest
/// deeper: the NSX's and S14's rims are `off1_Rim…` under a node that is under the wheel, so the
/// wheel's name is two levels up and the rims stayed in the car-wide chrome, standing still while
/// the tyres round them turned. Any ancestor would catch them, and would also catch everything under
/// a model's root if a pattern happened to match the root's name — so an ancestor match only counts
/// for a part that also sits inside a wheel already found from the nearer names: inside the box of
/// that wheel's parts, give or take a tenth of its size, and centred on its axle.
///
/// Centred, because what is nested under a wheel's name is not all of it meant to turn. The
/// Murciélago keeps its callipers under `Wheel1A_3D`, and the box test alone took them in: a
/// calliper spun with the rim. A rim, a disc or a centre cap is round about the axle; a calliper
/// sits off to one side of it.
fn adopt_nested(model: &SourceModel, patterns: &[String], wheels: &mut [Wheel]) -> bool {
    // Each wheel's box, padded, with its hub, its axle (the box's thinnest dimension) and how far
    // off that axle a part's middle may be.
    let boxes: Vec<(Bounds, [f32; 3], usize, f32)> = wheels
        .iter()
        .map(|w| {
            let mut b = Bounds::EMPTY;
            for &i in &w.parts {
                let pb = model.parts[i].bounds();
                b.add(pb.min);
                b.add(pb.max);
            }
            let s = b.size();
            let pad = 0.1 * s[0].max(s[1]).max(s[2]);
            let axle = (0..3)
                .min_by(|&a, &c| s[a].partial_cmp(&s[c]).unwrap_or(core::cmp::Ordering::Equal))
                .unwrap_or(0);
            let padded = Bounds {
                min: [b.min[0] - pad, b.min[1] - pad, b.min[2] - pad],
                max: [b.max[0] + pad, b.max[1] + pad, b.max[2] + pad],
            };
            (padded, centre(&b), axle, pad)
        })
        .collect();
    let mut adopted = false;
    for (i, part) in model.parts.iter().enumerate() {
        if wheels.iter().any(|w| w.parts.contains(&i)) || part.triangles() == 0 {
            continue;
        }
        let deeper = part
            .ancestors
            .iter()
            .skip(1)
            .any(|a| patterns.iter().any(|f| matches(a, f)));
        if !deeper {
            continue;
        }
        let b = part.bounds();
        let middle = centre(&b);
        let fits = |(w, hub, axle, pad): &(Bounds, [f32; 3], usize, f32)| {
            let inside = (0..3).all(|k| b.min[k] >= w.min[k] && b.max[k] <= w.max[k]);
            let off: f32 = (0..3)
                .filter(|k| k != axle)
                .map(|k| (middle[k] - hub[k]) * (middle[k] - hub[k]))
                .sum::<f32>()
                .sqrt();
            // A tenth of the wheel's size: a rim modelled a few millimetres off true is still a rim.
            inside && off <= *pad
        };
        if let Some(at) = boxes.iter().position(fits) {
            wheels[at].parts.push(i);
            adopted = true;
        }
    }
    adopted
}

/// Which way the tyre's axle points, as an angle about Z.
///
/// A tyre is a disc: wide across its face and thin through it, so the direction it varies least in
/// is its axle. That is the smallest eigenvector of the points' covariance, and on these models it
/// is unambiguous — the tyre is about 0.28 m through and 0.58 m across, so the two are not close
/// enough to confuse. Measured on the source part, before any decimation, because a coarse level
/// makes a lopsided disc and the axis wanders with it.
fn camber_of(part: &Part) -> f32 {
    let n = part.positions.len();
    if n < 32 {
        return 0.0;
    }
    let mut mean = [0.0f64; 3];
    for v in &part.positions {
        for (m, c) in mean.iter_mut().zip(*v) {
            *m += c as f64;
        }
    }
    for m in &mut mean {
        *m /= n as f64;
    }
    let mut cov = [[0.0f64; 3]; 3];
    for v in &part.positions {
        let d = [v[0] as f64 - mean[0], v[1] as f64 - mean[1], v[2] as f64 - mean[2]];
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += d[i] * d[j];
            }
        }
    }
    // The axle by inverse iteration: repeatedly solving `cov x = b` pulls a vector towards the
    // smallest eigenvector, and three-by-three is small enough to do by elimination. A handful of
    // rounds is plenty when the eigenvalues are a factor of four apart, as they are on a tyre.
    let mut x = [1.0f64, 0.0, 0.0];
    for _ in 0..24 {
        let Some(next) = solve3(cov, x) else { return 0.0 };
        let len = (next[0] * next[0] + next[1] * next[1] + next[2] * next[2]).sqrt();
        if !len.is_finite() || len < 1.0e-12 {
            return 0.0;
        }
        x = [next[0] / len, next[1] / len, next[2] / len];
    }
    // Point it along +X so left and right report the same sign convention, then read the tilt.
    if x[0] < 0.0 {
        x = [-x[0], -x[1], -x[2]];
    }
    let camber = x[1].atan2(x[0].abs()) as f32;
    // A wheel leaning more than this is not a wheel leaning: it is a measurement that has failed,
    // and applying it would be worse than applying nothing.
    if camber.abs() > 25.0f32.to_radians() {
        0.0
    } else {
        camber
    }
}

/// Solves a 3x3 system by Gaussian elimination with partial pivoting. `None` if it is singular.
fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let mut m = [
        [a[0][0], a[0][1], a[0][2], b[0]],
        [a[1][0], a[1][1], a[1][2], b[1]],
        [a[2][0], a[2][1], a[2][2], b[2]],
    ];
    for col in 0..3 {
        let pivot = (col..3).max_by(|&i, &j| {
            m[i][col].abs().partial_cmp(&m[j][col].abs()).unwrap_or(core::cmp::Ordering::Equal)
        })?;
        m.swap(col, pivot);
        if m[col][col].abs() < 1.0e-18 {
            return None;
        }
        for row in 0..3 {
            if row == col {
                continue;
            }
            let f = m[row][col] / m[col][col];
            for k in col..4 {
                m[row][k] -= f * m[col][k];
            }
        }
    }
    Some([m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]])
}

fn centre(b: &Bounds) -> [f32; 3] {
    [
        (b.min[0] + b.max[0]) * 0.5,
        (b.min[1] + b.max[1]) * 0.5,
        (b.min[2] + b.max[2]) * 0.5,
    ]
}

/// Every part whose node or parent name contains one of the fragments.
fn matching(model: &SourceModel, patterns: &[String]) -> Vec<usize> {
    (0..model.parts.len())
        .filter(|&i| {
            let p = &model.parts[i];
            patterns
                .iter()
                .any(|f| matches(&p.node, f) || matches(&p.parent, f))
        })
        .collect()
}

/// Case-insensitive substring match, which is what a config author means by a node fragment.
fn matches(name: &str, fragment: &str) -> bool {
    !fragment.is_empty() && name.to_ascii_lowercase().contains(&fragment.to_ascii_lowercase())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Material;

    /// A car whose four wheels are a tyre and a rim each, at the corners of a 1.4 m by 2.6 m
    /// rectangle, plus a body part that must not be mistaken for one.
    pub(crate) fn four_wheeled_model() -> SourceModel {
        let mut parts = Vec::new();
        for (x, z, tag) in [
            (0.7f32, 1.3f32, "fl"),
            (-0.7, 1.3, "fr"),
            (0.7, -1.3, "rl"),
            (-0.7, -1.3, "rr"),
        ] {
            // The tyre: 0.6 m across, and the heavier of the two, which is how it is recognised.
            parts.push(box_part(&format!("tyre_{tag}"), [x, 0.3, z], [0.2, 0.6, 0.6], 3));
            parts.push(box_part(&format!("rim_{tag}"), [x, 0.3, z], [0.22, 0.4, 0.4], 1));
        }
        parts.push(box_part("shell", [0.0, 0.8, 0.0], [1.8, 1.2, 4.2], 12));

        SourceModel {
            source: "test".into(),
            credit: Default::default(),
            parts,
            materials: vec![Material {
                name: "paint".into(),
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                image: None,
                double_sided: false,
                transparent: false,
            }],
            images: Vec::new(),
        }
    }

    /// A closed box, each face split into an `n` by `n` grid, so it has 12n² triangles.
    ///
    /// Real geometry rather than a stand-in: the corners are duplicated between faces exactly as a
    /// real exporter duplicates them, so welding has something to weld, and the faces are grids, so
    /// decimation has interior edges it is allowed to collapse. A part made of arbitrary triangle
    /// soup would pass through both stages untouched and prove nothing about either.
    pub(crate) fn box_part(node: &str, at: [f32; 3], size: [f32; 3], n: usize) -> Part {
        let h = [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5];
        let mut positions = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        // Each face names its outward axis and the two it spans, in the order whose cross product
        // is the outward normal — so every face is wound the same way round.
        for (axis, sign, u, v) in [
            (0usize, 1.0f32, 1usize, 2usize),
            (0, -1.0, 2, 1),
            (1, 1.0, 2, 0),
            (1, -1.0, 0, 2),
            (2, 1.0, 0, 1),
            (2, -1.0, 1, 0),
        ] {
            let first = positions.len() as u32;
            for j in 0..=n {
                for i in 0..=n {
                    let mut p = at;
                    p[axis] += sign * h[axis];
                    p[u] += (i as f32 / n as f32 - 0.5) * size[u];
                    p[v] += (j as f32 / n as f32 - 0.5) * size[v];
                    positions.push(p);
                }
            }
            let row = (n + 1) as u32;
            for j in 0..n as u32 {
                for i in 0..n as u32 {
                    let a = first + j * row + i;
                    let (b, c, d) = (a + 1, a + row, a + row + 1);
                    indices.extend_from_slice(&[a, b, d, a, d, c]);
                }
            }
        }
        let mut p = Part {
            node: node.to_string(),
            parent: node.to_string(),
            ancestors: vec![node.to_string()],
            material: 0,
            positions,
            normals: Vec::new(),
            uvs: Vec::new(),
            indices,
        };
        p.ensure_normals();
        p
    }

    pub(crate) fn config_matching(patterns: &[&str]) -> CarConfig {
        let mut c = CarConfig::unconfigured("Test");
        c.wheels.patterns = patterns.iter().map(|s| s.to_string()).collect();
        c
    }

    #[test]
    fn corners_are_told_apart_by_where_they_sit() {
        let mut model = four_wheeled_model();
        let found = identify(&mut model, &config_matching(&["tyre_", "rim_"]));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
        assert_eq!(found.wheels.len(), 4);

        for w in &found.wheels {
            assert_eq!(w.parts.len(), 2, "each corner is a tyre and a rim");
            // The rolling radius is the tyre's, not the assembly's.
            assert!(
                (w.radius - 0.3).abs() < 1e-5,
                "corner {} measured {} m",
                w.corner,
                w.radius
            );
            let expect_front = w.corner == 0 || w.corner == 1;
            assert_eq!(w.hub[2] > 0.0, expect_front);
            let expect_left = w.corner == 0 || w.corner == 2;
            assert_eq!(w.hub[0] > 0.0, expect_left);
        }
    }

    /// The AE86's shape of problem: one mesh containing all four wheels, because the exporter
    /// merged everything by material. No name can separate them, so the geometry has to.
    #[test]
    fn four_wheels_merged_into_one_mesh_are_cut_apart() {
        let mut parts = vec![box_part("shell", [0.0, 0.8, 0.0], [1.8, 1.2, 4.2], 12)];

        // One part with four wheels in it, built by merging four boxes into a single mesh.
        let mut merged = box_part("wheels_all", [0.7, 0.3, 1.3], [0.2, 0.6, 0.6], 3);
        for at in [[-0.7f32, 0.3, 1.3], [0.7, 0.3, -1.3], [-0.7, 0.3, -1.3]] {
            let other = box_part("wheels_all", at, [0.2, 0.6, 0.6], 3);
            let base = merged.positions.len() as u32;
            merged.positions.extend_from_slice(&other.positions);
            merged.normals.extend_from_slice(&other.normals);
            merged
                .indices
                .extend(other.indices.iter().map(|i| i + base));
        }
        parts.push(merged);

        let mut model = four_wheeled_model();
        model.parts = parts;

        let found = identify(&mut model, &config_matching(&["wheels_all"]));
        assert!(found.warnings.is_empty(), "{:?}", found.warnings);
        assert_eq!(found.wheels.len(), 4);

        for w in &found.wheels {
            assert_eq!(w.parts.len(), 1, "one quarter of the merged mesh each");
            assert!((w.radius - 0.3).abs() < 1e-5, "corner {} is {} m", w.corner, w.radius);
            assert_eq!(w.hub[2] > 0.0, w.corner == 0 || w.corner == 1);
            assert_eq!(w.hub[0] > 0.0, w.corner == 0 || w.corner == 2);
        }

        // Every triangle survives the cut — the four quarters add up to the whole.
        let wheel_triangles: usize = found
            .wheels
            .iter()
            .flat_map(|w| w.parts.iter())
            .map(|&i| model.parts[i].triangles())
            .sum();
        assert_eq!(wheel_triangles, 4 * 12 * 3 * 3, "triangles were lost in the cut");
    }

    /// Cutting must not disturb a model whose wheels were already separate, or the E36 would be
    /// paying for the AE86's problem.
    #[test]
    fn parts_that_are_already_one_wheel_each_are_left_alone() {
        let mut model = four_wheeled_model();
        let before = model.parts.len();
        let found = identify(&mut model, &config_matching(&["tyre_", "rim_"]));
        assert_eq!(model.parts.len(), before, "parts were split that need not be");
        assert_eq!(found.wheels.len(), 4);
    }

    #[test]
    fn the_body_is_not_mistaken_for_a_wheel() {
        let mut model = four_wheeled_model();
        let found = identify(&mut model, &config_matching(&["tyre_", "rim_"]));
        let shell = model.parts.iter().position(|p| p.node == "shell").unwrap();
        assert_eq!(found.corner_of(shell), None);
    }

    /// Three corners is not a car. Better to leave every wheel in the body than to steer with a
    /// rear wheel.
    #[test]
    fn a_pattern_that_finds_three_corners_finds_none() {
        let mut model = four_wheeled_model();
        let found = identify(&mut model, &config_matching(&["tyre_fl", "tyre_fr", "tyre_rl"]));
        assert!(found.wheels.is_empty());
        assert!(found.warnings[0].contains("wheel_rr"), "{:?}", found.warnings);
    }

    #[test]
    fn a_model_with_no_wheel_config_says_so_and_carries_on() {
        let mut model = four_wheeled_model();
        let found = identify(&mut model, &CarConfig::unconfigured("Test"));
        assert!(found.wheels.is_empty());
        assert!(found.warnings[0].contains("no wheel nodes detected"));
    }

    #[test]
    fn named_corners_win_over_geometry() {
        let mut model = four_wheeled_model();
        let mut config = CarConfig::unconfigured("Test");
        // Deliberately crossed: the corner named front-left is the one at the back right.
        config.wheels.front_left = Some(crate::config::Corner { node: "_rr".into() });
        config.wheels.front_right = Some(crate::config::Corner { node: "_rl".into() });
        config.wheels.rear_left = Some(crate::config::Corner { node: "_fr".into() });
        config.wheels.rear_right = Some(crate::config::Corner { node: "_fl".into() });

        let found = identify(&mut model, &config);
        assert_eq!(found.wheels.len(), 4);
        let fl = found.wheels.iter().find(|w| w.corner == 0).unwrap();
        assert!(fl.hub[2] < 0.0, "the config said the front left is at the back");
    }

    fn material(name: &str) -> Material {
        Material {
            name: name.into(),
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            image: None,
            double_sided: false,
            transparent: false,
        }
    }

    /// One wheel at each corner whose rim outweighs its tyre, and whose tyre is not one part but
    /// four slabs round the rim — the shape of the M5's and RS6's tread, and of every wheel where
    /// the heaviest part was taken for the rubber and was not.
    ///
    /// `bead` adds a thin ring of the tyre's material inside the slabs, in the band a rim lip also
    /// reaches, as the 720S's inner `TireBlur` shell does. `one_material` gives the rim the tyre's
    /// material too, as the M5's wheel is one material from hub to tread.
    fn slab_tyred_model(bead: bool, one_material: bool) -> SourceModel {
        let mut parts = Vec::new();
        for (x, z, tag) in [
            (0.7f32, 1.3f32, "fl"),
            (-0.7, 1.3, "fr"),
            (0.7, -1.3, "rl"),
            (-0.7, -1.3, "rr"),
        ] {
            let mut rim = box_part(&format!("wheel_{tag}_rim"), [x, 0.3, z], [0.22, 0.4, 0.4], 6);
            rim.material = if one_material { 1 } else { 0 };
            parts.push(rim);
            for (i, (dy, dz, sy, sz)) in [
                (0.25f32, 0.0f32, 0.1f32, 0.6f32),
                (-0.25, 0.0, 0.1, 0.6),
                (0.0, 0.25, 0.6, 0.1),
                (0.0, -0.25, 0.6, 0.1),
            ]
            .into_iter()
            .enumerate()
            {
                let mut slab =
                    box_part(&format!("wheel_{tag}_slab{i}"), [x, 0.3 + dy, z + dz], [0.2, sy, sz], 1);
                slab.material = 1;
                parts.push(slab);
            }
            if bead {
                // Between the rim and the slabs, on the diagonal: it reaches 0.81 of the radius
                // and comes no nearer the axle than 0.74, so reach alone would call it hardware.
                let mut ring = box_part(
                    &format!("wheel_{tag}_bead"),
                    [x, 0.3 + 0.233, z + 0.233],
                    [0.2, 0.02, 0.02],
                    1,
                );
                ring.material = 1;
                parts.push(ring);
            }
        }
        parts.push(box_part("shell", [0.0, 0.8, 0.0], [1.8, 1.2, 4.2], 4));
        SourceModel {
            source: "test".into(),
            credit: Default::default(),
            parts,
            materials: vec![material("alloy"), material("rubber")],
            images: Vec::new(),
        }
    }

    /// The tyre is what reaches the outside of the wheel, however many parts it is in and however
    /// heavy the rim inside it is.
    #[test]
    fn the_tyre_is_what_reaches_the_outer_radius_not_the_heaviest_part() {
        let mut model = slab_tyred_model(false, false);
        let found = identify(&mut model, &config_matching(&["wheel_"]));
        assert_eq!(found.wheels.len(), 4);
        for w in &found.wheels {
            let names: Vec<&str> = w.rubber.iter().map(|&i| model.parts[i].node.as_str()).collect();
            assert_eq!(names.len(), 4, "corner {}: {names:?}", w.corner);
            assert!(names.iter().all(|n| n.contains("slab")), "corner {}: {names:?}", w.corner);
            let rim = w.parts.iter().find(|&&i| model.parts[i].node.ends_with("_rim")).unwrap();
            assert!(!w.rubber.contains(rim), "the rim is the heaviest part and is not rubber");
        }
    }

    /// A shell of the tyre's own rubber that stops short of the tread is still the tyre…
    #[test]
    fn a_bead_ring_of_the_tyres_material_is_tyre() {
        let mut model = slab_tyred_model(true, false);
        let found = identify(&mut model, &config_matching(&["wheel_"]));
        for w in &found.wheels {
            let bead = w.parts.iter().find(|&&i| model.parts[i].node.ends_with("_bead")).unwrap();
            assert!(w.rubber.contains(bead), "corner {}", w.corner);
        }
    }

    /// …but not when the material says nothing, because the rim wears it too.
    #[test]
    fn a_one_material_wheel_keeps_its_inner_parts_as_hardware() {
        let mut model = slab_tyred_model(true, true);
        let found = identify(&mut model, &config_matching(&["wheel_"]));
        for w in &found.wheels {
            let names: Vec<&str> = w.rubber.iter().map(|&i| model.parts[i].node.as_str()).collect();
            assert!(names.iter().all(|n| n.contains("slab")), "corner {}: {names:?}", w.corner);
        }
    }

    /// A rim two levels below the node that names the wheel turns with it; a calliper beside it,
    /// nested the same way, does not.
    #[test]
    fn a_rim_nested_under_the_wheel_is_taken_in_and_a_calliper_is_not() {
        let mut model = four_wheeled_model();
        let mut extra = Vec::new();
        for (x, z, tag) in [
            (0.7f32, 1.3f32, "fl"),
            (-0.7, 1.3, "fr"),
            (0.7, -1.3, "rl"),
            (-0.7, -1.3, "rr"),
        ] {
            let mut spokes = box_part(&format!("off1_spokes_{tag}"), [x, 0.3, z], [0.1, 0.38, 0.38], 2);
            spokes.parent = format!("off1_{tag}");
            spokes.ancestors = vec![spokes.parent.clone(), format!("wheelgroup_{tag}"), "root".into()];
            extra.push(spokes);
            let mut calliper =
                box_part(&format!("calliper_{tag}"), [x, 0.3 + 0.15, z + 0.15], [0.05, 0.08, 0.08], 1);
            calliper.parent = format!("caliper_holder_{tag}");
            calliper.ancestors = vec![calliper.parent.clone(), format!("wheelgroup_{tag}"), "root".into()];
            extra.push(calliper);
        }
        model.parts.extend(extra);
        let found = identify(&mut model, &config_matching(&["tyre_", "rim_", "wheelgroup_"]));
        assert_eq!(found.wheels.len(), 4);
        for w in &found.wheels {
            let names: Vec<&str> = w.parts.iter().map(|&i| model.parts[i].node.as_str()).collect();
            assert!(names.iter().any(|n| n.starts_with("off1_spokes")), "{names:?}");
            assert!(!names.iter().any(|n| n.starts_with("calliper")), "{names:?}");
        }
        // Each corner took its own rim, not a neighbour's.
        for w in &found.wheels {
            let spokes = w.parts.iter().find(|&&i| model.parts[i].node.starts_with("off1")).unwrap();
            assert!(model.parts[*spokes].node.ends_with(CORNER_NAMES[w.corner as usize].trim_start_matches("wheel_")));
        }
    }

    /// The ancestor match never reaches a part outside a wheel, whatever its ancestry says.
    #[test]
    fn a_body_part_under_a_matching_root_stays_in_the_body() {
        let mut model = four_wheeled_model();
        let mut panel = box_part("door", [0.9, 0.8, 0.0], [0.05, 0.8, 1.0], 2);
        panel.parent = "doors".into();
        panel.ancestors = vec!["doors".into(), "Car_with_wheels".into()];
        model.parts.push(panel);
        let found = identify(&mut model, &config_matching(&["tyre_", "rim_", "wheels"]));
        let door = model.parts.len() - 1;
        assert_eq!(found.corner_of(door), None);
    }
}
