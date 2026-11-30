//! The input as the arrangement sees it: vertices welded where they are exactly equal (never by
//! distance), triangles with exact planes, and the point store every constructed point goes into.

use std::cmp::Ordering;
use fixedhash::HashMap;

use exact::{orient2d_exact, orient2d_filter, Plane, Point, P3};

/// One input triangle.
pub struct Face {
    pub v: [u32; 3],
    pub plane: Plane,
    /// Axis the face is projected along for 2D work, and the sign of its normal on that axis:
    /// with `sigma` applied, the face's own corners are counter-clockwise.
    pub axis: usize,
    pub sigma: Ordering,
    /// Which operand (0 or 1) the face bounds.
    pub label: u8,
    /// Which input mesh it came from: faces of one clean mesh never cross each other.
    pub part: u32,
    /// The input triangle this face came from.
    pub source: u32,
}

/// Every point of the arrangement, each stored once: two points are the same point exactly when
/// their exact values are equal.
pub struct Store {
    pub pts: Vec<Point>,
    ids: HashMap<Vec<u8>, u32>,
    /// Input edges (as sorted vertex pairs) each built point is known to lie strictly inside,
    /// because it was made as that edge's crossing with something. Knowing it saves the exact
    /// test, which cannot be settled in floats when the answer is "exactly on it".
    on_edges: Vec<Vec<(u32, u32)>>,
}

impl Store {
    pub fn insert(&mut self, p: Point) -> u32 {
        let key = p.key();
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.pts.len() as u32;
        self.pts.push(p);
        self.on_edges.push(Vec::new());
        self.ids.insert(key, id);
        id
    }

    /// Records that point `p` lies strictly inside input edge `a`-`b`.
    pub fn note_on_edge(&mut self, p: u32, a: u32, b: u32) {
        if p == a || p == b {
            return;
        }
        let e = (a.min(b), a.max(b));
        let known = &mut self.on_edges[p as usize];
        if !known.contains(&e) {
            known.push(e);
        }
    }

    /// Whether `p` is known to be on input edge `e` (its ends included).
    fn on_edge(&self, p: u32, e: (u32, u32)) -> bool {
        p == e.0 || p == e.1 || self.on_edges[p as usize].contains(&e)
    }

    /// Whether three points are known to lie on one input edge.
    fn known_collinear(&self, a: u32, b: u32, c: u32) -> bool {
        [a, b, c].iter().any(|&p| {
            self.on_edges[p as usize].iter().any(|&e| self.on_edge(a, e) && self.on_edge(b, e) && self.on_edge(c, e))
        })
    }

    pub fn coords(&self, id: u32) -> P3 {
        self.pts[id as usize].to_f64()
    }
}

/// Where a point lies relative to a face it is known to be in the plane of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loc {
    Outside,
    Inside,
    /// On the edge from corner k to corner k + 1, strictly between them.
    Edge(usize),
    Corner(usize),
}

impl Face {
    /// 2D orientation in this face's projection, signed so that its own corners give `Greater`.
    pub fn orient(&self, store: &Store, a: u32, b: u32, c: u32) -> Ordering {
        let p = &store.pts;
        let (pa, pb, pc) = (&p[a as usize], &p[b as usize], &p[c as usize]);
        let s = orient2d_filter(pa, pb, pc, self.axis).unwrap_or_else(|| {
            if store.known_collinear(a, b, c) { Ordering::Equal } else { orient2d_exact(pa, pb, pc, self.axis) }
        });
        if self.sigma == Ordering::Less { s.reverse() } else { s }
    }

    pub fn locate(&self, store: &Store, p: u32) -> Loc {
        let [a, b, c] = self.v;
        if p == a {
            return Loc::Corner(0);
        }
        if p == b {
            return Loc::Corner(1);
        }
        if p == c {
            return Loc::Corner(2);
        }
        for (k, (u, v)) in [(a, b), (b, c), (c, a)].into_iter().enumerate() {
            if store.on_edges[p as usize].contains(&(u.min(v), u.max(v))) {
                return Loc::Edge(k);
            }
        }
        let o = [self.orient(store, a, b, p), self.orient(store, b, c, p), self.orient(store, c, a, p)];
        Self::classify(o)
    }

    fn classify(o: [Ordering; 3]) -> Loc {
        if o.contains(&Ordering::Less) {
            return Loc::Outside;
        }
        let zeros: Vec<usize> = (0..3).filter(|&k| o[k] == Ordering::Equal).collect();
        match zeros.as_slice() {
            [] => Loc::Inside,
            [k] => Loc::Edge(*k),
            [0, 1] => Loc::Corner(1),
            [1, 2] => Loc::Corner(2),
            [0, 2] => Loc::Corner(0),
            _ => Loc::Outside, // a degenerate face; never built
        }
    }

    /// Whether the segment between two points of the (closed) face runs along its boundary: both
    /// ends on one edge, corners included. Otherwise, the face being convex, it crosses the inside.
    pub fn along_boundary(&self, store: &Store, a: u32, b: u32) -> bool {
        let edges = |l: Loc| -> [bool; 3] {
            match l {
                Loc::Edge(k) => std::array::from_fn(|e| e == k),
                Loc::Corner(k) => std::array::from_fn(|e| e == k || (e + 1) % 3 == k),
                _ => [false; 3],
            }
        };
        let (ea, eb) = (edges(self.locate(store, a)), edges(self.locate(store, b)));
        (0..3).any(|e| ea[e] && eb[e])
    }

    pub fn corners(&self, vertices: &[P3]) -> [P3; 3] {
        self.v.map(|i| vertices[i as usize])
    }
}

/// Welds exactly equal vertices and builds faces, dropping triangles with repeated corners or no
/// area (they bound nothing).
pub fn build(vertices: &[P3], triangles: &[[u32; 3]], parts: &[u32], b_from: u32) -> (Vec<P3>, Vec<Face>, Store) {
    let mut ids: HashMap<[u64; 3], u32> = HashMap::default();
    let mut welded: Vec<P3> = Vec::new();
    let remap: Vec<u32> = vertices
        .iter()
        .map(|p| {
            let key = p.map(|x| if x == 0.0 { 0u64 } else { x.to_bits() }); // -0 is 0
            *ids.entry(key).or_insert_with(|| {
                welded.push(*p);
                (welded.len() - 1) as u32
            })
        })
        .collect();
    let mut faces = Vec::new();
    for (i, t) in triangles.iter().enumerate() {
        let v = t.map(|k| remap[k as usize]);
        if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
            continue;
        }
        let plane = Plane::through(welded[v[0] as usize], welded[v[1] as usize], welded[v[2] as usize]);
        if plane.is_degenerate() {
            continue;
        }
        let (axis, sigma) = plane.dominant_axis();
        let part = parts.get(i).copied().unwrap_or(0);
        faces.push(Face { v, plane, axis, sigma, label: (part >= b_from) as u8, part, source: i as u32 });
    }
    let mut store = Store { pts: Vec::with_capacity(welded.len()), ids: HashMap::default(), on_edges: Vec::new() };
    for p in &welded {
        store.insert(Point::from_f64(*p));
    }
    (welded, faces, store)
}

/// Lexicographic order of exact points; along any line this is the order along it.
pub fn cmp_lex(store: &Store, a: u32, b: u32) -> Ordering {
    let (pa, pb) = (&store.pts[a as usize], &store.pts[b as usize]);
    for k in 0..3 {
        let c = exact::cmp_coord(pa, pb, k);
        if c != Ordering::Equal {
            return c;
        }
    }
    Ordering::Equal
}
