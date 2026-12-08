//! The poses: every animation of Quaternius's Universal Animation Library 1 and 2 (CC0), which
//! share the bodies' skeleton, sampled at every 5 % of its length (assets/poses.bin, made by
//! assets/extract_poses.py).

use std::sync::OnceLock;

use crate::math::V3;

pub struct Library {
    pub joints: Vec<String>,
    /// The library's own rest position of the pelvis (its mannequin's), to scale moves to a body.
    pub rest_pelvis: V3,
    pub samples: usize,
    pub clips: Vec<Clip>,
}

pub struct Clip {
    pub name: String,
    /// Per sample: each joint's local rotation (x, y, z, w) and the pelvis's local position.
    pub frames: Vec<(Vec<[f64; 4]>, V3)>,
}

impl Library {
    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.name == name)
    }
}

impl Clip {
    /// The frame `moment` (0..1) through the animation, to the nearest 5 %.
    pub fn at(&self, moment: f64) -> &(Vec<[f64; 4]>, V3) {
        let k = (moment.clamp(0.0, 1.0) * (self.frames.len() - 1) as f64).round() as usize;
        &self.frames[k]
    }
}

/// A readable name for an animation: "Pistol_Aim_Down" -> "Pistol aim down",
/// "Idle_FoldArms_Loop" -> "Idle fold arms", "Death01" -> "Death 1".
pub fn label(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for part in name.split('_').filter(|p| !p.is_empty() && *p != "Loop") {
        let mut w = String::new();
        let mut prev: Option<char> = None;
        for c in part.chars() {
            let split = prev.is_some_and(|p| (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() && c.is_ascii_digit()));
            if split {
                words.push(std::mem::take(&mut w));
            }
            w.push(c);
            prev = Some(c);
        }
        words.push(w);
    }
    let words: Vec<String> = words
        .into_iter()
        .map(|w| if w.chars().all(|c| c.is_ascii_digit()) { w.trim_start_matches('0').to_string() } else { w.to_lowercase() })
        .filter(|w| !w.is_empty())
        .collect();
    let out = words.join(" ");
    let mut chars = out.chars();
    chars.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + chars.as_str())
}

pub fn library() -> Result<&'static Library, String> {
    static LIB: OnceLock<Result<Library, String>> = OnceLock::new();
    LIB.get_or_init(|| read(include_bytes!("../assets/poses.bin"))).as_ref().map_err(Clone::clone)
}

fn read(b: &[u8]) -> Result<Library, String> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let s = b.get(at..at + n).ok_or("poses.bin ends early")?;
        at += n;
        Ok(s)
    };
    if take(4)? != b"FPOS" {
        return Err("poses.bin: not a pose library".into());
    }
    let u32_ = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap()) as usize;
    let f32_ = |s: &[u8]| f32::from_le_bytes(s.try_into().unwrap()) as f64;
    if u32_(take(4)?) != 1 {
        return Err("poses.bin: unknown version".into());
    }
    let n_joints = u32_(take(4)?);
    let mut joints = Vec::new();
    for _ in 0..n_joints {
        let n = take(1)?[0] as usize;
        joints.push(String::from_utf8(take(n)?.to_vec()).map_err(|e| e.to_string())?);
    }
    let rest_pelvis = [f32_(take(4)?), f32_(take(4)?), f32_(take(4)?)];
    let samples = u32_(take(4)?);
    let n_clips = u32_(take(4)?);
    let mut clips = Vec::new();
    for _ in 0..n_clips {
        let n = take(1)?[0] as usize;
        let name = String::from_utf8(take(n)?.to_vec()).map_err(|e| e.to_string())?;
        let mut frames = Vec::with_capacity(samples);
        for _ in 0..samples {
            let mut q = Vec::with_capacity(n_joints);
            for _ in 0..n_joints {
                let s = take(8)?;
                q.push(std::array::from_fn(|k| i16::from_le_bytes([s[2 * k], s[2 * k + 1]]) as f64 / 32767.0));
            }
            frames.push((q, [f32_(take(4)?), f32_(take(4)?), f32_(take(4)?)]));
        }
        clips.push(Clip { name, frames });
    }
    Ok(Library { joints, rest_pelvis, samples, clips })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_reads_whole() {
        let l = library().unwrap();
        assert_eq!(l.joints.len(), 65);
        assert_eq!(l.samples, 21);
        assert_eq!(l.clips.len(), 85);
        assert!(l.clip("Sword_Idle").is_some() && l.clip("Zombie_Walk_Fwd_Loop").is_some());
    }

    #[test]
    fn labels_read_as_words() {
        assert_eq!(label("Pistol_Aim_Down"), "Pistol aim down");
        assert_eq!(label("Idle_FoldArms_Loop"), "Idle fold arms");
        assert_eq!(label("Death01"), "Death 1");
        assert_eq!(label("ClimbUp_1m"), "Climb up 1m");
        assert_eq!(label("NinjaJump_Idle_Loop"), "Ninja jump idle");
    }
}
