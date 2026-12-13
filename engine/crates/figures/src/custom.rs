//! Custom poses: a pose made by hand, kept as data (see docs/custom-poses). It starts from a moment
//! of an animation (or the rest pose, the T-pose the bodies are made in), then sets the listed
//! joints' local rotations and, optionally, the pelvis's position. Joints are named as in the
//! bodies' shared skeleton, so one pose fits every body. Finger joints are never kept: the hands
//! take their own two printable poses (see [`crate::hands`]).
//!
//! The file format (`.pose.json`):
//!
//! ```json
//! { "format": "3dtools-pose", "version": 1, "name": "Staff guard",
//!   "from": { "clip": "Sword_Idle", "moment": 0.5 },
//!   "joints": { "upperarm_l": [x, y, z, w] },
//!   "pelvis": [x, y, z] }
//! ```

use serde_json::{json, Map, Value};

use crate::Pose;

pub const FORMAT: &str = "3dtools-pose";
pub const VERSION: u64 = 1;

/// Finger joints (thumb, index, middle, ring, pinky), which a pose never sets.
pub fn is_finger(joint: &str) -> bool {
    ["thumb_", "index_", "middle_", "ring_", "pinky_"].iter().any(|f| joint.starts_with(f))
}

/// The pose in a `.pose.json` text, and its name.
pub fn read(text: &str) -> Result<(String, Pose), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not a pose file: {e}"))?;
    let o = v.as_object().ok_or("not a pose file: not an object")?;
    if o.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(format!("not a pose file: its format isn't \"{FORMAT}\""));
    }
    let version = o.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version == 0 || version > VERSION {
        return Err(format!("pose file version {version} isn't one this version of 3DTools reads"));
    }
    let name = o.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let from = match o.get("from") {
        None | Some(Value::Null) => None,
        Some(f) => {
            let clip = f.get("clip").and_then(Value::as_str).ok_or("the pose's \"from\" has no clip")?;
            let moment = f.get("moment").and_then(Value::as_f64).unwrap_or(0.0);
            if !moment.is_finite() {
                return Err("the pose's \"from\" moment isn't a number".into());
            }
            Some((clip.to_string(), moment.clamp(0.0, 1.0)))
        }
    };
    let mut turns = Vec::new();
    if let Some(j) = o.get("joints") {
        let j = j.as_object().ok_or("the pose's \"joints\" isn't an object")?;
        for (name, q) in j {
            let q = numbers::<4>(q).ok_or_else(|| format!("joint {name}: not four numbers"))?;
            let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
            if n < 1e-9 {
                return Err(format!("joint {name}: not a rotation"));
            }
            if !is_finger(name) {
                turns.push((name.clone(), q.map(|x| x / n)));
            }
        }
    }
    let pelvis = match o.get("pelvis") {
        None | Some(Value::Null) => None,
        Some(p) => Some(numbers::<3>(p).ok_or("the pose's \"pelvis\" isn't three numbers")?),
    };
    Ok((name, Pose::Custom { from, turns, pelvis }))
}

fn numbers<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let a = v.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64().filter(|x| x.is_finite())?;
    }
    Some(out)
}

/// A custom pose as `.pose.json` text, named `name`. Any other pose is an error.
pub fn write(name: &str, pose: &Pose) -> Result<String, String> {
    let Pose::Custom { from, turns, pelvis } = pose else {
        return Err("only a custom pose is written as a pose file".into());
    };
    let mut o = Map::new();
    o.insert("format".into(), json!(FORMAT));
    o.insert("version".into(), json!(VERSION));
    o.insert("name".into(), json!(name));
    o.insert("from".into(), match from {
        Some((clip, moment)) => json!({"clip": clip, "moment": moment}),
        None => Value::Null,
    });
    let joints: Map<String, Value> = turns.iter().filter(|(n, _)| !is_finger(n)).map(|(n, q)| (n.clone(), json!(q))).collect();
    o.insert("joints".into(), Value::Object(joints));
    if let Some(p) = pelvis {
        o.insert("pelvis".into(), json!(p));
    }
    serde_json::to_string_pretty(&Value::Object(o)).map_err(|e| e.to_string())
}

/// The clip a custom pose starts from, if any: for what follows an animation (punch fists).
pub(crate) fn clip_of(pose: &Pose) -> Option<&str> {
    match pose {
        Pose::Animation { name, .. } => Some(name),
        Pose::Custom { from: Some((clip, _)), .. } => Some(clip),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_file_reads_back_as_written() {
        let pose = Pose::Custom {
            from: Some(("Sword_Idle".into(), 0.5)),
            turns: vec![("upperarm_l".into(), [0.0, 0.0, 0.6, 0.8])],
            pelvis: Some([0.0, 1.0, 0.05]),
        };
        let text = write("Guard", &pose).unwrap();
        assert_eq!(read(&text).unwrap(), ("Guard".to_string(), pose));
    }

    #[test]
    fn finger_joints_and_bad_files_are_refused_or_dropped() {
        let (_, p) = read(r#"{"format":"3dtools-pose","version":1,"joints":{"index_01_l":[0,0,0,1],"hand_l":[0,0,0,2]}}"#).unwrap();
        assert_eq!(p, Pose::Custom { from: None, turns: vec![("hand_l".into(), [0.0, 0.0, 0.0, 1.0])], pelvis: None });
        for bad in [
            "[]",
            r#"{"format":"x","version":1}"#,
            r#"{"format":"3dtools-pose","version":9}"#,
            r#"{"format":"3dtools-pose","version":1,"joints":{"hand_l":[0,0,0]}}"#,
            r#"{"format":"3dtools-pose","version":1,"joints":{"hand_l":[0,0,0,0]}}"#,
            r#"{"format":"3dtools-pose","version":1,"from":{"moment":0.5}}"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
