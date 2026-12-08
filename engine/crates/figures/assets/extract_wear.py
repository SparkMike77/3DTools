"""Make wear.bin in this folder: the clothes, hair, hats and gear a figure can wear or hold, from
Quaternius's CC0 packs (all public domain: see LICENSE.txt):

    python extract_wear.py <folder holding the packs as downloaded>

Read from it: "Modular Character Outfits - Fantasy[Standard]", "Ultimate Modular Men- Feb 2022-2026",
"Ultimate Modular Women - April 2022-2026", "Universal Base Characters[Standard]" (hairstyles),
"Ultimate RPG Items Pack - Aug 2019-2026", "Ultimate Gun Pack - July 2019-2026",
"Survival Pack - Sept 2020-2026", "Sci-Fi Essentials Kit[Standard]", and body_male.glb and
body_female.glb of this folder (where the base characters' heads and feet are).

Two kinds of item:

- worn (skinned): a mesh rigged to a skeleton, kept in that skeleton's rest pose with its joints
  and weights. The skeleton ("rig") goes in too, as its joints' rest positions, so the figures
  crate can move the item onto whichever body wears it. The modular characters' rig is not the
  bodies' one (other bone names, other proportions), so each rig also carries the box its head
  and its left foot fill, which hats, hair and shoes are fitted by.
- carried (rigid): a prop in its own frame, in metres at its real size. Held: the grip at the
  origin, +Y the way the fist holds it (out past the thumb), +Z forward (blade edge, muzzle).
  On a hip: hung from the origin (the top of the side touching the body), +X outward, +Y up,
  +Z forward. On the back: the origin on the side touching the back, +Z toward the body, +Y up.

Materials, textures, normals and UVs are dropped; positions are welded and quantized to 16 bits
over each item's box.

wear.bin, little-endian, strings as u8 length + UTF-8:
    b"FWEA", u32 version (1)
    u32 rigs, each: str name, u16 joints, each (str name, 3 x f32 rest position),
                    6 x f32 head box (min, max), 6 x f32 left foot box (min, max)
    u32 items, each: str id, str label, str slot, str variant ("" any body, "m", "f"),
                     u8 kind (0 worn, 1 carried), [u16 rig if worn],
                     u32 vertices V, 3 x f32 min, 3 x f32 max, V x 3 x u16 position,
                     u32 triangles T, T x 3 x u32 corner,
                     [V x (4 x u8 joint, 4 x u8 weight x 255) if worn]
"""
import json, math, struct, sys, base64
from pathlib import Path

NC = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4, 'MAT4': 16}
CT = {5120: 'b', 5121: 'B', 5122: 'h', 5123: 'H', 5125: 'I', 5126: 'f'}
TOP = {'b': 127, 'B': 255, 'h': 32767, 'H': 65535}

FANTASY = 'Modular Character Outfits - Fantasy[Standard]/Modular Character Outfits - Fantasy[Standard]/Exports/glTF (Godot-Unreal)/Modular Parts'
MEN = 'Ultimate Modular Men- Feb 2022-2026/Ultimate Modular Men- Feb 2022/Individual Characters/glTF'
WOMEN = 'Ultimate Modular Women - April 2022-2026/Ultimate Modular Women - April 2022/Individual Characters/glTF'
HAIR = 'Universal Base Characters[Standard]/Universal Base Characters[Standard]/Hairstyles/Rigged to Head Bone/glTF (Godot -Unreal)'
RPG = 'Ultimate RPG Items Pack - Aug 2019-2026/Ultimate RPG Items Pack - Aug 2019/OBJ'
GUNS = 'Ultimate Gun Pack - July 2019-2026/Ultimate Gun Pack - July 2019/OBJ'
SURVIVAL = 'Survival Pack - Sept 2020-2026/Survival Pack - Sept 2020/OBJ'
SCIFI = 'Sci-Fi Essentials Kit[Standard]/OBJ'


class Gltf:
    def __init__(self, path):
        p = Path(path)
        if p.suffix.lower() == '.glb':
            b = p.read_bytes()
            n = struct.unpack_from('<I', b, 12)[0]
            self.j = json.loads(b[20:20 + n])
            m = struct.unpack_from('<I', b, 20 + n)[0]
            self.bufs = [b[28 + n:28 + n + m]]
        else:
            self.j = json.loads(p.read_text(encoding='utf-8'))
            self.bufs = [base64.b64decode(b['uri'].split(',', 1)[1]) if b['uri'].startswith('data:') else (p.parent / b['uri']).read_bytes()
                         for b in self.j['buffers']]
        self.nodes = self.j['nodes']

    def acc(self, i):
        a = self.j['accessors'][i]
        v = self.j['bufferViews'][a['bufferView']]
        buf = self.bufs[v.get('buffer', 0)]
        n, f = NC[a['type']], CT[a['componentType']]
        size = struct.calcsize(f) * n
        stride = v.get('byteStride', size)
        off = v.get('byteOffset', 0) + a.get('byteOffset', 0)
        out = [struct.unpack_from(f'<{n}{f}', buf, off + k * stride) for k in range(a['count'])]
        if a.get('normalized') and f != 'f':
            out = [tuple(x / TOP[f] for x in t) for t in out]
        return out

    def material(self, prim):
        return self.j['materials'][prim['material']].get('name', '') if 'material' in prim else ''

    def skin_joints(self):
        """(name, rest position) of each joint of the first skin, from its inverse bind matrices."""
        s = self.j['skins'][0]
        out = []
        for i, m in zip(s['joints'], self.acc(s['inverseBindMatrices'])):
            out.append((self.nodes[i]['name'], invert_point(m)))
        return out

    def pieces(self, want):
        """Primitives of the skinned meshes whose node name `want` accepts, as (node, material, prim)."""
        for n in self.nodes:
            if 'mesh' in n and 'skin' in n and want(n.get('name', '')):
                for p in self.j['meshes'][n['mesh']]['primitives']:
                    yield n['name'], self.material(p), p


def invert_point(m):
    """The translation of the inverse of the (rigid) column-major matrix m: where the joint is."""
    r = [[m[0], m[4], m[8]], [m[1], m[5], m[9]], [m[2], m[6], m[10]]]
    t = [m[12], m[13], m[14]]
    # inverse of [R t] is [R^T, -R^T t]; R may carry a uniform scale
    s2 = r[0][0] ** 2 + r[1][0] ** 2 + r[2][0] ** 2
    return tuple(-(r[0][k] * t[0] + r[1][k] * t[1] + r[2][k] * t[2]) / s2 for k in range(3))


# --- worn items ---------------------------------------------------------------------------------

SKIN = ('Skin', 'Eye', 'Eyebrows', 'MI_Regular_Male', 'MI_Regular_Female')


def not_skin(mat):
    return not any(mat.startswith(s) for s in SKIN)


def only(*mats):
    return lambda m: m in mats


def ends(*suffixes):
    return lambda n: any(n.endswith(s) for s in suffixes)


def named(*names):
    return lambda n: n in names


# (rig, file, node filter, material filter); variants "m" and "f" or "" for every body
F = lambda name, mats=not_skin, nodes=None: ('fantasy_male' if name.startswith('Male') else 'ubc_female', f'{FANTASY}/{name}.gltf', nodes or (lambda n: True), mats)
M = lambda name, piece, mats=not_skin: ('modular_men', f'{MEN}/{name}.gltf', ends(*piece.split('|')), mats)
W = lambda name, piece, mats=not_skin: ('modular_women', f'{WOMEN}/{name}.gltf', ends(*piece.split('|')), mats)
H = lambda name: ('ubc_female', f'{HAIR}/{name}.gltf', lambda n: True, lambda m: True)

WORN = [
    # Shirt / top
    ('peasant_tunic', 'Peasant tunic', 'top', {'m': [F('Male_Peasant_Body'), F('Male_Peasant_Arms')], 'f': [F('Female_Peasant_Body'), F('Female_Peasant_Arms')]}),
    ('ranger_tunic', 'Ranger tunic', 'top', {'m': [F('Male_Ranger_Body', nodes=named('Male_Ranger_Body')), F('Male_Ranger_Arms')],
                                             'f': [F('Female_Ranger_Body', nodes=named('Female_Ranger_Body')), F('Female_Ranger_Arms')]}),
    ('tshirt', 'T-shirt', 'top', {'m': [M('Casual_2', '_Body')], 'f': [W('Casual', '_Body')]}),
    ('short_sleeves', 'Short-sleeved shirt', 'top', {'m': [M('Adventurer', '_Body')], 'f': [W('Soldier', '_Body')]}),
    ('tank_top', 'Tank top', 'top', {'m': [M('Beach', '_Body')], 'f': [W('Formal', '_Body')]}),
    ('long_sleeves', 'Long-sleeved shirt', 'top', {'': [M('Farmer', '_Body')]}),
    ('crop_top', 'Crop top', 'top', {'': [W('Punk', '_Body')]}),
    # Jacket / coat / robe
    ('suit_jacket', 'Suit jacket', 'coat', {'m': [M('Suit', '_Body')], 'f': [W('Suit', '_Body')]}),
    ('hoodie', 'Hoodie', 'coat', {'': [M('Casual_Hoodie', '_Body')]}),
    ('vest', 'Sleeveless jacket', 'coat', {'': [M('Punk', '_Body')]}),
    ('royal', 'Royal tunic and pauldrons', 'coat', {'': [M('King', '_Body')]}),
    ('tactical', 'Tactical jacket and gloves', 'coat', {'': [M('Swat', '_Body')]}),
    ('spacesuit', 'Space suit', 'coat', {'': [M('Spacesuit', '_Body')]}),
    ('scifi', 'Sci-fi bodysuit', 'coat', {'': [W('SciFi', '_Body')]}),
    ('robe', 'Witch robe', 'coat', {'': [W('Witch', '_Body')]}),
    ('pauldrons', 'Ranger pauldrons', 'coat', {'m': [F('Male_Ranger_Acc_Pauldron')], 'f': [F('Female_Ranger_Acc_Pauldrons')]}),
    # Trousers / legs
    ('peasant_trousers', 'Peasant trousers', 'legs', {'m': [F('Male_Peasant_Legs')], 'f': [F('Female_Peasant_Legs')]}),
    ('ranger_trousers', 'Ranger trousers', 'legs', {'m': [F('Male_Ranger_Legs')], 'f': [F('Female_Ranger_Legs')]}),
    ('jeans', 'Jeans', 'legs', {'m': [M('Casual_2', '_Legs')], 'f': [W('Casual', '_Legs')]}),
    ('cargo', 'Cargo trousers', 'legs', {'m': [M('Adventurer', '_Legs')], 'f': [W('Soldier', '_Legs')]}),
    ('suit_trousers', 'Suit trousers', 'legs', {'m': [M('Suit', '_Legs')], 'f': [W('Suit', '_Legs')]}),
    ('shorts', 'Shorts', 'legs', {'': [M('Beach', '_Legs')]}),
    ('armoured_legs', 'Armoured legs', 'legs', {'': [M('King', '_Legs')]}),
    ('tactical_trousers', 'Tactical trousers', 'legs', {'': [M('Swat', '_Legs')]}),
    ('space_legs', 'Space suit legs', 'legs', {'': [M('Spacesuit', '_Legs')]}),
    ('skirt', 'Skirt', 'legs', {'': [W('Formal', '_Legs')]}),
    ('witch_skirt', 'Witch skirt', 'legs', {'': [W('Witch', '_Legs')]}),
    # Shoes / boots
    ('peasant_shoes', 'Peasant shoes', 'feet', {'m': [F('Male_Peasant_Feet')], 'f': [F('Female_Peasant_Feet')]}),
    ('ranger_boots', 'Ranger boots', 'feet', {'m': [F('Male_Ranger_Feet_Boots')], 'f': [F('Female_Ranger_Feet')]}),
    ('sneakers', 'Sneakers', 'feet', {'m': [M('Casual_2', '_Feet')], 'f': [W('Casual', '_Feet')]}),
    ('boots', 'Boots', 'feet', {'m': [M('Adventurer', '_Feet')], 'f': [W('Adventurer', '_Feet')]}),
    ('dress_shoes', 'Dress shoes', 'feet', {'m': [M('Suit', '_Feet')], 'f': [W('Suit', '_Feet')]}),
    ('work_boots', 'Work boots', 'feet', {'m': [M('Worker', '_Feet')], 'f': [W('Worker', '_Feet')]}),
    ('armoured_boots', 'Armoured boots', 'feet', {'': [M('King', '_Feet')]}),
    ('space_boots', 'Space boots', 'feet', {'': [M('Spacesuit', '_Feet')]}),
    # Hat / hood / mask
    ('hood', 'Ranger hood', 'hat', {'m': [F('Male_Ranger_Head_Hood')], 'f': [F('Female_Ranger_Head_Hood')]}),
    ('straw_hat', 'Straw hat', 'hat', {'': [M('Farmer', '_Head', only('Beige', 'Red'))]}),
    ('crown', 'Crown', 'hat', {'': [M('King', '_Head', only('Gold'))]}),
    ('hard_hat', 'Hard hat', 'hat', {'': [M('Worker', '_Head', only('Worker_Yellow'))]}),
    ('witch_hat', 'Witch hat', 'hat', {'': [W('Witch', '_Head', only('Purple', 'Gold'))]}),
    ('balaclava', 'Balaclava and headset', 'hat', {'': [M('Swat', '_Head', lambda m: True)]}),
    ('space_helmet', 'Space helmet', 'hat', {'': [M('Spacesuit', '_Head', lambda m: True)]}),
    # Hair
    ('buzzed', 'Buzzed', 'hair', {'': [H('Hair_Buzzed')]}),
    ('buzzed_soft', 'Buzzed, soft', 'hair', {'': [H('Hair_BuzzedFemale')]}),
    ('parted', 'Short, parted', 'hair', {'': [H('Hair_SimpleParted')]}),
    ('long', 'Long', 'hair', {'': [H('Hair_Long')]}),
    ('buns', 'Buns', 'hair', {'': [H('Hair_Buns')]}),
    ('swept', 'Short, swept', 'hair', {'': [M('Suit', '_Head', only('Hair'))]}),
    ('messy', 'Short, tied back', 'hair', {'': [M('Casual_2', '_Head', only('Hair'))]}),
    ('king', 'Long, with beard', 'hair', {'': [M('King', '_Head', only('Hair_White'))]}),
    ('mohawk', 'Mohawk', 'hair', {'': [W('Punk', '_Head', only('Pink', 'Hair_Brown'))]}),
    ('bob', 'Bob', 'hair', {'': [W('Casual', '_Head', only('Hair_Brown', 'Hair_Blond'))]}),
    ('straight', 'Long, tied back', 'hair', {'': [W('Medieval', '_Head', only('White'))]}),
    ('ponytail', 'Shoulder length', 'hair', {'': [W('Soldier', '_Head', only('Hair_Brown'))]}),
    ('witch_hair', 'Long, loose', 'hair', {'': [W('Witch', '_Head', only('Hair_Black'))]}),
    ('scifi_hair', 'Side-swept', 'hair', {'': [W('SciFi', '_Head', only('Hair_Black'))]}),
    # Beard
    ('beard', 'Beard', 'beard', {'': [H('Hair_Beard')]}),
    ('moustache', 'Moustache', 'beard', {'': [M('Worker', '_Head', only('Moustache'))]}),
    # Back
    ('adventurer_pack', 'Adventurer backpack', 'back', {'': [M('Adventurer', 'Backpack', lambda m: True)]}),
    # Belt
    ('ranger_belt', 'Ranger belts', 'belt', {'m': [F('Male_Ranger_Body', nodes=ends('Belt_1', 'Belt_2'))], 'f': [F('Female_Ranger_Body', nodes=ends('Belt_1', 'Belt_2'))]}),
    # Heads that can stand in for the body's own
    ('modular_head', 'Modular man', 'head', {'': [M('Suit', '_Head', only('Skin', 'Eye', 'Eyebrows'))]}),
    ('modular_head_round', 'Modular man, round', 'head', {'': [M('Worker', '_Head', only('Skin', 'Eye', 'Eyebrows'))]}),
]

# --- carried items ------------------------------------------------------------------------------

# held: (id, label, file, up, forward, grip (source units), real length (m) of the longest side)
HELD = [
    ('sword', 'Sword', f'{RPG}/Sword.obj', '+y', '+x', (0, -0.17, 0), 0.95),
    ('greatsword', 'Greatsword', f'{RPG}/Sword_big.obj', '+y', '+x', (0, 0.08, 0), 1.3),
    ('dagger', 'Dagger', f'{RPG}/Dagger.obj', '+y', '+x', (0, -0.12, 0), 0.4),
    ('hand_axe', 'Hand axe', f'{RPG}/Axe_small.obj', '+y', '+x', (0, -0.45, 0), 0.6),
    ('battle_axe', 'Battle axe', f'{RPG}/Axe_Double.obj', '+y', '+x', (0, -0.42, 0), 0.95),
    ('warhammer', 'Warhammer', f'{RPG}/Hammer_Double.obj', '+y', '+x', (0, -0.6, 0), 0.9),
    ('bow', 'Bow', f'{RPG}/Bow_Wooden.obj', '+y', '-x', (-0.06, 0, 0), 1.4),
    ('woodsman_axe', 'Woodsman\'s axe', f'{SURVIVAL}/Axe.obj', '+y', '-x', (0, -0.55, 0), 0.75),
    ('knife', 'Knife', f'{SURVIVAL}/Knife.obj', '+y', '-x', (0, -0.15, 0), 0.3),
    ('shovel', 'Shovel', f'{SURVIVAL}/Shovel.obj', '+y', '+z', (0, 0.85, 0), 1.0),
    ('torch', 'Torch', f'{SURVIVAL}/WoodenTorch_Fire.obj', '+y', '+x', (0, -0.2, 0), 0.6),
    ('flashlight', 'Flashlight', f'{SURVIVAL}/Torch.obj', '+y', '+x', (0, -0.55, 0), 0.25),
    ('book', 'Book', f'{RPG}/Book1_Closed.obj', '+y', '+z', (0, -0.3, -0.2), 0.25),
    ('scroll', 'Scroll', f'{RPG}/Scroll.obj', '+x', '+z', (0, 0, 0), 0.35),
    ('potion', 'Potion', f'{RPG}/Potion1_Filled.obj', '+y', '+z', (0, 0.35, 0), 0.15),
    ('pistol', 'Pistol', f'{GUNS}/Pistol_1.obj', '0.25,1,0', '+x', (-0.08, -0.05, 0), 0.22),
    ('revolver', 'Revolver', f'{GUNS}/Revolver_1.obj', '0.25,1,0', '+x', (-0.05, -0.12, 0), 0.28),
    ('flare_gun', 'Flare gun', f'{SURVIVAL}/FlareGun.obj', '0.3,1,0', '+x', (-0.15, -0.2, 0), 0.28),
    ('smg', 'Submachine gun', f'{GUNS}/SubmachineGun_1.obj', '0.25,1,0', '+x', (0.05, -0.3, 0), 0.45),
    ('rifle', 'Assault rifle', f'{GUNS}/AssaultRifle_1.obj', '0.25,1,0', '+x', (0.15, -0.2, 0), 0.8),
    ('shotgun', 'Shotgun', f'{GUNS}/Shotgun_1.obj', '0.25,1,0', '+x', (-0.3, -0.12, 0), 1.0),
    ('sniper', 'Sniper rifle', f'{GUNS}/SniperRifle_1.obj', '0.25,1,0', '+x', (-0.35, -0.2, 0), 1.2),
    ('blaster', 'Sci-fi pistol', f'{SCIFI}/Gun_Pistol.obj', '-0.3,1,0', '-x', (0.0, 0.0, 0), 0.3),
    ('blaster_rifle', 'Sci-fi rifle', f'{SCIFI}/Gun_Rifle.obj', '-0.3,1,0', '-x', (0.05, 0.0, 0), 0.9),
]

# on a hip: (id, label, file, outward, up, real length (m) of the longest side)
HIP = [
    ('pouch', 'Pouch', f'{RPG}/Pouch.obj', '+z', '+y', 0.16),
    ('satchel', 'Satchel', f'{RPG}/Bag.obj', '+z', '+y', 0.3),
    ('potion', 'Potion', f'{RPG}/Potion4_Filled.obj', '+z', '+y', 0.15),
    ('water_bottle', 'Water bottle', f'{SURVIVAL}/WaterBottle_1.obj', '+z', '+y', 0.24),
    ('flashlight', 'Flashlight', f'{SURVIVAL}/Torch.obj', '+z', '+y', 0.25),
    ('radio', 'Radio', f'{SURVIVAL}/Radio.obj', '+z', '+y', 0.2),
    ('first_aid', 'First aid kit', f'{SURVIVAL}/FirstAidKit.obj', '+z', '+y', 0.22),
    ('book', 'Book', f'{RPG}/Book1_Closed.obj', '+x', '+y', 0.22),
    ('scroll', 'Scroll', f'{RPG}/Scroll.obj', '+z', '+x', 0.3),
    ('dagger', 'Dagger', f'{RPG}/Dagger.obj', '+z', '-y', 0.4),
    ('knife', 'Knife', f'{SURVIVAL}/Knife.obj', '+z', '-y', 0.3),
    ('sword', 'Sword', f'{RPG}/Sword.obj', '+z', '-y', 0.95),
    ('hand_axe', 'Hand axe', f'{RPG}/Axe_small.obj', '+z', '-y', 0.6),
    ('pistol', 'Pistol', f'{GUNS}/Pistol_1.obj', '+z', '-x', 0.22),
    ('revolver', 'Revolver', f'{GUNS}/Revolver_1.obj', '+z', '-x', 0.28),
]

# on the back: (id, label, file, toward the body, up, real height (m))
BACK = [
    ('backpack', 'Backpack', f'{RPG}/Backpack.obj', '+z', '+y', 0.5),
    ('rucksack', 'Rucksack', f'{SURVIVAL}/Backpack.obj', '-z', '+y', 0.62),
]


def read_obj(path):
    vs, fs = [], []
    for line in open(path, encoding='utf-8', errors='replace'):
        if line.startswith('v '):
            vs.append(tuple(float(x) for x in line.split()[1:4]))
        elif line.startswith('f '):
            ix = [int(t.split('/')[0]) for t in line.split()[1:]]
            ix = [i - 1 if i > 0 else len(vs) + i for i in ix]
            fs += [(ix[0], ix[k], ix[k + 1]) for k in range(1, len(ix) - 1)]
    return vs, fs


def axis(s):
    if ',' in s:
        v = [float(x) for x in s.split(',')]
    else:
        v = [0.0, 0.0, 0.0]
        v['xyz'.index(s[1])] = 1.0 if s[0] == '+' else -1.0
    n = math.sqrt(sum(x * x for x in v))
    return [x / n for x in v]


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def frame(y, z):
    """Orthonormal (x, y, z) with y as given and z as near the given z as it can be."""
    z = [c - dot(z, y) * d for c, d in zip(z, y)]
    n = math.sqrt(dot(z, z))
    z = [c / n for c in z]
    return cross(y, z), y, z


def to_frame(vs, origin, axes, k):
    return [tuple(dot([p[i] - origin[i] for i in range(3)], a) * k for a in axes) for p in vs]


def box(vs):
    return [min(p[k] for p in vs) for k in range(3)], [max(p[k] for p in vs) for k in range(3)]


# --- welding, packing ---------------------------------------------------------------------------

def weld(vs, fs, skin=None):
    key = {}
    remap, out_v, out_s = [], [], []
    for i, p in enumerate(vs):
        k = tuple(round(c, 6) for c in p)
        if k not in key:
            key[k] = len(out_v)
            out_v.append(p)
            if skin is not None:
                out_s.append(skin[i])
        remap.append(key[k])
    # degenerate triangles dropped; a triangle given twice kept once, or, given twice facing
    # opposite ways (an inner double wall), dropped both times
    first = {}
    for t in fs:
        a, b, c = (remap[i] for i in t)
        if a == b or b == c or a == c:
            continue
        key = tuple(sorted((a, b, c)))
        turn = min((a, b, c), (b, c, a), (c, a, b))
        if key not in first:
            first[key] = [turn, 1]
        elif first[key][0] == turn:
            continue
        else:
            first[key][1] = 0
    tris = [tuple(v[0]) for v in first.values() if v[1]]
    return out_v, tris, (out_s if skin is not None else None)


def s(text):
    b = text.encode()
    return struct.pack('<B', len(b)) + b


def pack_mesh(vs, fs):
    lo, hi = box(vs)
    span = [max(h - l, 1e-9) for l, h in zip(lo, hi)]
    q = b''.join(struct.pack('<3H', *(round((p[k] - lo[k]) / span[k] * 65535) for k in range(3))) for p in vs)
    return (struct.pack('<I', len(vs)) + struct.pack('<6f', *lo, *hi) + q
            + struct.pack('<I', len(fs)) + b''.join(struct.pack('<3I', *t) for t in fs))


def pack_skin(skin):
    out = bytearray()
    for js, ws in skin:
        pairs = sorted(zip(ws, js), reverse=True)[:4]
        total = sum(w for w, _ in pairs) or 1.0
        q = [round(w / total * 255) for w, _ in pairs]
        q[0] += 255 - sum(q)
        out += struct.pack('<4B4B', *[j for _, j in pairs], *q)
    return bytes(out)


# --- rigs ---------------------------------------------------------------------------------------

def rig_of_gltf(g, ankle=None):
    joints = g.skin_joints()
    if ankle is not None:
        # the modular characters' foot joints are at the sole: put them at the ankle, where the
        # leg's segment ends (they are only used as landmarks)
        joints = [(n, (p[0], ankle[0], p[2] + ankle[1]) if n.startswith('Foot.') else p) for n, p in joints]
    return joints


def body_boxes(path):
    """Head and left-foot boxes of a base character body: its vertices mostly skinned there."""
    g = Gltf(path)
    s = g.j['skins'][0]
    names = [g.nodes[i]['name'] for i in s['joints']]
    head, foot = [], []
    for _, _, p in g.pieces(lambda n: True):
        pos = g.acc(p['attributes']['POSITION'])
        js = g.acc(p['attributes']['JOINTS_0'])
        ws = g.acc(p['attributes']['WEIGHTS_0'])
        for v, j, w in zip(pos, js, ws):
            top = names[int(j[max(range(4), key=lambda k: w[k])])]
            if top == 'Head':
                head.append(v)
            elif top in ('foot_l', 'ball_l') and v[0] > 0:
                foot.append(v)
    return box(head), box(foot)


def piece_points(g, want, mats, joint=None):
    """Positions of the primitives `want` and `mats` accept; only those mostly skinned to `joint` if given."""
    names = [g.nodes[i]['name'] for i in g.j['skins'][0]['joints']]
    out = []
    for _, mat, p in g.pieces(want):
        if not mats(mat):
            continue
        pos = g.acc(p['attributes']['POSITION'])
        if joint is None:
            out += pos
            continue
        js = g.acc(p['attributes']['JOINTS_0'])
        ws = g.acc(p['attributes']['WEIGHTS_0'])
        out += [v for v, j, w in zip(pos, js, ws) if names[int(j[max(range(4), key=lambda k: w[k])])] == joint]
    return out


def shrink(b, d):
    (lo, hi) = b
    return [lo[0] + d[0], lo[1] + d[1], lo[2] + d[2]], [hi[0] - d[0], hi[1] - d[3], hi[2] - d[2]]


def rigs(root, here):
    out = []
    male_head, male_foot = body_boxes(here / 'body_male.glb')
    fem_head, fem_foot = body_boxes(here / 'body_female.glb')
    gm = Gltf(root / FANTASY / 'Male_Ranger_Body.gltf')
    jm = rig_of_gltf(gm)
    # the outfits' male rig is the "regular" male, narrower than the superhero body: its feet are
    # where its foot joints are
    body_foot_x = 0.1143
    rig_foot_x = dict(jm)['foot_l'][0]
    male_foot = ([male_foot[0][0] - body_foot_x + rig_foot_x] + male_foot[0][1:], [male_foot[1][0] - body_foot_x + rig_foot_x] + male_foot[1][1:])
    out.append(('fantasy_male', jm, male_head, male_foot))
    out.append(('ubc_female', rig_of_gltf(Gltf(root / FANTASY / 'Female_Ranger_Body.gltf')), fem_head, fem_foot))
    for name, folder, head_from, shoe_from in (('modular_men', MEN, 'Suit', 'Casual_2'), ('modular_women', WOMEN, 'Suit', 'Casual')):
        g = Gltf(root / folder / f'{head_from}.gltf')
        # the head as the base characters' head box takes it: what is mostly skinned to the head bone
        head = box(piece_points(g, ends('_Head'), lambda m: m.startswith('Skin') or m in ('Eye', 'Eyebrows'), joint='Head'))
        shoes = Gltf(root / folder / f'{shoe_from}.gltf')
        foot = box([p for p in piece_points(shoes, ends('_Feet'), lambda m: True) if p[0] > 0])
        # the foot inside the trainer: 6 mm in at the sides, front and back, 15 mm of sole
        foot = shrink(foot, (0.006, 0.015, 0.006, 0.0))
        out.append((name, rig_of_gltf(g, ankle=(0.08, -0.02)), head, foot))
    return out


def write(root, here):
    rig_list = rigs(root, here)
    rig_index = {r[0]: i for i, r in enumerate(rig_list)}
    blob = bytearray(b'FWEA' + struct.pack('<I', 1))
    blob += struct.pack('<I', len(rig_list))
    for name, joints, head, foot in rig_list:
        blob += s(name) + struct.pack('<H', len(joints))
        for n, p in joints:
            blob += s(n) + struct.pack('<3f', *p)
        blob += struct.pack('<6f', *head[0], *head[1]) + struct.pack('<6f', *foot[0], *foot[1])
    items = []
    for wid, label, slot, variants in WORN:
        for variant, sources in variants.items():
            vs, fs, skin = [], [], []
            rig = None
            for rig_name, path, want, mats in sources:
                rig = rig_name
                g = Gltf(root / path)
                for _, mat, p in g.pieces(want):
                    if not mats(mat):
                        continue
                    base = len(vs)
                    vs += g.acc(p['attributes']['POSITION'])
                    js = g.acc(p['attributes']['JOINTS_0'])
                    ws = g.acc(p['attributes']['WEIGHTS_0'])
                    skin += [(tuple(int(x) for x in j), w) for j, w in zip(js, ws)]
                    fs += [tuple(i[0] + base for i in tri) for tri in zip(*[iter(g.acc(p['indices']))] * 3)]
            if not vs:
                raise SystemExit(f'{wid} {variant}: nothing found')
            vs, fs, skin = weld(vs, fs, skin)
            items.append((wid, label, slot, variant, 0, rig_index[rig], vs, fs, skin))
    for wid, label, path, up, fwd, grip, length in HELD:
        vs, fs = read_obj(root / path)
        x, y, z = frame(axis(up), axis(fwd))
        lo, hi = box(vs)
        k = length / max(h - l for l, h in zip(lo, hi))
        vs, fs, _ = weld(to_frame(vs, grip, (x, y, z), k), fs)
        items.append((wid, label, 'hand', '', 1, None, vs, fs, None))
    for wid, label, path, out_axis, up, length in HIP:
        vs, fs = read_obj(root / path)
        y = axis(up)
        # +X outward, +Y up, +Z = X cross Y (forward on the left hip)
        xo = axis(out_axis)
        xo = [c - dot(xo, y) * d for c, d in zip(xo, y)]
        n = math.sqrt(dot(xo, xo))
        xo = [c / n for c in xo]
        zf = cross(xo, y)
        lo, hi = box(vs)
        k = length / max(h - l for l, h in zip(lo, hi))
        local = to_frame(vs, (0, 0, 0), (xo, y, zf), k)
        llo, lhi = box(local)
        # hung from the top of its inner side
        origin = (llo[0], lhi[1], (llo[2] + lhi[2]) / 2)
        local = [tuple(p[i] - origin[i] for i in range(3)) for p in local]
        local, fs, _ = weld(local, fs)
        items.append((wid, label, 'hip', '', 1, None, local, fs, None))
    for wid, label, path, toward, up, height in BACK:
        vs, fs = read_obj(root / path)
        y = axis(up)
        x, _, z = frame(y, axis(toward))
        lo, hi = box(vs)
        k = height / (hi[1] - lo[1])
        local = to_frame(vs, (0, 0, 0), (x, y, z), k)
        llo, lhi = box(local)
        # its top a little below the shoulders: origin on the side against the back, a third down
        origin = ((llo[0] + lhi[0]) / 2, lhi[1] - (lhi[1] - llo[1]) / 3, lhi[2])
        local = [tuple(p[i] - origin[i] for i in range(3)) for p in local]
        local, fs, _ = weld(local, fs)
        items.append((wid, label, 'back', '', 1, None, local, fs, None))
    blob += struct.pack('<I', len(items))
    for wid, label, slot, variant, kind, rig, vs, fs, skin in items:
        blob += s(wid) + s(label) + s(slot) + s(variant) + struct.pack('<B', kind)
        if kind == 0:
            blob += struct.pack('<H', rig)
        blob += pack_mesh(vs, fs)
        if kind == 0:
            blob += pack_skin(skin)
    (here / 'wear.bin').write_bytes(bytes(blob))
    print('wear.bin', len(blob), 'bytes,', len(items), 'items')


if __name__ == '__main__':
    write(Path(sys.argv[1]), Path(__file__).parent)
