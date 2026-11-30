//! Cookie cutter: a thin blade around an outline, with a wider grip lip along the bottom edge.

use serde_json::json;

use crate::geom::{bounds, centred, extent, grow, minus};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::profile::union;
use forms::{Shape, Solid};

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("cookie", "Cookie cutter", "Kitchen",
        "A cutter from a drawing or photo (dark shape on light), or from the selected 2D shape. The lip is printed on the plate and becomes the top you press on.",
        vec![
            Param::new("image", "Picture", "image", json!(null)).help("A drawing or photo of the shape; ignored when a 2D shape is selected"),
            Param::num("threshold", "Threshold", 50.0, 5.0, 95.0, 5.0).unit("%").help("Where dark turns into light"),
            Param::flag("invert", "Light shape on dark", false),
            Param::num("size", "Size (longest side)", 80.0, 10.0, 300.0, 5.0).unit("mm"),
            Param::num("height", "Cutter height", 15.0, 3.0, 60.0, 1.0).unit("mm"),
            Param::num("blade", "Blade thickness", 1.2, 0.4, 5.0, 0.1).unit("mm"),
            Param::num("lip", "Grip lip (0 = none)", 4.0, 0.0, 20.0, 0.5).unit("mm"),
            Param::num("lip_height", "Lip height", 2.0, 0.4, 10.0, 0.2).unit("mm").show(json!({"lip": "nonzero"})),
            Param::flag("holes", "Cut inner holes too", false).help("Also cut the holes inside the shape (eyes, say)"),
            Param::num("smoothing", "Smoothing", 1.5, 0.0, 5.0, 0.5).help("Blurs the picture first: smoother outline"),
        ],
        true, &[], make)]
}

/// The outline a maker works from: the selected 2D shapes, else the one traced from its picture
/// (dark on light, or light on dark with `invert`; `threshold` 0..1; `smoothing` in pixels).
pub fn outline(v: &Values, inputs: &Inputs, smoothing: f64) -> Result<Vec<Shape>, String> {
    if let Some(s) = inputs.shapes.as_ref().filter(|s| !s.is_empty()) {
        return Ok(union(s));
    }
    let image = v.s("image");
    if image.is_empty() {
        return Err("pick a picture (or select a 2D shape) for the cutter's outline".into());
    }
    let data = std::fs::read(image).map_err(|e| format!("could not read {image}: {e}"))?;
    outline_shapes(&data, 100.0, v.f("threshold") / 100.0, v.b("invert"), smoothing, 600)
}

/// The dark parts of a picture (or the light parts) as 2D shapes `width` mm across, centred:
/// the traced outlines simplified to a quarter pixel, specks of under 4 square pixels dropped.
pub fn outline_shapes(data: &[u8], width: f64, threshold: f64, invert: bool, smoothing: f64, max_px: usize) -> Result<Vec<Shape>, String> {
    use forms::profile::{area, clean, simplify};
    let (rings, w, _) = inspect::trace::picture_contours(data, max_px, smoothing, threshold as f32, !invert)?;
    let px = width / w as f64;
    let mut outers: Vec<(usize, Shape)> = Vec::new();
    for (i, (ring, parent)) in rings.into_iter().enumerate() {
        let Some(r) = clean(&simplify(&ring, 0.25), 1e-9) else { continue };
        match parent {
            None => {
                if area(&r).abs() >= 4.0 {
                    outers.push((i, Shape::new(r, vec![])));   // specks of a couple of pixels go
                }
            }
            Some(p) => {
                if area(&r).abs() > 1.0 {
                    if let Some((_, s)) = outers.iter_mut().find(|(k, _)| *k == p) {
                        s.holes.push(r);
                    }
                }
            }
        }
    }
    if outers.is_empty() {
        return Err("no shape found: try another threshold, or invert".into());
    }
    let shapes: Vec<Shape> = outers.into_iter().map(|(_, s)| s).collect();
    let scaled = centred(&shapes, [0.0, 0.0], px);
    let (lo, hi) = bounds(&scaled);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    Ok(scaled.iter().map(|s| {
        let m = |r: &Vec<[f64; 2]>| r.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).collect::<Vec<_>>();
        Shape::new(m(&s.outer), s.holes.iter().map(m).collect())
    }).collect())
}

/// Outer rings only.
pub fn outers(shapes: &[Shape]) -> Vec<Shape> {
    shapes.iter().map(|s| Shape::new(s.outer.clone(), vec![])).collect()
}

fn make(v: &Values, inputs: &Inputs) -> Result<Vec<Solid>, String> {
    let mut out = outline(v, inputs, v.f("smoothing"))?;
    if !v.b("holes") {
        out = union(&outers(&out));
    }
    let (lo, hi) = bounds(&out);
    let k = v.f("size") / (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let out = centred(&out, c, k);
    // tiny islands (specks in a photo) would become tiny towers: keep what is at least 3 mm across
    let big: Vec<Shape> = out.iter().filter(|s| {
        let e = extent(&s.outer);
        e[0].min(e[1]) >= 3.0
    }).cloned().collect();
    let out = if big.is_empty() { out } else { big };
    let (blade, height, lip) = (v.f("blade"), v.f("height"), v.f("lip"));
    let blade_ring = minus(&grow(&out, blade)?, &[&out]);
    let mut layers: Vec<Layer> = vec![(0.0, height, blade_ring)];
    if lip > 0.0 {
        layers.push((0.0, v.f("lip_height").min(height), minus(&grow(&out, blade + lip)?, &[&out])));
    }
    Ok(vec![stack(&layers, "Cookie cutter")?])
}
