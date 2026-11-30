use crate::*;

fn cube() -> Mesh {
    let v: Vec<[f64; 3]> = (0..8).map(|i| [(i & 1) as f64, ((i >> 1) & 1) as f64 * 2.0, ((i >> 2) & 1) as f64 * 0.5]).collect();
    let t = vec![
        [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
        [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
    ];
    Mesh { vertices: v, triangles: t, name: "cube & <co>".into() }
}

fn same_soup(a: &Mesh, b: &Mesh) -> bool {
    let soup = |m: &Mesh| {
        let mut s: Vec<Vec<u64>> = m.triangles.iter().map(|t| t.iter().flat_map(|&i| m.vertices[i as usize].map(|x| x.to_bits())).collect()).collect();
        s.sort();
        s
    };
    soup(a) == soup(b)
}

#[test]
fn stl_round_trip() {
    let c = cube();
    let bin = write_stl_bytes(&[c.clone()]);
    assert_eq!(bin.len(), 84 + 50 * 12);
    let back = read_stl_bytes(&bin, "x").unwrap();
    assert_eq!(back.vertices.len(), 8);
    assert!(same_soup(&c, &back));
    // the same as ASCII
    let mut a = String::from("solid t\n");
    for t in &c.triangles {
        a.push_str(" facet normal 0 0 0\n  outer loop\n");
        for &i in t {
            let p = c.vertices[i as usize];
            a.push_str(&format!("   vertex {} {} {:e}\n", p[0], p[1], p[2]));
        }
        a.push_str("  endloop\n endfacet\n");
    }
    a.push_str("endsolid t\n");
    let back2 = read_stl_bytes(a.as_bytes(), "x").unwrap();
    assert_eq!(back2, back);
    assert!(read_stl_bytes(b"solid nothing", "x").is_err());
    // a binary file with a wrong count in its header, and one with bytes after the triangles
    let bin = write_stl_bytes(&[c.clone()]);
    let mut zero = bin.clone();
    zero[80..84].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(read_stl_bytes(&zero, "x").unwrap(), back);
    let mut extra = bin.clone();
    extra.extend_from_slice(&[0u8; 7]);
    assert_eq!(read_stl_bytes(&extra, "x").unwrap(), back);
    // -0 and 0 are one corner
    let w = weld(&[[0.0, 0.0, 0.0], [-0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], "");
    assert_eq!(w.vertices.len(), 2);
}

#[test]
fn threemf_round_trip_and_components() {
    let c = cube();
    let pkg = write_3mf_bytes(&[c.clone(), c.clone()], "millimeter");
    let back = read_3mf_bytes(&pkg).unwrap();
    assert_eq!(back.len(), 2);
    assert_eq!(back[0], c);
    // a component, moved and turned, inside a build item that is moved again
    let model = format!(
        r#"<?xml version="1.0"?><model xmlns="{NS_CORE}"><resources>
<object id="1"><mesh><vertices><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices>
<triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
<object id="2"><components><component objectid="1" transform="0 1 0 -1 0 0 0 0 1 10 0 0"/></components></object>
</resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 5"/></build></model>"#
    );
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file("3D/3dmodel.model", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(model.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let m = read_3mf_bytes(&buf.into_inner()).unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].vertices, vec![[10.0, 1.0, 5.0], [9.0, 0.0, 5.0], [10.0, 0.0, 6.0]]);
}

/// A package as a slicer writes it: the build in the main model, each object's mesh in its own
/// model file (the production extension's p:path), in inches.
#[test]
fn threemf_production_paths_and_units() {
    let sub = format!(
        r#"<?xml version="1.0"?><model unit="inch" xmlns="{NS_CORE}"><resources>
<object id="1"><mesh><vertices><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices>
<triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build/></model>"#
    );
    let main = format!(
        r#"<?xml version="1.0"?><model unit="inch" xmlns="{NS_CORE}" xmlns:p="{NS_PROD}"><resources>
<object id="7" name="Bracket"><components><component p:path="/3D/Objects/object_1.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/></components></object>
</resources><build><item objectid="7"/></build></model>"#
    );
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("3D/3dmodel.model", o).unwrap();
        z.write_all(main.as_bytes()).unwrap();
        z.start_file("3D/Objects/object_1.model", o).unwrap();
        z.write_all(sub.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let m = read_3mf_bytes(&buf.into_inner()).unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].name, "Bracket");
    assert_eq!(m[0].vertices, vec![[50.8, 0.0, 0.0], [25.4, 25.4, 0.0], [25.4, 0.0, 25.4]]);
}

#[test]
fn g_format() {
    for (x, s) in [
        (0.0, "0"), (1.0, "1"), (-2.5, "-2.5"), (0.1, "0.1"), (1.0 / 3.0, "0.333333333"),
        (123456789.0, "123456789"), (1234567891.0, "1.23456789e+09"), (0.0001, "0.0001"),
        (0.00001234, "1.234e-05"), (100.0, "100"), (12.000000001, "12"), (-1e-300, "-1e-300"),
    ] {
        assert_eq!(fmt_g(x, 9), s, "{x}");
    }
}

#[test]
fn obj() {
    let src = b"# x\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 5 5 5\no first\nf 1/1/1 2/2/2 3 4\no second\nf -1 -2 -3\n";
    let m = read_obj_bytes(src, "file").unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].name, "first");
    assert_eq!(m[0].triangles, vec![[0, 1, 2], [0, 2, 3]]);
    assert_eq!(m[1].vertices, vec![[1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [5.0, 5.0, 5.0]]);
    assert_eq!(m[1].triangles, vec![[2, 1, 0]]);
    assert!(read_obj_bytes(b"v 0 0 0\n", "f").is_err());
    assert!(read_obj_bytes(b"v 0 0 0\nf 1 2 3\n", "f").is_err());
}
