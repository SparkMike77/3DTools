//! Graphs given as undirected edge lists over nodes 0..n.

/// Connected parts: (how many, each node's part, numbered from 0 in order of first node).
pub fn components(n: usize, a: &[u32], b: &[u32]) -> (usize, Vec<u32>) {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(p: &mut [u32], mut x: u32) -> u32 {
        while p[x as usize] != x {
            p[x as usize] = p[p[x as usize] as usize];
            x = p[x as usize];
        }
        x
    }
    for (&u, &v) in a.iter().zip(b) {
        let (ru, rv) = (find(&mut parent, u), find(&mut parent, v));
        if ru != rv {
            let (lo, hi) = (ru.min(rv), ru.max(rv));
            parent[hi as usize] = lo;
        }
    }
    let mut label = vec![u32::MAX; n];
    let mut next = 0u32;
    let mut out = vec![0u32; n];
    for i in 0..n {
        let r = find(&mut parent, i as u32) as usize;
        if label[r] == u32::MAX {
            label[r] = next;
            next += 1;
        }
        out[i] = label[r];
    }
    (next as usize, out)
}

/// Each node's predecessor on a breadth-first walk from `root` (-1 for the root and for nodes
/// it does not reach). Neighbours are visited in the order their edges are given.
pub fn bfs_predecessors(n: usize, a: &[u32], b: &[u32], root: u32) -> Vec<i64> {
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
    let mut pred = vec![-1i64; n];
    let mut seen = vec![false; n];
    let mut queue = std::collections::VecDeque::from([root]);
    seen[root as usize] = true;
    while let Some(u) = queue.pop_front() {
        for &v in &adj[start[u as usize]..start[u as usize + 1]] {
            if !seen[v as usize] {
                seen[v as usize] = true;
                pred[v as usize] = u as i64;
                queue.push_back(v);
            }
        }
    }
    pred
}

/// For each query edge (u, v): how many nodes are neighbours of both, and each node's degree
/// (distinct neighbours).
pub fn common_neighbours(n: usize, a: &[u32], b: &[u32], qa: &[u32], qb: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let mut nb: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (&u, &v) in a.iter().zip(b) {
        nb[u as usize].push(v);
        nb[v as usize].push(u);
    }
    for l in nb.iter_mut() {
        l.sort_unstable();
        l.dedup();
    }
    let common = qa
        .iter()
        .zip(qb)
        .map(|(&u, &v)| {
            let (x, y) = (&nb[u as usize], &nb[v as usize]);
            let (mut i, mut j, mut c) = (0, 0, 0u32);
            while i < x.len() && j < y.len() {
                match x[i].cmp(&y[j]) {
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                    std::cmp::Ordering::Equal => {
                        c += 1;
                        i += 1;
                        j += 1;
                    }
                }
            }
            c
        })
        .collect();
    (common, nb.iter().map(|l| l.len() as u32).collect())
}
