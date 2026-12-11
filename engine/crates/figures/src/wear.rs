//! What a figure wears and carries: belts, a pack and props from Quaternius's CC0
//! packs (assets/wear.bin, made by assets/extract_wear.py), the modular characters' pieces, and a
//! few made here (a cape, wings, a plain belt, a holster). The base bodies' clothes, hair and
//! beards are grown from the body itself instead (see [`crate::grown`]).
//!
//! Worn items are rigged meshes. Each is moved from the skeleton it was made on onto the body's:
//! a vertex follows the bones it is skinned to, each bone taken as the segment from its joint to
//! the next one along (shoulder to elbow, ...), stretched and turned from the item's skeleton to
//! the body's; what is skinned to the head or a foot is fitted by the box the head or foot fills
//! instead (hats and hair, shoes), since those bones say little about the head's or foot's size.
//! It is then reshaped with the body (weight, muscle), pushed out of the body and of what is worn
//! under it, thickened into a solid if it is an open shell, and posed with the body. Carried
//! items are rigid: held in a fist, hung on a hip, or strapped to the back.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::math::{Mat4, V3, add, dot, norm, scale, sub, unit};

/// Where an item goes on the figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// A modular character's head (with its hair or headgear), in place of the body's.
    Head,
    Top,
    Coat,
    Legs,
    Feet,
    Hat,
    Hair,
    Beard,
    Back,
    Belt,
    Gloves,
    HipLeft,
    HipRight,
    HandLeft,
    HandRight,
}

impl Slot {
    pub const ALL: [Slot; 15] = [Slot::Head, Slot::Top, Slot::Coat, Slot::Legs, Slot::Feet, Slot::Hat, Slot::Hair, Slot::Beard, Slot::Back, Slot::Belt, Slot::Gloves, Slot::HipLeft, Slot::HipRight, Slot::HandLeft, Slot::HandRight];

    pub fn id(self) -> &'static str {
        match self {
            Slot::Head => "head_piece",
            Slot::Top => "top",
            Slot::Coat => "coat",
            Slot::Legs => "legs",
            Slot::Feet => "feet",
            Slot::Hat => "hat",
            Slot::Hair => "hair",
            Slot::Beard => "beard",
            Slot::Back => "back",
            Slot::Belt => "belt",
            Slot::Gloves => "gloves",
            Slot::HipLeft => "hip_left",
            Slot::HipRight => "hip_right",
            Slot::HandLeft => "hand_left",
            Slot::HandRight => "hand_right",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::Head => "Head",
            Slot::Top => "Shirt / top",
            Slot::Coat => "Jacket / coat / robe",
            Slot::Legs => "Trousers / skirt",
            Slot::Feet => "Shoes / boots",
            Slot::Hat => "Hat / hood / helm",
            Slot::Hair => "Hair",
            Slot::Beard => "Beard",
            Slot::Back => "Back",
            Slot::Belt => "Belt",
            Slot::Gloves => "Gloves / gauntlets",
            Slot::HipLeft => "Left hip",
            Slot::HipRight => "Right hip",
            Slot::HandLeft => "Left hand",
            Slot::HandRight => "Right hand",
        }
    }

    pub fn from_id(id: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|s| s.id() == id)
    }

    /// The name items of this slot have in wear.bin, for a body of `family`: a modular
    /// character's pieces are its own (mhead, mtop, mlegs, mfeet).
    fn data(self, family: Family) -> &'static str {
        match (self, family) {
            (Slot::Head, _) => "mhead",
            (Slot::Top, Family::ModularMen | Family::ModularWomen) => "mtop",
            (Slot::Legs, Family::ModularMen | Family::ModularWomen) => "mlegs",
            (Slot::Feet, Family::ModularMen | Family::ModularWomen) => "mfeet",
            (Slot::HipLeft | Slot::HipRight, _) => "hip",
            (Slot::HandLeft | Slot::HandRight, _) => "hand",
            (s, _) => s.id(),
        }
    }

    /// Worn over what: the order worn items are put on, each pushed out of those before it.
    pub(crate) fn layer(self) -> u8 {
        match self {
            Slot::Head => 0,
            Slot::Feet => 0,
            Slot::Legs => 1,
            Slot::Top => 2,
            Slot::Hair | Slot::Beard => 2,
            Slot::Coat => 3,
            Slot::Belt => 4,
            Slot::Gloves => 3,
            Slot::Hat => 5,
            Slot::Back => 6,
            _ => 7,
        }
    }
}

/// Items made here rather than read from wear.bin: (slot, id, label).
pub(crate) const MADE: &[(&str, &str, &str)] = &[
    ("back", "cape", "Cape"),
    ("back", "wings", "Feathered wings"),
    ("back", "bat_wings", "Bat wings"),
    ("belt", "belt", "Plain belt"),
    ("gloves", "gauntlets", "Gauntlets"),
    ("hand", "sword", "Sword"),
    ("hand", "greatsword", "Greatsword"),
    ("hand", "dagger", "Dagger"),
    ("hand", "knife", "Knife"),
    ("hip", "sword", "Sword"),
    ("hip", "dagger", "Dagger"),
    ("hip", "knife", "Knife"),
    ("hand", "buckler", "Buckler"),
    ("hand", "heater_shield", "Heater shield"),
    ("hand", "round_shield", "Round shield"),
    ("hand", "tower_shield", "Tower shield"),
    ("hand", "staff", "Staff"),
];

/// Which wardrobe a body takes: the base characters' (their outfits are cut for them), or one of
/// the modular characters' packs (a body of their own pieces).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Base,
    ModularMen,
    ModularWomen,
}

impl Family {
    /// The variant of an item a body of this family takes, if it must be that one.
    fn variant(self) -> Option<&'static str> {
        match self {
            Family::Base => None,
            Family::ModularMen => Some("m"),
            Family::ModularWomen => Some("f"),
        }
    }
}

/// Whether item `id` of `slot` is grown from the body (see [`crate::grown`]): it fits any of the
/// base characters' bodies, the mannequins too, where the packs' outfits fit only the man and woman.
pub fn grown(slot: Slot, id: &str) -> bool {
    crate::grown::find(slot, id).is_some()
}

/// Every item a slot offers a body of `family`: (id, label), in the order the packs list them.
pub fn items(slot: Slot, family: Family) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let data_slot = slot.data(family);
    // clothes grown from the body first: they fit any of the base characters' bodies
    if family == Family::Base {
        out.extend(crate::grown::GARMENTS.iter().filter(|g| g.slot == slot).map(|g| (g.id.to_string(), g.label.to_string())));
    }
    if let Ok(w) = data() {
        for it in w.items.iter().filter(|i| i.slot == data_slot && family.variant().is_none_or(|v| i.variant == v || i.variant.is_empty())) {
            if !out.iter().any(|(id, _)| *id == it.id) {
                out.push((it.id.clone(), it.label.clone()));
            }
        }
    }
    for (s, id, label) in MADE {
        if *s == data_slot {
            out.push((id.to_string(), label.to_string()));
        }
    }
    out
}

// --- wear.bin -------------------------------------------------------------------------------------

pub(crate) struct Rig {
    #[allow(dead_code)]
    pub name: String,
    pub joints: Vec<(String, V3)>,
    pub head: (V3, V3),
    pub foot: (V3, V3),
}

pub(crate) struct Item {
    pub id: String,
    pub label: String,
    pub slot: String,
    pub variant: String,
    /// Worn on this rig (None: carried).
    pub rig: Option<usize>,
    /// A piece of a body: it takes the place of that part of it (worn items go over it).
    pub piece: bool,
    /// A piece's triangles from this one on are bare skin (hands, a face): they go with the body.
    pub skin_from: usize,
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    pub skin: Vec<[(u16, f64); 4]>,
}

pub(crate) struct Wear {
    pub rigs: Vec<Rig>,
    pub items: Vec<Item>,
}

impl Wear {
    /// The item `id` of `slot` for a body of `family`: the variant made for the body's sex if
    /// there is one (a modular character's pieces: its pack's).
    pub fn item(&self, slot: Slot, id: &str, female: bool, family: Family) -> Option<&Item> {
        let want = family.variant().unwrap_or(if female { "f" } else { "m" });
        let mut found = None;
        let data_slot = slot.data(family);
        for it in self.items.iter().filter(|i| i.slot == data_slot && i.id == id && family.variant().is_none_or(|v| i.variant == v || i.variant.is_empty())) {
            if it.variant == want || it.variant.is_empty() {
                return Some(it);
            }
            found.get_or_insert(it);
        }
        found
    }
}

pub(crate) fn data() -> Result<&'static Wear, String> {
    static W: OnceLock<Result<Wear, String>> = OnceLock::new();
    W.get_or_init(|| read(include_bytes!("../assets/wear.bin"))).as_ref().map_err(Clone::clone)
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.at..self.at + n).ok_or("wear.bin ends early")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f64, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()) as f64)
    }
    fn v3(&mut self) -> Result<V3, String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
    fn str(&mut self) -> Result<String, String> {
        let n = self.u8()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "wear.bin: a name is not UTF-8".to_string())
    }
}

fn read(b: &[u8]) -> Result<Wear, String> {
    let mut r = Reader { b, at: 0 };
    if r.take(4)? != b"FWEA" || r.u32()? != 3 {
        return Err("wear.bin is not version 3 of the format".into());
    }
    let mut rigs = Vec::new();
    for _ in 0..r.u32()? {
        let name = r.str()?;
        let n = r.u16()? as usize;
        let mut joints = Vec::with_capacity(n);
        for _ in 0..n {
            joints.push((r.str()?, r.v3()?));
        }
        let head = (r.v3()?, r.v3()?);
        let foot = (r.v3()?, r.v3()?);
        rigs.push(Rig { name, joints, head, foot });
    }
    let mut items = Vec::new();
    for _ in 0..r.u32()? {
        let (id, label, slot, variant) = (r.str()?, r.str()?, r.str()?, r.str()?);
        let kind = r.u8()?;
        let rig = if kind != 1 { Some(r.u16()? as usize) } else { None };
        let nv = r.u32()? as usize;
        let (lo, hi) = (r.v3()?, r.v3()?);
        let mut positions = Vec::with_capacity(nv);
        for _ in 0..nv {
            let mut p = [0.0; 3];
            for k in 0..3 {
                p[k] = lo[k] + r.u16()? as f64 / 65535.0 * (hi[k] - lo[k]);
            }
            positions.push(p);
        }
        let nt = r.u32()? as usize;
        let mut triangles = Vec::with_capacity(nt);
        for _ in 0..nt {
            let t = [r.u32()?, r.u32()?, r.u32()?];
            if t.iter().any(|&i| i as usize >= nv) {
                return Err(format!("wear.bin: {id} has a corner past its vertices"));
            }
            triangles.push(t);
        }
        let mut skin = Vec::new();
        if let Some(ri) = rig {
            let joints = rigs.get(ri).ok_or("wear.bin: an item names a rig it lacks")?.joints.len();
            for _ in 0..nv {
                let j = r.take(4)?.to_vec();
                let w = r.take(4)?.to_vec();
                if j.iter().any(|&x| x as usize >= joints) {
                    return Err(format!("wear.bin: {id} names a joint its rig lacks"));
                }
                skin.push(std::array::from_fn(|k| (j[k] as u16, w[k] as f64 / 255.0)));
            }
        }
        let skin_from = if kind == 2 { (r.u32()? as usize).min(nt) } else { nt };
        items.push(Item { id, label, slot, variant, rig, piece: kind == 2, skin_from, positions, triangles, skin });
    }
    Ok(Wear { rigs, items })
}

// --- moving an item onto the body's skeleton ----------------------------------------------------

/// The body's joint a joint of another rig stands for: the modular characters' names
/// ("UpperArm.L") as the bodies' ("upperarm_l"); the base characters' are the same already.
pub(crate) fn body_joint(name: &str) -> String {
    let (base, side) = match name.strip_suffix(".L") {
        Some(b) => (b, "_l"),
        None => match name.strip_suffix(".R") {
            Some(b) => (b, "_r"),
            None => (name, ""),
        },
    };
    let fingers = [("Index", "index"), ("Middle", "middle"), ("Ring", "ring"), ("Pinky", "pinky"), ("Thumb", "thumb")];
    for (from, to) in fingers {
        if let Some(n) = base.strip_prefix(from) {
            // Index1..3 -> index_01..03, Index4 (the tip) -> index_04_leaf; Thumb1..3 -> thumb_01..03
            let k: u32 = n.parse().unwrap_or(1).clamp(1, 4);
            return if k == 4 { format!("{to}_04_leaf{side}") } else { format!("{to}_0{k}{side}") };
        }
    }
    let mapped = match base {
        "Root" => "root",
        "Body" | "Hips" => "pelvis",
        "Abdomen" => "spine_01",
        "Torso" => "spine_02",
        "Chest" => "spine_03",
        "Neck" => "neck_01",
        "Head" => "Head",
        "Shoulder" => "clavicle",
        "UpperArm" => "upperarm",
        "LowerArm" => "lowerarm",
        "Wrist" => "hand",
        "UpperLeg" => "thigh",
        "LowerLeg" => "calf",
        "Foot" => "foot",
        other => return other.to_string(),
    };
    format!("{mapped}{side}")
}

/// The joint a body bone runs to (its segment's far end), by the bodies' names.
pub(crate) fn segment_end(name: &str) -> Option<String> {
    let (base, side) = match name.strip_suffix("_l").or_else(|| name.strip_suffix("_r")) {
        Some(b) => (b, &name[b.len()..]),
        None => (name, ""),
    };
    let end = match base {
        "pelvis" => "spine_01",
        "spine_01" => "spine_02",
        "spine_02" => "spine_03",
        "spine_03" => "neck_01",
        "neck_01" => "Head",
        "clavicle" => "upperarm",
        "upperarm" => "lowerarm",
        "lowerarm" => "hand",
        "hand" => "middle_01",
        "thigh" => "calf",
        "calf" => "foot",
        "foot" => "ball",
        "ball" => "ball_leaf",
        _ => {
            // finger joints run to the next one along
            let (finger, k) = base.rsplit_once('_')?;
            let k: u32 = k.parse().ok()?;
            return Some(if k >= 3 { format!("{finger}_04_leaf{side}") } else { format!("{finger}_0{}{side}", k + 1) });
        }
    };
    Some(format!("{end}{side}"))
}

/// The turn taking unit `a` onto unit `b` (the shortest).
pub(crate) fn turn(a: V3, b: V3) -> Mat4 {
    let c = dot(a, b).clamp(-1.0, 1.0);
    let axis = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let s = norm(axis);
    if s < 1e-12 {
        return Mat4::IDENTITY;
    }
    Mat4::rotation(scale(axis, 1.0 / s), s.atan2(c))
}

/// How a point skinned to one bone moves from one skeleton to another.
#[derive(Clone, Copy)]
enum Map {
    /// Along the bone's segment: from (start, unit axis, length) to (start, unit axis, length),
    /// what lies across it turned with it.
    Segment { from: V3, along: V3, len: f64, to: V3, onto: V3, to_len: f64, turn: Mat4 },
    /// From one box to another, each axis stretched.
    Box { from: (V3, V3), to: (V3, V3), even: bool },
    Shift(V3),
}

impl Map {
    fn apply(&self, p: V3) -> V3 {
        match *self {
            Map::Segment { from, along, len, to, onto, to_len, turn } => {
                let r = sub(p, from);
                let a = dot(r, along);
                let across = sub(r, scale(along, a));
                add(add(to, scale(onto, a * to_len / len)), turn.point(across))
            }
            Map::Box { from, to, even } => {
                let k: V3 = std::array::from_fn(|i| (to.1[i] - to.0[i]) / (from.1[i] - from.0[i]).max(1e-9));
                if even {
                    // a foot: across and forward by its width and length; up by its length too,
                    // so a boot keeps its height for its size; from the heel and the sole
                    let kx = k[0];
                    let kz = k[2];
                    let cx = (from.0[0] + from.1[0]) / 2.0;
                    let tx = (to.0[0] + to.1[0]) / 2.0;
                    [tx + (p[0] - cx) * kx, to.0[1] + (p[1] - from.0[1]) * kz, to.0[2] + (p[2] - from.0[2]) * kz]
                } else {
                    std::array::from_fn(|i| to.0[i] + (p[i] - from.0[i]) * k[i])
                }
            }
            Map::Shift(d) => add(p, d),
        }
    }
}

fn mirror_box(b: (V3, V3)) -> (V3, V3) {
    ([-b.1[0], b.0[1], b.0[2]], [-b.0[0], b.1[1], b.1[2]])
}

/// Where the body's skeleton is, and the boxes its head and left foot fill: what items are fitted to.
pub(crate) struct Target<'a> {
    pub names: &'a [String],
    pub joints: Vec<V3>,
    pub head: (V3, V3),
    pub foot: (V3, V3),
}

/// An item's vertices on the body's skeleton (rest pose), and its skin by the body's joints.
pub(crate) fn retarget(item: &Item, rig: &Rig, body: &Target) -> (Vec<V3>, Vec<[(u16, f64); 4]>) {
    let index: HashMap<&str, usize> = body.names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    // where the rig has each body joint (the first rig joint standing for it: "Body" and "Hips"
    // both stand for the pelvis)
    let mut source: HashMap<String, V3> = HashMap::new();
    for (n, p) in &rig.joints {
        source.entry(body_joint(n)).or_insert(*p);
    }
    // per rig joint: the body joint it stands for and how points skinned to it move
    let maps: Vec<(usize, Map)> = rig.joints.iter().map(|(n, p)| {
        let name = body_joint(n);
        let Some(&j) = index.get(name.as_str()) else {
            return (index.get("pelvis").copied().unwrap_or(0), Map::Shift([0.0; 3]));
        };
        let to = body.joints[j];
        let base = name.trim_end_matches("_l").trim_end_matches("_r");
        let map = if base == "Head" {
            Map::Box { from: rig.head, to: body.head, even: false }
        } else if base == "foot" || base == "ball" || base == "ball_leaf" {
            let right = name.ends_with("_r");
            let f = |b: (V3, V3)| if right { mirror_box(b) } else { b };
            Map::Box { from: f(rig.foot), to: f(body.foot), even: true }
        } else {
            match segment_end(&name).and_then(|e| Some((source.get(&e)?, *index.get(e.as_str())?))) {
                Some((&src_end, body_end)) => {
                    let (a, b) = (sub(src_end, *p), sub(body.joints[body_end], to));
                    let (la, lb) = (norm(a), norm(b));
                    if la < 1e-6 || lb < 1e-6 {
                        Map::Shift(sub(to, *p))
                    } else {
                        let (ua, ub) = (scale(a, 1.0 / la), scale(b, 1.0 / lb));
                        Map::Segment { from: *p, along: ua, len: la, to, onto: ub, to_len: lb, turn: turn(ua, ub) }
                    }
                }
                None => Map::Shift(sub(to, *p)),
            }
        };
        (j, map)
    }).collect();
    let mut out = Vec::with_capacity(item.positions.len());
    let mut skin = Vec::with_capacity(item.positions.len());
    for (p, sk) in item.positions.iter().zip(&item.skin) {
        let total: f64 = sk.iter().map(|&(_, w)| w).sum();
        let mut q = [0.0; 3];
        let mut s: [(u16, f64); 4] = [(0, 0.0); 4];
        for (k, &(j, w)) in sk.iter().enumerate() {
            let (bj, map) = maps[j as usize];
            if w > 0.0 {
                q = add(q, scale(map.apply(*p), w / total.max(1e-12)));
            }
            s[k] = (bj as u16, w);
        }
        out.push(if total > 0.0 { q } else { *p });
        skin.push(s);
    }
    (out, skin)
}

// --- fitting ----------------------------------------------------------------------------------------

/// Per-vertex normals (area-weighted) of a triangle mesh.
pub(crate) fn normals(v: &[V3], t: &[[u32; 3]]) -> Vec<V3> {
    let mut n = vec![[0.0; 3]; v.len()];
    for tri in t {
        let (a, b, c) = (v[tri[0] as usize], v[tri[1] as usize], v[tri[2] as usize]);
        let f = crate::tri_normal_points(a, b, c);
        for &i in tri {
            n[i as usize] = add(n[i as usize], f);
        }
    }
    n.into_iter().map(unit).collect()
}

/// Surfaces items are pushed out of: their triangles (and vertices, with normals), found by place.
pub(crate) struct Collider {
    cell: f64,
    grid: HashMap<[i32; 3], Vec<u32>>,
    tri_grid: HashMap<[i32; 3], Vec<u32>>,
    tris: Vec<(V3, V3, V3, V3)>,
    pub points: Vec<V3>,
    pub normals: Vec<V3>,
}

impl Collider {
    pub fn new(cell: f64) -> Self {
        Collider { cell, grid: HashMap::new(), tri_grid: HashMap::new(), tris: Vec::new(), points: Vec::new(), normals: Vec::new() }
    }

    fn key(&self, p: V3) -> [i32; 3] {
        p.map(|c| (c / self.cell).floor() as i32)
    }

    /// Add a surface; `keep` says which vertices count (a triangle counts if all its corners do).
    pub fn add(&mut self, v: &[V3], t: &[[u32; 3]], keep: &dyn Fn(usize) -> bool) {
        let n = normals(v, t);
        let mut used = vec![false; v.len()];
        for tri in t {
            if !tri.iter().all(|&i| keep(i as usize)) {
                continue;
            }
            for &i in tri {
                used[i as usize] = true;
            }
            let (a, b, c) = (v[tri[0] as usize], v[tri[1] as usize], v[tri[2] as usize]);
            let f = crate::tri_normal_points(a, b, c);
            if norm(f) < 1e-14 {
                continue;
            }
            let i = self.tris.len() as u32;
            self.tris.push((a, b, c, unit(f)));
            let lo = self.key(std::array::from_fn(|k| a[k].min(b[k]).min(c[k])));
            let hi = self.key(std::array::from_fn(|k| a[k].max(b[k]).max(c[k])));
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        self.tri_grid.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
        for (i, (&p, &q)) in v.iter().zip(&n).enumerate() {
            if used[i] && norm(q) > 0.5 {
                let k = self.key(p);
                self.grid.entry(k).or_default().push(self.points.len() as u32);
                self.points.push(p);
                self.normals.push(q);
            }
        }
    }

    /// The nearest point of the surfaces within `reach`, and the normal of its triangle.
    pub fn closest(&self, p: V3, reach: f64) -> Option<(V3, V3)> {
        let r = (reach / self.cell).ceil() as i32;
        let k = self.key(p);
        let mut best: Option<(f64, V3, V3)> = None;
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    let Some(list) = self.tri_grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) else { continue };
                    for &i in list {
                        if !seen.insert(i) {
                            continue;
                        }
                        let (a, b, c, n) = self.tris[i as usize];
                        let q = closest_on_triangle(p, a, b, c);
                        let d = norm(sub(q, p));
                        if d <= reach && best.is_none_or(|bb| d < bb.0 - 1e-12) {
                            best = Some((d, q, n));
                        }
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// The first triangle a ray from `p` along unit `dir` meets within `len`: how far, and the
    /// triangle's normal.
    pub fn ray(&self, p: V3, dir: V3, len: f64) -> Option<(f64, V3)> {
        let mut cand: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let steps = (len / (self.cell * 0.5)).ceil() as usize + 1;
        for s in 0..=steps {
            let q = add(p, scale(dir, len * s as f64 / steps as f64));
            if let Some(list) = self.tri_grid.get(&self.key(q)) {
                cand.extend(list.iter().copied());
            }
        }
        let mut best: Option<(f64, V3)> = None;
        for i in cand {
            let (a, b, c, n) = self.tris[i as usize];
            // Moller-Trumbore
            let (e1, e2) = (sub(b, a), sub(c, a));
            let h = crate::cross(dir, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-14 {
                continue;
            }
            let f = 1.0 / det;
            let s0 = sub(p, a);
            let u = f * dot(s0, h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = crate::cross(s0, e1);
            let w = f * dot(dir, q);
            if w < 0.0 || u + w > 1.0 {
                continue;
            }
            let t = f * dot(e2, q);
            if t > 1e-9 && t <= len && best.is_none_or(|bb| t < bb.0) {
                best = Some((t, n));
            }
        }
        best
    }

    /// Every vertex within `reach` of `p`.
    pub fn near(&self, p: V3, reach: f64) -> Vec<usize> {
        let r = (reach / self.cell).ceil() as i32;
        let k = self.key(p);
        let mut out = Vec::new();
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    if let Some(list) = self.grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                        out.extend(list.iter().map(|&i| i as usize).filter(|&i| norm(sub(self.points[i], p)) <= reach));
                    }
                }
            }
        }
        out
    }
}

/// The point of triangle abc nearest p (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> V3 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// Neighbours of each vertex across a mesh's edges.
pub(crate) fn neighbours(n: usize, t: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); n];
    for tri in t {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            if !out[a as usize].contains(&b) {
                out[a as usize].push(b);
            }
            if !out[b as usize].contains(&a) {
                out[b as usize].push(a);
            }
        }
    }
    out
}

/// Each vertex moved out until it is `clearance` outside the collider: along `out` (its own
/// direction away from the bone it hangs on) to where that leaves the surface, if it is inside;
/// to the nearest point of the surface and out from it, if it is outside but too near. The moved
/// ones are then smoothed with their neighbours and pushed again, so the item lies on the body
/// without dents. (Straight out from the bone, since moving to the nearest point of the surface
/// slides what is deep under a bulge, a chest or a back, round its sides and leaves it bare.)
pub(crate) fn push_out(v: &mut [V3], t: &[[u32; 3]], c: &Collider, clearance: f64, out: &[V3]) {
    const REACH: f64 = 0.03;
    const DEEP: f64 = 0.2;
    let near = neighbours(v.len(), t);
    let push = |v: &mut [V3], moved: &mut Vec<bool>| {
        for (i, p) in v.iter_mut().enumerate() {
            let dir = out[i];
            if norm(dir) > 0.5 {
                if let Some((d, n)) = c.ray(*p, dir, DEEP) {
                    // inside if the ray leaves through a surface facing along it (not one met
                    // edge-on, nor far off: a collar's ray up the neck into the head)
                    if dot(n, dir) > 0.3 {
                        // inside: the ray leaves the surface here
                        *p = add(*p, scale(dir, d + clearance));
                        moved[i] = true;
                        continue;
                    }
                }
            }
            if let Some((q, n)) = c.closest(*p, REACH) {
                let d = dot(sub(*p, q), n);
                if d < clearance && d > -clearance * 4.0 {
                    *p = add(*p, scale(n, clearance - d));
                    moved[i] = true;
                }
            }
        }
    };
    let mut moved = vec![false; v.len()];
    push(v, &mut moved);
    for _ in 0..3 {
        let next: Vec<(usize, V3)> = (0..v.len()).filter(|&i| moved[i] && !near[i].is_empty()).map(|i| {
            let mid = scale(near[i].iter().fold([0.0; 3], |s, &j| add(s, v[j as usize])), 1.0 / near[i].len() as f64);
            (i, scale(add(v[i], mid), 0.5))
        }).collect();
        for (i, p) in next {
            v[i] = p;
        }
        push(v, &mut moved);
    }
}

/// One step of Loop subdivision: every triangle split in four, the new edge points and the old
/// corners moved by Loop's weights, so a faceted surface rounds toward a smooth one (an organic
/// body rather than flat facets). Edges with one triangle (a rim) or more than two keep to
/// themselves (rim rules), so open edges and seams stay where they are.
pub(crate) fn loop_subdivide(v: &[V3], t: &[[u32; 3]]) -> (Vec<V3>, Vec<[u32; 3]>) {
    // per edge: its triangles' opposite corners
    let mut opposite: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for tr in t {
        for k in 0..3 {
            let (a, b, c) = (tr[k], tr[(k + 1) % 3], tr[(k + 2) % 3]);
            opposite.entry((a.min(b), a.max(b))).or_default().push(c);
        }
    }
    // per vertex: its neighbours, and whether it is on a rim (and its rim neighbours)
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); v.len()];
    let mut rim_near: Vec<Vec<u32>> = vec![Vec::new(); v.len()];
    for (&(a, b), opp) in &opposite {
        near[a as usize].push(b);
        near[b as usize].push(a);
        if opp.len() != 2 {
            rim_near[a as usize].push(b);
            rim_near[b as usize].push(a);
        }
    }
    let mut out: Vec<V3> = v.iter().enumerate().map(|(i, &p)| {
        if !rim_near[i].is_empty() {
            if rim_near[i].len() == 2 {
                let (a, b) = (v[rim_near[i][0] as usize], v[rim_near[i][1] as usize]);
                return add(scale(p, 0.75), scale(add(a, b), 0.125));
            }
            return p;
        }
        let n = near[i].len() as f64;
        if n < 3.0 {
            return p;
        }
        let beta = if n == 3.0 { 3.0 / 16.0 } else { 3.0 / (8.0 * n) };
        let sum = near[i].iter().fold([0.0; 3], |s, &j| add(s, v[j as usize]));
        add(scale(p, 1.0 - n * beta), scale(sum, beta))
    }).collect();
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    for (&(a, b), opp) in &opposite {
        let (pa, pb) = (v[a as usize], v[b as usize]);
        let p = if opp.len() == 2 {
            add(scale(add(pa, pb), 0.375), scale(add(v[opp[0] as usize], v[opp[1] as usize]), 0.125))
        } else {
            scale(add(pa, pb), 0.5)
        };
        mid.insert((a, b), out.len() as u32);
        out.push(p);
    }
    let m = |a: u32, b: u32| mid[&(a.min(b), a.max(b))];
    let mut tris = Vec::with_capacity(t.len() * 4);
    for &[a, b, c] in t {
        let (ab, bc, ca) = (m(a, b), m(b, c), m(c, a));
        tris.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
    }
    (out, tris)
}

/// A surface smoothed without shrinking it (Taubin's lambda-mu): each round each vertex moves
/// halfway to the middle of its neighbours, then a little back the other way. Takes out the
/// creases and jags pushing and posing leave (between the legs above all).
pub(crate) fn smooth(v: &mut [V3], t: &[[u32; 3]], rounds: usize) {
    let near = neighbours(v.len(), t);
    for _ in 0..rounds {
        for f in [0.5, -0.53] {
            let next: Vec<V3> = (0..v.len()).map(|i| {
                if near[i].is_empty() {
                    return v[i];
                }
                let mid = scale(near[i].iter().fold([0.0; 3], |s, &j| add(s, v[j as usize])), 1.0 / near[i].len() as f64);
                add(v[i], scale(sub(mid, v[i]), f))
            }).collect();
            v.copy_from_slice(&next);
        }
    }
}

/// Points tucked under covering surfaces: a point (of a surface facing `facing` there) that pokes
/// out through one of their triangles, or lies less than `clearance` under it, is moved to
/// `clearance` under it, if it is over or under that triangle, within 4 cm of it and facing the
/// same way (so the inside of one leg is not taken for what pokes out of the other trouser leg,
/// nor a trouser's inner wall for its outside). For what clothes cover: their facets are flat and
/// far apart, so the body bulges through between their corners however far they are pushed out.
pub(crate) fn tuck(points: &mut [V3], facing: &[V3], covers: &[(&[V3], &[[u32; 3]])], clearance: f64) {
    const CELL: f64 = 0.04;
    const DEEP: f64 = 0.04;
    let mut tris: Vec<(V3, V3, V3, V3)> = Vec::new();
    let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    for (v, t) in covers {
        for tri in t.iter() {
            let (a, b, c) = (v[tri[0] as usize], v[tri[1] as usize], v[tri[2] as usize]);
            let n = crate::tri_normal_points(a, b, c);
            if norm(n) < 1e-12 {
                continue;
            }
            let i = tris.len() as u32;
            tris.push((a, b, c, unit(n)));
            let lo: [i32; 3] = std::array::from_fn(|k| ((a[k].min(b[k]).min(c[k]) - DEEP) / CELL).floor() as i32);
            let hi: [i32; 3] = std::array::from_fn(|k| ((a[k].max(b[k]).max(c[k]) + DEEP) / CELL).floor() as i32);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        grid.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
    }
    if tris.is_empty() {
        return;
    }
    for _ in 0..2 {
        for (p, f) in points.iter_mut().zip(facing) {
            let key = p.map(|c| (c / CELL).floor() as i32);
            let Some(list) = grid.get(&key) else { continue };
            let mut best: Option<(f64, V3)> = None;
            for &i in list {
                let (a, b, c, n) = tris[i as usize];
                let d = dot(sub(*p, a), n);
                if d <= -clearance || d >= DEEP || dot(*f, n) < 0.3 {
                    continue;
                }
                // over the triangle: the point's foot inside it
                let q = sub(*p, scale(n, d));
                let inside = [(a, b), (b, c), (c, a)].iter().all(|&(u, w)| dot(crate::tri_normal_points(u, w, q), n) >= 0.0);
                if inside && best.is_none_or(|bb| d > bb.0) {
                    best = Some((d, n));
                }
            }
            if let Some((d, n)) = best {
                *p = sub(*p, scale(n, d + clearance));
            }
        }
    }
}

/// The edges used by one triangle only (an open shell's rim), as (from, to) along its triangle.
pub(crate) fn rim(t: &[[u32; 3]]) -> Vec<(u32, u32)> {
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for tri in t {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for tri in t {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            if count[&(a.min(b), a.max(b))] == 1 {
                out.push((a, b));
            }
        }
    }
    out
}

/// An open shell made solid: a copy of it `depth` in from its outside (against its normals),
/// facing the other way, and walls along its rim. Skin copied to the copy. Closed meshes as they are.
pub(crate) fn thicken(v: &mut Vec<V3>, t: &mut Vec<[u32; 3]>, skin: &mut Vec<[(u16, f64); 4]>, depth: f64) {
    let edges = rim(t);
    if edges.is_empty() {
        return;
    }
    let n = normals(v, t);
    let base = v.len() as u32;
    for i in 0..base as usize {
        v.push(sub(v[i], scale(n[i], depth)));
        if !skin.is_empty() {
            skin.push(skin[i]);
        }
    }
    let count = t.len();
    for k in 0..count {
        let [a, b, c] = t[k];
        t.push([c + base, b + base, a + base]);
    }
    for (a, b) in edges {
        // the rim edge a->b belongs to a triangle on the left: the wall goes b, a, a', b'
        t.push([b, a, a + base]);
        t.push([b, a + base, b + base]);
    }
}

/// A closed surface given a second, inner skin: a copy of it with every vertex that faces away
/// from the body (its normal along its way out, `out`) moved `depth` in, the others left; the
/// two together enclose the shell made at least `depth` thick inward.
pub(crate) fn thicken_closed(v: &mut Vec<V3>, t: &mut Vec<[u32; 3]>, out: &[V3], depth: f64) {
    let n = normals(v, t);
    let base = v.len() as u32;
    for i in 0..base as usize {
        let facing = out.get(i).map_or(1.0, |o| dot(n[i], *o));
        v.push(if facing > 0.0 { sub(v[i], scale(n[i], depth)) } else { v[i] });
    }
    let count = t.len();
    for k in 0..count {
        let tr = t[k];
        t.push(tr.map(|i| i + base));
    }
}

/// A closed box as a mesh, from `lo` to `hi`.
pub(crate) fn cuboid(lo: V3, hi: V3) -> (Vec<V3>, Vec<[u32; 3]>) {
    let v = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
    let t = vec![
        [0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4],
        [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5],
    ];
    (v, t)
}

/// A flat outline (x, y; counter-clockwise) made a slab `depth` thick along z, centred on z = 0.
pub(crate) fn slab(outline: &[[f64; 2]], depth: f64) -> (Vec<V3>, Vec<[u32; 3]>) {
    let n = outline.len() as u32;
    let mut v: Vec<V3> = outline.iter().map(|p| [p[0], p[1], depth / 2.0]).collect();
    v.extend(outline.iter().map(|p| [p[0], p[1], -depth / 2.0]));
    let mut t = Vec::new();
    for (a, b, c) in ear_clip(outline) {
        t.push([a, b, c]);
        t.push([c + n, b + n, a + n]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        t.push([i, i + n, j + n]);
        t.push([i, j + n, j]);
    }
    (v, t)
}

/// Triangles of a simple counter-clockwise polygon.
fn ear_clip(p: &[[f64; 2]]) -> Vec<(u32, u32, u32)> {
    let mut idx: Vec<u32> = (0..p.len() as u32).collect();
    let mut out = Vec::new();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut guard = 0;
    while idx.len() > 3 && guard < 10_000 {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (p[ia as usize], p[ib as usize], p[ic as usize]);
            if cross(a, b, c) <= 1e-12 {
                continue;
            }
            let inside = idx.iter().any(|&q| {
                if q == ia || q == ib || q == ic {
                    return false;
                }
                let x = p[q as usize];
                cross(a, b, x) > 0.0 && cross(b, c, x) > 0.0 && cross(c, a, x) > 0.0
            });
            if !inside {
                out.push((ia, ib, ic));
                idx.remove(k);
                cut = true;
                break;
            }
        }
        if !cut {
            break;
        }
    }
    if idx.len() == 3 {
        out.push((idx[0], idx[1], idx[2]));
    }
    out
}

/// The holes of a mesh closed: each rim loop fanned from its middle. Returns each new middle
/// vertex with a vertex of its loop (to give it that one's skin).
pub(crate) fn cap(v: &mut Vec<V3>, t: &mut Vec<[u32; 3]>) -> Vec<(u32, u32)> {
    let edges = rim(t);
    let mut next: HashMap<u32, u32> = HashMap::new();
    for &(a, b) in &edges {
        // walk the rim against the triangles' direction so the cap faces out
        next.insert(b, a);
    }
    let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut middles = Vec::new();
    for &(start, _) in &edges {
        if seen.contains(&start) {
            continue;
        }
        let mut lp = vec![start];
        seen.insert(start);
        let mut at = start;
        while let Some(&n) = next.get(&at) {
            if n == start || seen.contains(&n) || lp.len() > 100_000 {
                break;
            }
            seen.insert(n);
            lp.push(n);
            at = n;
        }
        if lp.len() < 3 {
            continue;
        }
        let mid = scale(lp.iter().fold([0.0; 3], |s, &i| add(s, v[i as usize])), 1.0 / lp.len() as f64);
        let m = v.len() as u32;
        v.push(mid);
        middles.push((m, lp[0]));
        for k in 0..lp.len() {
            t.push([lp[k], lp[(k + 1) % lp.len()], m]);
        }
    }
    middles
}

#[cfg(test)]
mod survey {
    use super::*;

    /// Per item: triangles, rim edges, triangles doubled back to back.
    #[test]
    #[ignore]
    fn item_topology() {
        let w = data().unwrap();
        for it in &w.items {
            let mut seen: HashMap<[u32; 3], usize> = HashMap::new();
            for t in &it.triangles {
                let mut k = *t;
                k.sort();
                *seen.entry(k).or_default() += 1;
            }
            let doubled = seen.values().filter(|&&c| c > 1).count();
            eprintln!("{:16} {:2} {:6} tris {:6} rim {:5} doubled {:5}", it.id, it.variant, it.slot, it.triangles.len(), rim(&it.triangles).len(), doubled);
        }
    }
}
