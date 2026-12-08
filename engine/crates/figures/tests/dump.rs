//! `FIGURES_DUMP=<dir> cargo test -p figures --test dump -- --ignored`: STL files of a few
//! figures (Z up, facing -Y), to look at.
use figures::{Body, Build, Pose, figure};

fn stl(path: &str, f: &figures::Figure) {
    let mut b = vec![0u8; 80];
    b.extend((f.triangles.len() as u32).to_le_bytes());
    for t in &f.triangles {
        b.extend([0u8; 12]);
        for &i in t {
            let p = f.positions[i as usize];
            for c in [p[0], -p[2], p[1]] {
                b.extend((c as f32).to_le_bytes());
            }
        }
        b.extend([0u8; 2]);
    }
    std::fs::write(path, b).unwrap();
}

#[test]
#[ignore]
fn dump() {
    let dir = std::env::var("FIGURES_DUMP").unwrap();
    let d = Build::default();
    let builds = [
        ("male", d.clone()),
        ("female", Build { body: Body::Female, height: 1.65, weight: 60.0, ..d.clone() }),
        ("mannequin", Build { body: Body::Mannequin, ..d.clone() }),
        ("heavy", Build { weight: 120.0, muscle: 0.3, ..d.clone() }),
        ("slight", Build { weight: 55.0, muscle: 0.0, ..d.clone() }),
        ("strong", Build { weight: 100.0, muscle: 1.0, shoulders: 1.1, ..d.clone() }),
        ("heroic", Build { head: 1.25, hands: 1.25, ..d.clone() }),
        ("tpose", Build { pose: Pose::Standing { arms_down: 0.0 }, ..d.clone() }),
    ];
    for (name, b) in builds {
        stl(&format!("{dir}/{name}.stl"), &figure(&b).unwrap());
    }
    // FIGURES_POSES=Name@moment,...: those poses too
    for spec in std::env::var("FIGURES_POSES").unwrap_or_default().split(',').filter(|s| !s.is_empty()) {
        let (name, moment) = spec.split_once('@').unwrap_or((spec, "0.5"));
        let b = Build { pose: Pose::Animation { name: name.into(), moment: moment.parse().unwrap() }, ..d.clone() };
        stl(&format!("{dir}/{name}.stl"), &figure(&b).unwrap());
    }
}
