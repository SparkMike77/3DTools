//! A look at a figure while working on it: front, three-quarter, side and back views as a PNG,
//! the body grey and each item its own colour.
//!
//!     cargo run --release -p figures --example look -- out.png body=female pose=Idle_Loop@50 top=g_shirt hair=g_long hand_right=sword ...
//!
//! Keys: body, height (cm), weight, muscle (%), pose (name[@percent] or stand/a_pose/t_pose),
//! head (an item id, or a mesh file of a scan: .stl), any slot id (top, coat, legs, feet, hat,
//! hair, beard, back, belt, hip_left, hip_right, hand_left, hand_right), size=WxH; shape.KEY (%,
//! see figures::shape::KEYS), bust (%).

use figures::math::V3;
use figures::{Body, Build, HeadSwap, Pose, Slot};

const COLOURS: [[u8; 3]; 15] = [
    [205, 175, 150],
    [214, 98, 82], [86, 140, 206], [92, 170, 110], [204, 160, 70], [160, 110, 190], [80, 180, 180],
    [220, 130, 170], [140, 120, 90], [120, 200, 90], [230, 200, 90], [90, 110, 160], [200, 90, 140], [110, 160, 200], [150, 160, 175],
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = &args[0];
    let mut b = Build::default();
    let mut size = (1400usize, 700usize);
    let mut focus: Option<String> = None;
    // only=SLOT: that slot's raw part alone, no body
    let mut only: Option<Slot> = None;
    for a in &args[1..] {
        let (k, v) = a.split_once('=').expect("key=value");
        match k {
            "body" => b.body = Body::from_id(v).expect("body"),
            "bust" => b.shape.bust = Some(v.parse::<f64>().unwrap() / 100.0),
            k if k.starts_with("shape.") => assert!(b.shape.set(&k[6..], v.parse::<f64>().unwrap() / 100.0), "no shape setting {k}"),
            "height" => b.height = v.parse::<f64>().unwrap() / 100.0,
            "weight" => b.weight = v.parse().unwrap(),
            "muscle" => b.muscle = v.parse::<f64>().unwrap() / 100.0,
            "thickness" => b.thickness = v.parse().unwrap(),
            "pose" => {
                b.pose = match v {
                    "stand" => Pose::Standing { arms_down: 75.0 },
                    "a_pose" => Pose::Standing { arms_down: 45.0 },
                    "t_pose" => Pose::Standing { arms_down: 0.0 },
                    _ => {
                        let (n, m) = v.split_once('@').unwrap_or((v, "50"));
                        Pose::Animation { name: n.into(), moment: m.parse::<f64>().unwrap() / 100.0 }
                    }
                }
            }
            "head" => {
                b.head_swap = if v.ends_with(".stl") {
                    let data = std::fs::read(v).unwrap();
                    let n = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
                    let mut positions = Vec::new();
                    let mut triangles = Vec::new();
                    let mut index = std::collections::HashMap::new();
                    for i in 0..n {
                        let mut tri = [0u32; 3];
                        for (c, slot) in tri.iter_mut().enumerate() {
                            let o = 84 + i * 50 + 12 + c * 12;
                            let p: [f32; 3] = std::array::from_fn(|k| f32::from_le_bytes(data[o + 4 * k..o + 4 * k + 4].try_into().unwrap()));
                            // Z up, facing -Y (3DTools) to Y up, facing +Z
                            let key = p.map(f32::to_bits);
                            *slot = *index.entry(key).or_insert_with(|| { positions.push([p[0] as f64, p[2] as f64, -p[1] as f64]); positions.len() as u32 - 1 });
                        }
                        triangles.push(tri);
                    }
                    HeadSwap::Scan { positions, triangles, size: 1.0, turn: 0.0, tilt: 0.0, lift: 0.0, true_size: None }
                } else {
                    HeadSwap::Item(v.into())
                }
            }
            "turn" => {
                if let HeadSwap::Scan { turn, .. } = &mut b.head_swap {
                    *turn = v.parse().unwrap();
                }
            }
            "true_size" => {
                if let HeadSwap::Scan { true_size, .. } = &mut b.head_swap {
                    *true_size = Some(0.001);
                }
            }
            "tilt" => {
                if let HeadSwap::Scan { tilt, .. } = &mut b.head_swap {
                    *tilt = v.parse().unwrap();
                }
            }
            "focus" => focus = Some(v.to_string()),
            "size" => {
                let (w, h) = v.split_once('x').unwrap();
                size = (w.parse().unwrap(), h.parse().unwrap());
            }
            "parts" | "obj" | "model" | "clip" => {}
            "only" => only = Some(Slot::from_id(v).expect("slot")),
            _ => b.wear.push((Slot::from_id(k).unwrap_or_else(|| panic!("no slot {k}")), v.to_string())),
        }
    }
    // parts=DIR: render the STL files there instead (named NN_RRGGBB.stl: Z up, mm, facing -Y)
    if let Some(dir) = args.iter().find_map(|a| a.strip_prefix("parts=")) {
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "stl")).collect();
        files.sort();
        let mut meshes: Vec<(Vec<V3>, Vec<[u32; 3]>, [u8; 3])> = Vec::new();
        for f in files {
            let data = std::fs::read(&f).unwrap();
            let rgb = u32::from_str_radix(f.file_stem().unwrap().to_str().unwrap().split('_').nth(1).unwrap_or("c0c0c0"), 16).unwrap_or(0xc0c0c0);
            let n = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
            let mut v = Vec::new();
            let mut t = Vec::new();
            for i in 0..n {
                for c in 0..3 {
                    let o = 84 + i * 50 + 12 + c * 12;
                    let p: [f32; 3] = std::array::from_fn(|k| f32::from_le_bytes(data[o + 4 * k..o + 4 * k + 4].try_into().unwrap()));
                    v.push([p[0] as f64, p[2] as f64, -p[1] as f64]);
                }
                t.push([3 * i as u32, 3 * i as u32 + 1, 3 * i as u32 + 2]);
            }
            meshes.push((v, t, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]));
        }
        let refs: Vec<(&[V3], &[[u32; 3]], [u8; 3])> = meshes.iter().map(|(v, t, c)| (v.as_slice(), t.as_slice(), *c)).collect();
        render(out, size, &refs, focus.as_deref(), None);
        return;
    }
    // model=ID [clip=NAME@percent]: one of the Models menu's models, posed, each colour its own
    if let Some(id) = args.iter().find_map(|a| a.strip_prefix("model=")) {
        let clip = args.iter().find_map(|a| a.strip_prefix("clip="));
        let (name, moment) = clip.map_or((None, 0.0), |c| {
            let (n, m) = c.split_once('@').unwrap_or((c, "50"));
            (Some(n), m.parse::<f64>().unwrap() / 100.0)
        });
        let parts = figures::models::posed(id, name, moment).unwrap_or_else(|e| panic!("{e}"));
        let (lo, hi) = parts.iter().flat_map(|p| p.positions.iter()).fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))));
        eprintln!("box {lo:.3?} .. {hi:.3?}");
        for p in &parts {
            eprintln!("  {} #{:06x}: {} triangles", p.name, p.rgb, p.triangles.len());
        }
        let meshes: Vec<(&[V3], &[[u32; 3]], [u8; 3])> = parts.iter().map(|p| (p.positions.as_slice(), p.triangles.as_slice(), [(p.rgb >> 16) as u8, (p.rgb >> 8) as u8, p.rgb as u8])).collect();
        render(out, size, &meshes, None, None);
        return;
    }
    // obj=FILE: that OBJ alone as modelled (Y up), to see which way it faces
    if let Some(file) = args.iter().find_map(|a| a.strip_prefix("obj=")) {
        let (mut v, mut t) = (Vec::new(), Vec::new());
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let mut it = line.split_whitespace();
            match it.next() {
                Some("v") => v.push(std::array::from_fn::<f64, 3, _>(|_| it.next().unwrap().parse().unwrap())),
                Some("f") => {
                    let ix: Vec<u32> = it.map(|s| {
                        let i: i64 = s.split('/').next().unwrap().parse().unwrap();
                        (if i > 0 { i - 1 } else { v.len() as i64 + i }) as u32
                    }).collect();
                    for k in 1..ix.len() - 1 {
                        t.push([ix[0], ix[k], ix[k + 1]]);
                    }
                }
                _ => {}
            }
        }
        let (lo, hi) = v.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))));
        eprintln!("box {lo:.3?} .. {hi:.3?}");
        // a red marker at the origin
        let o = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]) * 0.03;
        let mv = vec![[-o, -o, -o], [o, -o, -o], [0.0, o, -o], [0.0, 0.0, o]];
        let mt = vec![[0, 1, 2], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
        render(out, size, &[(&v, &t, [190, 190, 196]), (&mv, &mt, [220, 40, 40])], None, None);
        return;
    }
    let t0 = std::time::Instant::now();
    let f = figures::figure(&b).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("figure in {:.2} s: body {} triangles, {} parts", t0.elapsed().as_secs_f64(), f.triangles.len(), f.parts.len());
    let mut meshes: Vec<(&[V3], &[[u32; 3]], [u8; 3])> = if only.is_some() { Vec::new() } else { vec![(&f.positions, &f.triangles, [190, 190, 196])] };
    for p in f.parts.iter().filter(|p| only.is_none_or(|s| p.slot == s)) {
        let c = COLOURS[Slot::ALL.iter().position(|s| *s == p.slot).unwrap()];
        eprintln!("  {:?} {}: {} triangles", p.slot, p.name, p.triangles.len());
        meshes.push((&p.positions, &p.triangles, c));
    }
    // focus=hand_l / hand_r: close on what that hand holds
    if let Some(side) = focus.as_deref().and_then(|f| f.strip_prefix("hand_")) {
        let slot = if side == "l" { Slot::HandLeft } else { Slot::HandRight };
        if let Some(p) = f.parts.iter().find(|p| p.slot == slot) {
            let n = p.positions.len() as f64;
            let c = p.positions.iter().fold([0.0; 3], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n, a[2] + q[2] / n]);
            focus = Some(format!("box:{},{},{},0.12", c[0], c[1], c[2]));
        }
    }
    render(out, size, &meshes, focus.as_deref(), Some(f.positions.iter().map(|p| p[1]).fold(f64::MIN, f64::max)));
}

fn render(out: &str, size: (usize, usize), meshes: &[(&[V3], &[[u32; 3]], [u8; 3])], focus: Option<&str>, body_top: Option<f64>) {
    let (w, h) = size;
    let views = [0.0f64, 35.0, 90.0, 180.0];
    let tile = w / views.len();
    let mut img = vec![[245u8, 245, 248]; w * h];
    // one scale for all views: the figure's tallest extent
    let all: Vec<V3> = meshes.iter().flat_map(|m| m.0.iter().copied()).collect();
    let (lo, hi) = all.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))));
    // focus=head: the top of the body (head and what is on it); focus=hands: the waist up
    let (lo, hi) = match focus {
        Some(b) if b.starts_with("box:") => {
            let v: Vec<f64> = b[4..].split(',').map(|x| x.parse().unwrap()).collect();
            ([v[0] - v[3], v[1] - v[3], v[2] - v[3]], [v[0] + v[3], v[1] + v[3], v[2] + v[3]])
        }
        Some(part) => {
            let body_hi = body_top.unwrap_or_else(|| meshes[0].0.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
            let cut = if part == "head" { body_hi * 0.82 } else { body_hi * 0.35 };
            let sel: Vec<V3> = all.iter().filter(|p| p[1] >= cut && p[1] <= body_hi * 1.25).copied().collect();
            sel.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))))
        }
        None => (lo, hi),
    };
    let span = (hi[1] - lo[1]).max(hi[0] - lo[0]).max(hi[2] - lo[2]) * 1.08;
    let k = (h as f64 / span).min(tile as f64 / span);
    let cy = (lo[1] + hi[1]) / 2.0;
    let cx = (lo[0] + hi[0]) / 2.0;
    let cz = (lo[2] + hi[2]) / 2.0;
    for (vi, yaw) in views.iter().enumerate() {
        let (s, c) = yaw.to_radians().sin_cos();
        let mut zb = vec![f64::MAX; tile * h];
        for (pos, tris, col) in meshes {
            for t in tris.iter() {
                let p: Vec<V3> = t.iter().map(|&i| {
                    let q = pos[i as usize];
                    let q = [q[0] - cx, q[1], q[2] - cz];
                    // camera in front (+Z) looking at -Z, turned by yaw about Y
                    let x = c * q[0] + s * q[2];
                    let z = -s * q[0] + c * q[2];
                    [x * k + tile as f64 / 2.0, h as f64 / 2.0 - (q[1] - cy) * k, -z]
                }).collect();
                let q: Vec<V3> = t.iter().map(|&i| pos[i as usize]).collect();
                let u = [q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]];
                let v = [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]];
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let nn = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-30);
                let light = [0.35 * c + 0.6 * s * 0.0 - 0.3 * s, 0.6, 0.72 * c + 0.3 * s];
                let ln = (light[0] * light[0] + light[1] * light[1] + light[2] * light[2]).sqrt();
                let shade = ((n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / nn / ln).abs() * 0.75 + 0.25;
                let colour = col.map(|x| (x as f64 * shade).min(255.0) as u8);
                let (x0, x1) = (p.iter().map(|a| a[0]).fold(f64::MAX, f64::min).max(0.0) as usize, (p.iter().map(|a| a[0]).fold(f64::MIN, f64::max) + 1.0).min(tile as f64 - 1.0) as usize);
                let (y0, y1) = (p.iter().map(|a| a[1]).fold(f64::MAX, f64::min).max(0.0) as usize, (p.iter().map(|a| a[1]).fold(f64::MIN, f64::max) + 1.0).min(h as f64 - 1.0) as usize);
                let d = (p[1][1] - p[2][1]) * (p[0][0] - p[2][0]) + (p[2][0] - p[1][0]) * (p[0][1] - p[2][1]);
                if d.abs() < 1e-12 || x0 > x1 || y0 > y1 {
                    continue;
                }
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        let w0 = ((p[1][1] - p[2][1]) * (px - p[2][0]) + (p[2][0] - p[1][0]) * (py - p[2][1])) / d;
                        let w1 = ((p[2][1] - p[0][1]) * (px - p[2][0]) + (p[0][0] - p[2][0]) * (py - p[2][1])) / d;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                        if z < zb[y * tile + x] {
                            zb[y * tile + x] = z;
                            img[y * w + vi * tile + x] = colour;
                        }
                    }
                }
            }
        }
    }
    std::fs::write(out, png(w, h, &img)).unwrap();
}

/// An uncompressed (stored) PNG.
fn png(w: usize, h: usize, px: &[[u8; 3]]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend_from_slice(&px[y * w + x]);
        }
    }
    let mut z = vec![0x78, 0x01];
    for (i, chunk) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        z.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc(&c).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

fn crc(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &x in data {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}
