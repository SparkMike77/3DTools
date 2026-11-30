//! The harmonic fill: given a graph and values at some of its nodes, the values at the rest that
//! make each the mean of its neighbours (a discrete Laplace equation), by conjugate gradients.

/// `values` at the nodes where `known`, filled in at the others. Edges are undirected (each listed
/// once, repeats count twice). Unknown nodes with no path to a known one come out 0.
pub fn harmonic(n: usize, a: &[u32], b: &[u32], values: &[f64], known: &[bool]) -> Vec<f64> {
    let mut start = vec![0usize; n + 1];
    for (&u, &v) in a.iter().zip(b) {
        start[u as usize + 1] += 1;
        start[v as usize + 1] += 1;
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut adj = vec![0u32; start[n]];
    for (&u, &v) in a.iter().zip(b) {
        adj[fill[u as usize]] = v;
        fill[u as usize] += 1;
        adj[fill[v as usize]] = u;
        fill[v as usize] += 1;
    }
    let unknown: Vec<usize> = (0..n).filter(|&i| !known[i]).collect();
    let mut out = values.to_vec();
    if unknown.is_empty() {
        return out;
    }
    let mut pos = vec![usize::MAX; n];
    for (k, &i) in unknown.iter().enumerate() {
        pos[i] = k;
    }
    let m = unknown.len();
    // A x = rhs: degree on the diagonal, minus one per edge to another unknown; rhs = the known
    // neighbours' values
    let deg: Vec<f64> = unknown.iter().map(|&i| (start[i + 1] - start[i]) as f64).collect();
    let mut rhs = vec![0.0; m];
    for (k, &i) in unknown.iter().enumerate() {
        for &j in &adj[start[i]..start[i + 1]] {
            if known[j as usize] {
                rhs[k] += values[j as usize];
            }
        }
    }
    let apply = |x: &[f64], y: &mut [f64]| {
        for (k, &i) in unknown.iter().enumerate() {
            let mut s = deg[k] * x[k];
            for &j in &adj[start[i]..start[i + 1]] {
                let p = pos[j as usize];
                if p != usize::MAX {
                    s -= x[p];
                }
            }
            y[k] = s;
        }
    };
    // Jacobi-preconditioned conjugate gradients (nodes with no neighbours stay 0)
    let inv: Vec<f64> = deg.iter().map(|&d| if d > 0.0 { 1.0 / d } else { 0.0 }).collect();
    let mut x: Vec<f64> = (0..m).map(|k| rhs[k] * inv[k]).collect();
    let mut ax = vec![0.0; m];
    apply(&x, &mut ax);
    let mut r: Vec<f64> = (0..m).map(|k| if deg[k] > 0.0 { rhs[k] - ax[k] } else { 0.0 }).collect();
    let mut z: Vec<f64> = r.iter().zip(&inv).map(|(a, b)| a * b).collect();
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    let norm_b = rhs.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-300);
    let mut ap = vec![0.0; m];
    for _ in 0..(10 * m + 100) {
        if r.iter().map(|v| v * v).sum::<f64>().sqrt() <= 1e-12 * norm_b {
            break;
        }
        apply(&p, &mut ap);
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if pap.abs() < 1e-300 {
            break;
        }
        let alpha = rz / pap;
        for k in 0..m {
            x[k] += alpha * p[k];
            r[k] -= alpha * ap[k];
        }
        for k in 0..m {
            z[k] = r[k] * inv[k];
        }
        let rz_new: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
        let beta = rz_new / rz;
        rz = rz_new;
        for k in 0..m {
            p[k] = z[k] + beta * p[k];
        }
    }
    for (k, &i) in unknown.iter().enumerate() {
        out[i] = x[k];
    }
    out
}
