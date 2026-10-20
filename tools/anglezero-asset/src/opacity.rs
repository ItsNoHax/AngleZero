//! Whether a material that asks to be blended actually has anything to blend.
//!
//! glTF's `BLEND` and `MASK` are a statement about the material, and exporters make it carelessly.
//! A game-ripped interior or engine bay often comes through as `BLEND` because the engine it was
//! ripped from sorted every material through the same transparent pass, or because one decal in the
//! corner of a shared sheet needed it. The pixels are opaque all the same. Read as glass, such a
//! material goes to `window` — and a window is drawn blended, starved of budget and scored by the
//! visibility sweep as something that hides nothing, which is how whole cabins and engine bays came
//! out empty or were swept away.
//!
//! So the flag is checked against the texels the material's own surfaces sample. What is measured
//! is the share of the *surface* that lands on an opaque texel, area-weighted, not the share of the
//! image: a window that shares an atlas sheet with a mostly opaque dashboard is still glass where
//! it samples, and the sheet's other nine tenths say nothing about it.

use crate::model::SourceModel;

/// A texel is opaque from this alpha up. Not 1.0: compressed and resampled images round a solid
/// surface to 250-odd here and there.
pub const OPAQUE_TEXEL: u8 = 230;

/// The share of a material's surface that must land on opaque texels for its blend flag to be
/// disbelieved. Lower and a window with a solid frame printed round it would qualify.
pub const OPAQUE_SHARE: f32 = 0.95;

/// The material's own alpha factor has to be this close to one too: a factor below it is the
/// author saying the surface is see-through, whatever the texture holds.
const OPAQUE_FACTOR: f32 = 0.999;

/// Per material, the share of its surface that samples an opaque texel, for materials that are
/// flagged transparent and have an image to judge by. `None` for every other material, and for one
/// whose image will not decode or that no part uses.
pub fn opaque_shares(model: &SourceModel) -> Vec<Option<f32>> {
    let mut shares = vec![None; model.materials.len()];
    let mut decoded: Vec<Option<Option<image::RgbaImage>>> = vec![None; model.images.len()];
    for (m, material) in model.materials.iter().enumerate() {
        if !material.transparent || material.base_color[3] < OPAQUE_FACTOR {
            continue;
        }
        let Some(img) = material.image else { continue };
        let image = decoded
            .get_mut(img)
            .map(|slot| {
                slot.get_or_insert_with(|| {
                    model
                        .images
                        .get(img)
                        .and_then(|i| image::load_from_memory(&i.data).ok())
                        .map(|d| d.to_rgba8())
                })
                .clone()
            })
            .flatten();
        let Some(image) = image else { continue };
        let (w, h) = (image.width() as usize, image.height() as usize);
        if w == 0 || h == 0 {
            continue;
        }
        let raw = image.as_raw();
        let alpha_at = |uv: [f32; 2]| -> u8 {
            // glTF's default sampler repeats, and these are point samples, so wrapping each
            // coordinate on its own is exact here.
            let x = ((uv[0].rem_euclid(1.0) * w as f32) as usize).min(w - 1);
            let y = ((uv[1].rem_euclid(1.0) * h as f32) as usize).min(h - 1);
            raw[(y * w + x) * 4 + 3]
        };

        let (mut opaque, mut total) = (0.0f64, 0.0f64);
        for part in model.parts.iter().filter(|p| p.material == m) {
            if part.uvs.len() != part.positions.len() {
                continue;
            }
            for t in part.indices.chunks_exact(3) {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                let area = triangle_area(part.positions[a], part.positions[b], part.positions[c]);
                if area <= 0.0 {
                    continue;
                }
                let (ua, ub, uc) = (part.uvs[a], part.uvs[b], part.uvs[c]);
                // The centre and three points half-way from it towards each corner: four samples a
                // triangle, which is plenty for a dense mesh and keeps a large one from being
                // judged by a single texel.
                let mid = [(ua[0] + ub[0] + uc[0]) / 3.0, (ua[1] + ub[1] + uc[1]) / 3.0];
                let samples = [
                    mid,
                    [(mid[0] + ua[0]) * 0.5, (mid[1] + ua[1]) * 0.5],
                    [(mid[0] + ub[0]) * 0.5, (mid[1] + ub[1]) * 0.5],
                    [(mid[0] + uc[0]) * 0.5, (mid[1] + uc[1]) * 0.5],
                ];
                for s in samples {
                    total += area as f64;
                    if alpha_at(s) >= OPAQUE_TEXEL {
                        opaque += area as f64;
                    }
                }
            }
        }
        if total > 0.0 {
            shares[m] = Some((opaque / total) as f32);
        }
    }
    shares
}

fn triangle_area(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Image, Material, Part};

    /// A PNG whose left `opaque` share of columns is solid and the rest fully clear.
    pub(crate) fn png(opaque: f32) -> Vec<u8> {
        let (w, h) = (100u32, 4u32);
        let img = image::RgbaImage::from_fn(w, h, |x, _| {
            let a = if (x as f32) < opaque * w as f32 { 255 } else { 0 };
            image::Rgba([40, 40, 40, a])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// A unit quad, mapped across the whole image left to right.
    pub(crate) fn quad(node: &str, material: usize) -> Part {
        Part {
            node: node.into(),
            parent: node.into(),
            ancestors: vec![node.into()],
            material,
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    pub(crate) fn blended(name: &str, image: Option<usize>, alpha: f32) -> Material {
        Material {
            name: name.into(),
            base_color: [1.0, 1.0, 1.0, alpha],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            image,
            double_sided: false,
            transparent: true,
        }
    }

    pub(crate) fn model(materials: Vec<Material>, images: Vec<Vec<u8>>, parts: Vec<Part>) -> SourceModel {
        SourceModel {
            source: "test".into(),
            credit: Default::default(),
            parts,
            materials,
            images: images
                .into_iter()
                .enumerate()
                .map(|(i, data)| Image { name: format!("img{i}"), mime: "image/png".into(), data })
                .collect(),
        }
    }

    #[test]
    fn the_share_is_of_the_surface_that_samples_opaque_texels() {
        let m = model(
            vec![blended("cabin", Some(0), 1.0), blended("glass", Some(1), 1.0)],
            vec![png(1.0), png(0.0)],
            vec![quad("a", 0), quad("b", 1)],
        );
        let shares = opaque_shares(&m);
        assert!(shares[0].unwrap() > 0.99, "{:?}", shares[0]);
        assert!(shares[1].unwrap() < 0.01, "{:?}", shares[1]);
    }

    /// Half the image solid, half clear: half the surface, so well under the line.
    #[test]
    fn a_window_with_a_solid_border_is_not_called_opaque() {
        let m = model(vec![blended("w", Some(0), 1.0)], vec![png(0.5)], vec![quad("a", 0)]);
        let share = opaque_shares(&m)[0].unwrap();
        assert!((share - 0.5).abs() < 0.1, "{share}");
        assert!(share < OPAQUE_SHARE);
    }

    /// A material whose own alpha is below one is see-through whatever its texture says, and one
    /// with no image has nothing to judge by: neither is measured.
    #[test]
    fn only_textured_materials_at_full_alpha_are_measured() {
        let m = model(
            vec![blended("tinted", Some(0), 0.25), blended("plain", None, 1.0)],
            vec![png(1.0)],
            vec![quad("a", 0), quad("b", 1)],
        );
        assert_eq!(opaque_shares(&m), vec![None, None]);
    }
}
