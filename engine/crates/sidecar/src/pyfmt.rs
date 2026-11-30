//! Text as the Python engine wrote it, so messages read the same.

/// 12345 -> "12,345" (Python's "{:,}").
pub fn commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "1 face", "12,345 faces", "3 patches".
pub fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("{} {what}", commas(n))
    } else {
        let es = ["ch", "sh", "s", "x"].iter().any(|e| what.ends_with(e));
        format!("{} {what}{}", commas(n), if es { "es" } else { "s" })
    }
}

/// Python's repr() of a string, for messages that quote what was asked for.
pub fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// A file name without its last extension (Python's Path.stem).
pub fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

/// The path as Python's str(Path(...)) shows it on this system.
pub fn path_str(path: &str) -> String {
    if cfg!(windows) { path.replace('/', "\\") } else { path.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_python() {
        assert_eq!(commas(0), "0");
        assert_eq!(commas(1234567), "1,234,567");
        assert_eq!(count(1, "triangle"), "1 triangle");
        assert_eq!(count(2, "patch"), "2 patches");
        assert_eq!(repr("box"), "'box'");
        assert_eq!(repr("it's"), "\"it's\"");
        assert_eq!(stem("C:/a/b.c/part.v2.stl"), "part.v2");
        assert_eq!(stem("x\\.hidden"), ".hidden");
    }
}
