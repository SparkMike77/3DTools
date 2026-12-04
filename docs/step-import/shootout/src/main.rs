//! Phase 0 shoot-out: truck-stepio vs stepmesh on a set of STEP files.
//! steptest <files...>   (env STL_DIR: write each reader's result as STL there)
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

/// One closed-solid check: every edge used exactly twice, once in each direction.
fn watertight(tris: &[[u32; 3]]) -> bool {
    let mut e: HashMap<(u32, u32), i32> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *e.entry((a, b)).or_default() += 1;
        }
    }
    e.iter().all(|(&(a, b), &n)| n == 1 && e.get(&(b, a)) == Some(&1))
}

fn volume(v: &[[f64; 3]], tris: &[[u32; 3]]) -> f64 {
    tris.iter().map(|t| {
        let (a, b, c) = (v[t[0] as usize], v[t[1] as usize], v[t[2] as usize]);
        (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
    }).sum()
}

struct Res { solids: usize, closed: usize, tris: usize, vol: f64, secs: f64, note: String }

fn write_stl(path: &str, parts: &[(Vec<[f64; 3]>, Vec<[u32; 3]>)]) {
    let n: usize = parts.iter().map(|p| p.1.len()).sum();
    let mut out = vec![0u8; 80];
    out.extend((n as u32).to_le_bytes());
    for (v, t) in parts {
        for t in t {
            out.extend([0f32; 3].iter().flat_map(|x| x.to_le_bytes()));
            for &i in t { for x in v[i as usize] { out.extend((x as f32).to_le_bytes()) } }
            out.extend([0u8; 2]);
        }
    }
    std::fs::write(path, out).unwrap();
}

fn summarize(parts: Vec<(Vec<[f64; 3]>, Vec<[u32; 3]>)>, t0: Instant, note: String, stl: Option<String>) -> Res {
    let closed = parts.iter().filter(|p| !p.1.is_empty() && watertight(&p.1)).count();
    let tris = parts.iter().map(|p| p.1.len()).sum();
    let vol = parts.iter().map(|p| volume(&p.0, &p.1)).sum();
    let secs = t0.elapsed().as_secs_f64();
    if let Some(s) = stl { write_stl(&s, &parts) }
    Res { solids: parts.len(), closed, tris, vol, secs, note }
}

// --- truck ---------------------------------------------------------------------------
fn truck(text: &str, stl: Option<String>) -> Result<Res, String> {
    use truck_assembly::assy::*;
    use truck_meshalgo::prelude::*;
    use truck_stepio::r#in::{convert::*, *};
    let t0 = Instant::now();
    let table = match ruststep::parser::parse(text) {
        Ok(ex) => Table::from_data_section(&ex.data[0]),
        Err(e) => return Err(format!("parse failed: {}", e.to_string().lines().take(3).collect::<Vec<_>>().join(" / "))),
    };
    if std::env::var("TRUCK_RAW").is_ok() {
        // the route truck's own tests take: every shell in the file, no assembly
        let mut parts = Vec::new();
        let mut errs = 0;
        for s in table.shell.values() {
            let Ok(shell) = table.to_compressed_shell(s) else { errs += 1; continue };
            let pre = shell.robust_triangulation(0.01).to_polygon();
            let d = pre.bounding_box().diameter();
            let mut poly = shell.robust_triangulation(d * 0.001).to_polygon();
            poly.put_together_same_attrs(TOLERANCE * 50.0).remove_degenerate_faces().remove_unused_attrs();
            let v: Vec<[f64; 3]> = poly.positions().iter().map(|p| [p.x, p.y, p.z]).collect();
            let t: Vec<[u32; 3]> = poly.faces().triangle_iter().map(|t| [t[0].pos as u32, t[1].pos as u32, t[2].pos as u32]).collect();
            parts.push((v, t));
        }
        return Ok(summarize(parts, t0, format!("raw shells; {errs} shells failed to convert"), stl));
    }
    let assy = table.step_assy().map_err(|e| format!("assembly: {e:?}"))?;
    let assy = assy.par_map(
        |ProductEntity { shape, .. }: &ProductEntity| NodeEntity { shape: shape.clone(), attrs: () },
        |EdgeEntity { matrix, .. }: &AssembleEntity| EdgeEntity { matrix: Matrix4::try_from(matrix).unwrap(), attrs: () },
    );
    let mut parts = Vec::new();
    let mut unmeshed = 0;
    let paths: Vec<_> = assy.top_nodes().flat_map(|top| assy.paths_iter(top.index())).collect();
    for path in paths {
        let m = path.matrix();
        for shape in path.terminal_node().shape() {
            let shells = match shape { ProductShape::Solid(s) => s.boundaries.clone(), ProductShape::Shells(s) => s.clone(), _ => continue };
            for shell in shells {
                let pre = shell.robust_triangulation(0.01).to_polygon();
                let d = pre.bounding_box().diameter();
                let meshed = shell.robust_triangulation(d * 0.001);
                unmeshed += meshed.faces.iter().filter(|f| f.surface.is_none()).count();
                let mut poly = meshed.to_polygon();
                poly.put_together_same_attrs(TOLERANCE * 50.0).remove_degenerate_faces().remove_unused_attrs();
                let v: Vec<[f64; 3]> = poly.positions().iter().map(|p| { let q = m.transform_point(*p); [q.x, q.y, q.z] }).collect();
                let t: Vec<[u32; 3]> = poly.faces().triangle_iter().map(|t| [t[0].pos as u32, t[1].pos as u32, t[2].pos as u32]).collect();
                parts.push((v, t));
            }
        }
    }
    Ok(summarize(parts, t0, if unmeshed > 0 { format!("{unmeshed} faces unmeshed") } else { String::new() }, stl))
}

// --- stepmesh ------------------------------------------------------------------------
fn stepmesh(bytes: &[u8], stl: Option<String>) -> Result<Res, String> {
    let t0 = Instant::now();
    let mut o = stepmesh::Options::default();
    if let Ok(d) = std::env::var("DEFLECTION") { o.linear_deflection = d.parse().unwrap() }
    let mesh = stepmesh::read_step(bytes, &o).map_err(|e| e.to_string())?;
    let parts = mesh.solids.iter().map(|s| {
        (s.positions.clone(), s.triangles.clone())
    }).collect();
    let names: Vec<String> = mesh.solids.iter().map(|s| format!("{:?}", s.name)).collect();
    Ok(summarize(parts, t0, format!("names {}", names.join(", ")), stl))
}

fn show(name: &str, r: std::thread::Result<Result<Res, String>>) -> String {
    match r {
        Err(e) => format!("{name:8} PANIC {}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().chars().take(90).collect::<String>()),
        Ok(Err(e)) => format!("{name:8} FAIL  {}", e.chars().take(110).collect::<String>()),
        Ok(Ok(r)) => format!("{name:8} ok    {:>3} solids {:>3} closed {:>8} tris {:>12.1} mm3 {:>6.2}s {}", r.solids, r.closed, r.tris, r.vol, r.secs, r.note),
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let dir = std::env::var("STL_DIR").ok();
    for p in std::env::args().skip(1) {
        let name = std::path::Path::new(&p).file_name().unwrap().to_string_lossy().to_string();
        let bytes = std::fs::read(&p).unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let stl = |r: &str| dir.as_ref().map(|d| format!("{d}/{name}.{r}.stl"));
        println!("{name}");
        println!("  {}", show("truck", catch_unwind(AssertUnwindSafe(|| truck(&text, stl("truck"))))));
        println!("  {}", show("stepmesh", catch_unwind(AssertUnwindSafe(|| stepmesh(&bytes, stl("stepmesh"))))));
    }
}
