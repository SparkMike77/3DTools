//! cargo run --release --example bench -- <case.bin> <op>
//! case.bin: u32 n, u32 m, n*3 f64 vertices, m*3 u32 triangles, m u8 labels.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data = std::fs::read(&args[1]).expect("case file");
    let u = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap()) as usize;
    let (n, m) = (u(0), u(4));
    let mut o = 8;
    let v: Vec<[f64; 3]> = (0..n)
        .map(|_| std::array::from_fn(|_| { let x = f64::from_le_bytes(data[o..o + 8].try_into().unwrap()); o += 8; x }))
        .collect();
    let t: Vec<[u32; 3]> = (0..m).map(|_| std::array::from_fn(|_| { let x = u(o) as u32; o += 4; x })).collect();
    let l = data[o..o + m].to_vec();
    let op = match args.get(2).map(String::as_str).unwrap_or("union") {
        "intersect" => arrange::Op::Intersect,
        "subtract" => arrange::Op::Subtract,
        "resolve" => arrange::Op::Resolve,
        _ => arrange::Op::Union,
    };
    let start = std::time::Instant::now();
    let (out, log) = arrange::run_parts(&v, &t, &l.iter().map(|&x| x as u32).collect::<Vec<_>>(), 1, op).expect("arrange");
    for (what, s) in log {
        println!("{s:8.3}s  {what}");
    }
    println!("{:8.3}s  total -> {} triangles", start.elapsed().as_secs_f64(), out.triangles.len());
    println!("{:?}", check::diagnose(&out.vertices, &out.triangles, None));
}
