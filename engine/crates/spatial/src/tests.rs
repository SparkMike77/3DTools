use crate::graph::{bfs_predecessors, common_neighbours, components};
use crate::hull::{hull2d, hull3d};
use crate::kdtree::KdTree;
use crate::solve::harmonic;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn kdtree_agrees_with_brute_force() {
    let mut rng = Lcg(5);
    for dim in [2usize, 3, 4] {
        let pts: Vec<f64> = (0..600 * dim).map(|_| rng.next()).collect();
        let t = KdTree::new(&pts, dim);
        let d2 = |i: usize, q: &[f64]| (0..dim).map(|k| (pts[i * dim + k] - q[k]).powi(2)).sum::<f64>();
        for _ in 0..50 {
            let q: Vec<f64> = (0..dim).map(|_| rng.next()).collect();
            let brute = (0..600).min_by(|&a, &b| d2(a, &q).total_cmp(&d2(b, &q))).unwrap();
            let (d, i) = t.nearest(&q, f64::INFINITY).unwrap();
            assert_eq!(i as usize, brute);
            assert!((d - d2(brute, &q).sqrt()).abs() < 1e-12);
            assert!(t.nearest(&q, d * 0.999).is_none());
            let within: Vec<u32> = (0..600u32).filter(|&i| d2(i as usize, &q) <= 0.01).collect();
            assert_eq!(t.within(&q, 0.1), within);
        }
        let pairs = t.pairs(0.05);
        let brute: Vec<(u32, u32)> = (0..600u32)
            .flat_map(|i| (i + 1..600).map(move |j| (i, j)))
            .filter(|&(i, j)| d2(i as usize, &pts[j as usize * dim..(j as usize + 1) * dim]) <= 0.0025)
            .collect();
        assert_eq!(pairs, brute);
        assert_eq!(t.count_pairs(0.05), brute.len() as u64);
    }
    // repeated points
    let t = KdTree::new(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0], 3);
    assert_eq!(t.pairs(0.0), vec![(0, 1)]);
}

#[test]
fn graphs() {
    let (n, lab) = components(6, &[0, 1, 4], &[1, 2, 5]);
    assert_eq!(n, 3);
    assert_eq!(lab, vec![0, 0, 0, 1, 2, 2]);
    let pred = bfs_predecessors(5, &[0, 0, 1, 2], &[1, 2, 3, 3], 0);
    assert_eq!(pred, vec![-1, 0, 0, 1, -1]);
    let (c, deg) = common_neighbours(4, &[0, 1, 2, 0], &[1, 2, 0, 3], &[0], &[1]);
    assert_eq!(c, vec![1]);
    assert_eq!(deg, vec![3, 2, 2, 1]);
}

#[test]
fn hulls() {
    // a cube's corners plus points inside and on its faces
    let mut pts: Vec<[f64; 3]> = (0..8).map(|i| [(i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64]).collect();
    let mut rng = Lcg(9);
    for _ in 0..200 {
        pts.push([rng.next(), rng.next(), rng.next()]);
    }
    pts.push([0.5, 0.5, 1.0]);
    let t = hull3d(&pts).unwrap();
    let mut used: Vec<u32> = t.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    // every corner, and nothing from inside (a point on a face may stay as a vertex of it)
    assert!((0..8).all(|i| used.contains(&i)));
    assert!(used.iter().all(|&i| i < 8 || i == 208), "{used:?}");
    // closed, and turned outward: volume 1
    let vol: f64 = t
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| pts[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        })
        .sum();
    assert!((vol - 1.0).abs() < 1e-12, "{vol}");
    assert!(hull3d(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]]).is_err());

    let sq = [[0.0, 0.0], [1.0, 0.0], [0.5, 0.5], [1.0, 1.0], [0.0, 1.0], [0.5, 0.0]];
    assert_eq!(hull2d(&sq).unwrap(), vec![0, 1, 3, 4]);
    assert!(hull2d(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_err());
}

#[test]
fn harmonic_fill_is_linear_on_a_path() {
    // 0 - 1 - 2 - 3 - 4 with the ends known: the middle runs evenly between them
    let v = harmonic(5, &[0, 1, 2, 3], &[1, 2, 3, 4], &[0.0, 0.0, 0.0, 0.0, 8.0], &[true, false, false, false, true]);
    for (k, x) in v.iter().enumerate() {
        assert!((x - 2.0 * k as f64).abs() < 1e-9, "{v:?}");
    }
}
