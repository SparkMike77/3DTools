//! Medallions, coins and tags: a round disc with a raised rim and raised text.

use serde_json::json;

use crate::geom::{circle, disc, minus, shape, shape1};
use crate::{Inputs, Maker, Param, Values};
use forms::layers::{stack, Layer};
use forms::profile::{boolean, Op, TOL};
use forms::{Shape, Solid};

pub fn makers() -> Vec<Maker> {
    vec![Maker::new("medallion", "Medallion", "Gifts",
        "A round medallion or tag with raised text inside a rim, and a hole to hang it from. The text can come out as its own object, to print in a second colour.",
        vec![
            Param::new("text", "Text", "text", json!("Hello\nWorld")),
            Param::new("family", "Font", "font", json!("Arial")),
            Param::new("style", "Style", "style", json!("Bold")),
            Param::num("diameter", "Diameter", 50.0, 10.0, 300.0, 1.0).unit("mm"),
            Param::num("thickness", "Thickness", 3.0, 0.6, 20.0, 0.2).unit("mm"),
            Param::num("relief", "Text and rim height", 1.0, 0.2, 10.0, 0.2).unit("mm"),
            Param::num("rim", "Rim width (0 = none)", 2.0, 0.0, 20.0, 0.5).unit("mm"),
            Param::num("size", "Text size (0 = fit)", 0.0, 0.0, 100.0, 0.5).unit("mm").help("Height of capital letters"),
            Param::num("hole", "Hanging hole", 4.0, 0.0, 20.0, 0.5).unit("mm").help("Diameter, near the top edge (0 for none)"),
            Param::flag("separate", "Text as its own object", false).help("For a second colour"),
        ],
        false, &["Medallion", "Medallion text"], make)]
}

fn scaled(shapes: &[Shape], k: f64, dy: f64) -> Vec<Shape> {
    let m = |r: &Vec<[f64; 2]>| r.iter().map(|p| [p[0] * k, p[1] * k - dy]).collect::<Vec<_>>();
    shapes.iter().map(|s| Shape::new(m(&s.outer), s.holes.iter().map(m).collect())).collect()
}

fn make(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let (diameter, rim, hole) = (v.f("diameter"), v.f("rim"), v.f("hole"));
    let r = diameter / 2.0;
    let r_in = if rim > 0.0 { r - rim - 1.0 } else { r - 1.5 };   // text stays this far inside
    let mut body = vec![disc(r, 0.0, 0.0, 0.0)];
    let mut hole_c = None;
    if hole > 0.0 {
        let c = [0.0, r - rim - hole / 2.0 - 1.2];
        body = minus(&body, &[&[shape1(circle(hole / 2.0, c[0], c[1], None))]]);
        hole_c = Some(c);
    }
    let mut letters: Vec<Shape> = Vec::new();
    if !v.s("text").trim().is_empty() {
        let size = v.f("size");
        let font = fonts::find_font(v.s("family"), v.s("style"))?;
        letters = fonts::text_shapes(v.s("text"), &font, if size != 0.0 { size } else { 10.0 }, 0.0, 1.3, "center")?;
        if v.f("size") == 0.0 {
            // fit the text's box into the inner circle
            let mut half = [0.0f64; 2];
            for s in &letters {
                for p in &s.outer {
                    half[0] = half[0].max(p[0].abs());
                    half[1] = half[1].max(p[1].abs());
                }
            }
            let k = 0.92 * r_in / half[0].hypot(half[1]);
            letters = scaled(&letters, k, 0.0);
        }
        if let Some(c) = hole_c {
            // move the text down if it would run into the hole
            let top = letters.iter().flat_map(|s| s.outer.iter().map(|p| p[1])).fold(f64::NEG_INFINITY, f64::max);
            let clash = c[1] - hole / 2.0 - 1.0;
            if top > clash {
                letters = scaled(&letters, 1.0, top - clash);
            }
        }
        letters = boolean(&letters, &[disc(r_in, 0.0, 0.0, 0.0)], Op::Intersect, TOL);
    }
    let thickness = v.f("thickness");
    let top = thickness + v.f("relief");
    let mut layers: Vec<Layer> = vec![(0.0, thickness, body)];
    if rim > 0.0 {
        let raised = vec![shape(circle(r, 0.0, 0.0, None), vec![circle(r - rim, 0.0, 0.0, None)])];
        let cut: Vec<Shape> = hole_c.map(|c| vec![shape1(circle(hole / 2.0, c[0], c[1], None))]).unwrap_or_default();
        layers.push((thickness, top, minus(&raised, &[&cut])));
    }
    let separate = v.b("separate");
    if !letters.is_empty() && !separate {
        layers.push((thickness, top, letters.clone()));
    }
    let mut parts = vec![stack(&layers, "Medallion")?];
    if !letters.is_empty() && separate {
        parts.push(stack(&[(thickness, top, letters)], "Medallion text")?);
    }
    Ok(parts)
}
