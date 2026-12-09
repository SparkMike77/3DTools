"""Make wear.bin in this folder: the clothes, hair, hats and gear a figure can wear or hold, from
Quaternius's CC0 packs (all public domain: see LICENSE.txt):

    python extract_wear.py <folder holding the packs as downloaded>

Read from it: "Modular Character Outfits - Fantasy[Standard]", "Ultimate Modular Men- Feb 2022-2026",
"Ultimate Modular Women - April 2022-2026", "Universal Base Characters[Standard]" (hairstyles),
"Ultimate RPG Items Pack - Aug 2019-2026", "Ultimate Gun Pack - July 2019-2026",
"Survival Pack - Sept 2020-2026", "Sci-Fi Essentials Kit[Standard]", and body_male.glb and
body_female.glb of this folder (where the base characters' heads and feet are). Also writes
body_modular_men.glb and body_modular_women.glb: a modular character each, as a figure body.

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
    b"FWEA", u32 version (3)
    u32 rigs, each: str name, u16 joints, each (str name, 3 x f32 rest position),
                    6 x f32 head box (min, max), 6 x f32 left foot box (min, max)
    u32 items, each: str id, str label, str slot, str variant ("" any body, "m", "f"),
                     u8 kind (0 worn over the body, 1 carried, 2 a piece of a body: it takes
                     the place of that part), [u16 rig if worn or a piece],
                     u32 vertices V, 3 x f32 min, 3 x f32 max, V x 3 x u16 position,
                     u32 triangles T, T x 3 x u32 corner,
                     [V x (4 x u8 joint, 4 x u8 weight x 255) if worn or a piece],
                     [u32 S if a piece: its triangles from S on are bare skin (hands, a face),
                      which goes with the body; the ones before, what it is made of]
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


def is_skin(mat):
    return any(mat.startswith(x) for x in SKIN)


def ALL(mat):
    return True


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
    # pieces of the base characters' own outfits: each takes the place of that part of the body
    # (kind 2), with the skin it shows (the hands of the arms)
    ('peasant_tunic', 'Peasant tunic', 'top', {'m': [F('Male_Peasant_Body', ALL), F('Male_Peasant_Arms', ALL)], 'f': [F('Female_Peasant_Body', ALL), F('Female_Peasant_Arms', ALL)]}),
    ('ranger_tunic', 'Ranger tunic', 'top', {'m': [F('Male_Ranger_Body', ALL, named('Male_Ranger_Body')), F('Male_Ranger_Arms', ALL)],
                                             'f': [F('Female_Ranger_Body', ALL, named('Female_Ranger_Body')), F('Female_Ranger_Arms', ALL)]}),
    ('peasant_trousers', 'Peasant trousers', 'legs', {'m': [F('Male_Peasant_Legs', ALL)], 'f': [F('Female_Peasant_Legs', ALL)]}),
    ('ranger_trousers', 'Ranger trousers', 'legs', {'m': [F('Male_Ranger_Legs', ALL)], 'f': [F('Female_Ranger_Legs', ALL)]}),
    ('peasant_shoes', 'Peasant shoes', 'feet', {'m': [F('Male_Peasant_Feet', ALL)], 'f': [F('Female_Peasant_Feet', ALL)]}),
    ('ranger_boots', 'Ranger boots', 'feet', {'m': [F('Male_Ranger_Feet_Boots', ALL)], 'f': [F('Female_Ranger_Feet', ALL)]}),
    # worn over them
    ('pauldrons', 'Ranger pauldrons', 'coat', {'m': [F('Male_Ranger_Acc_Pauldron')], 'f': [F('Female_Ranger_Acc_Pauldrons')]}),
    ('hood', 'Ranger hood', 'hat', {'m': [F('Male_Ranger_Head_Hood')], 'f': [F('Female_Ranger_Head_Hood')]}),
    ('ranger_belt', 'Ranger belts', 'belt', {'m': [F('Male_Ranger_Body', nodes=ends('Belt_1', 'Belt_2'))], 'f': [F('Female_Ranger_Body', nodes=ends('Belt_1', 'Belt_2'))]}),
    # hair and beards of the base characters
    ('buzzed', 'Buzzed', 'hair', {'': [H('Hair_Buzzed')]}),
    ('buzzed_soft', 'Buzzed, soft', 'hair', {'': [H('Hair_BuzzedFemale')]}),
    ('parted', 'Short, parted', 'hair', {'': [H('Hair_SimpleParted')]}),
    ('long', 'Long', 'hair', {'': [H('Hair_Long')]}),
    ('buns', 'Buns', 'hair', {'': [H('Hair_Buns')]}),
    ('beard', 'Beard', 'beard', {'': [H('Hair_Beard')]}),
    # the modular characters' own pack: worn over the body (its back)
    ('adventurer_pack', 'Adventurer backpack', 'back', {'': [M('Adventurer', 'Backpack', lambda m: True)]}),
]

# the modular characters: every piece of every one, to make a modular body of (kind 2, slots
# mhead, mtop, mlegs, mfeet; variant m: the men's pack, f: the women's)
MEN_CHARACTERS = [('Adventurer', 'Adventurer'), ('Beach', 'Beach'), ('Casual_2', 'Casual'), ('Casual_Hoodie', 'Hoodie'), ('Farmer', 'Farmer'),
                  ('King', 'King'), ('Punk', 'Punk'), ('Spacesuit', 'Space suit'), ('Suit', 'Suit'), ('Swat', 'SWAT'), ('Worker', 'Worker')]
WOMEN_CHARACTERS = [('Adventurer', 'Adventurer'), ('Casual', 'Casual'), ('Formal', 'Formal'), ('Medieval', 'Medieval'), ('Punk', 'Punk'),
                    ('SciFi', 'Sci-fi'), ('Soldier', 'Soldier'), ('Suit', 'Suit'), ('Witch', 'Witch'), ('Worker', 'Worker')]
PIECES = [('mhead', '_Head'), ('mtop', '_Body'), ('mlegs', '_Legs|_Pants'), ('mfeet', '_Feet')]
# the modular bodies made of one character each (the one a body starts out as)
MODULAR_BODIES = [('body_modular_men', MEN, 'Casual_2'), ('body_modular_women', WOMEN, 'Casual')]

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
    ('dart', 'Dart', f'{RPG}/Dart.obj', '+y', '+x', (0, -0.1, 0), 0.3),
    ('arrow', 'Arrow', f'{RPG}/Arrow.obj', '+y', '+x', (0, -0.25, 0), 0.75),
    ('open_book', 'Open book', f'{RPG}/Book1_Open.obj', '+z', '-x', (0.38, 0, 0), 0.3),
    ('chalice', 'Chalice', f'{RPG}/Chalice.obj', '+y', '+x', (0, 0.25, 0), 0.2),
    ('crystal', 'Crystal', f'{RPG}/Crystal2.obj', '+y', '+x', (0, -0.15, 0), 0.15),
    ('gem', 'Gem', f'{RPG}/Crystal5.obj', '+y', '+x', (0, -0.05, 0), 0.08),
    ('skull', 'Skull', f'{RPG}/Skull.obj', '+y', '+z', (0, -0.25, 0), 0.22),
    ('chicken_leg', 'Chicken leg', f'{RPG}/ChickenLeg.obj', '+x', '+z', (-0.42, 0, 0), 0.2),
    ('parchment', 'Parchment', f'{RPG}/Parchment.obj', '+x', '-y', (0, 0.38, 0.15), 0.35),
    ('potion_diamond', 'Potion, diamond flask', f'{RPG}/Potion11_Filled.obj', '+y', '+x', (0, 0.4, 0), 0.15),
    ('hatchet', 'Hatchet', f'{SURVIVAL}/Axe_Small.obj', '+y', '-x', (0, -0.6, 0), 0.45),
    ('phone', 'Phone', f'{SURVIVAL}/Phone.obj', '+y', '+x', (0, -0.15, 0), 0.15),
    ('pan', 'Frying pan', f'{SURVIVAL}/Pan.obj', '+z', '-y', (0, 0, -0.25), 0.5),
    ('small_pan', 'Small pan', f'{SURVIVAL}/Pan_Small.obj', '+z', '-y', (0, 0, -0.3), 0.36),
    ('gas_can', 'Gas can', f'{SURVIVAL}/GasCan.obj', '+x', '-y', (0.1, 2.3, 0), 0.45),
    ('paddle', 'Paddle', f'{SURVIVAL}/Raft_Paddle.obj', '-z', '+x', (0, 0, -4.3), 1.5),
    ('mug', 'Mug', f'{SCIFI}/Prop_Mug.obj', '+y', '-x', (0.095, 0.09, 0), 0.12),
    ('grenade', 'Grenade', f'{SCIFI}/Prop_Grenade.obj', '+y', '-x', (0, 0, 0), 0.12),
]

# rigid props worn on the body, fitted to a rig here and skinned to it (kind 0, like the clothes):
# crowns on the head (wholly on the head bone, sized and set by the head box), and chest armour
# (sized to a tunic's torso, each point skinned as the tunic point nearest it). (id, label, file)
CROWNS = [('crown', 'Crown', f'{RPG}/Crown.obj'), ('crown_jewelled', 'Crown, jewelled', f'{RPG}/Crown2.obj')]
ARMOUR = [('leather_armour', 'Leather armour', f'{RPG}/Armor_Leather.obj'),
          ('plate_armour', 'Plate armour', f'{RPG}/Armor_Metal.obj'),
          ('spiked_armour', 'Spiked armour', f'{RPG}/Armor_Black.obj')]
# the armours share one torso, the leather one's (it has no pauldrons or spikes): each is fitted
# as that is
ARMOUR_TORSO = f'{RPG}/Armor_Leather.obj'
# which tunic each body's armour is fitted to: variant, rig, the tunic's body
ARMOUR_FIT = [('m', 'fantasy_male', ['Male_Peasant_Body']), ('f', 'ubc_female', ['Female_Peasant_Body'])]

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

def weld(vs, fs, skin=None, tags=None):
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
    if tags is not None:
        tag_of = {}
        for t, g in zip(fs, tags):
            a, b, c = (remap[i] for i in t)
            tag_of.setdefault(tuple(sorted((a, b, c))), g)
        tris.sort(key=lambda t: tag_of.get(tuple(sorted(t)), 0))
        split = sum(1 for t in tris if tag_of.get(tuple(sorted(t)), 0) == 0)
        return out_v, tris, (out_s if skin is not None else None), split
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


def worn_props(root, rig_list, rig_index):
    """The crowns and armours as worn items: placed on a rig, skinned to it."""
    out = []
    # crowns: on the base female rig's head, any body (the head box moves them onto the wearer's)
    rig = 'ubc_female'
    _, joints, head, _ = rig_list[rig_index[rig]]
    head_bone = [n for n, _ in joints].index('Head')
    (hlo, hhi) = head
    width = hhi[0] - hlo[0]
    for wid, label, path in CROWNS:
        vs, fs = read_obj(root / path)
        lo, hi = box(vs)
        # as wide as the head and a little more, its band's foot a third of the way down from the crown
        k = width * CROWN_WIDTH / (hi[0] - lo[0])
        cx, cz = (hlo[0] + hhi[0]) / 2, (hlo[2] + hhi[2]) / 2 + CROWN_BACK * (hhi[2] - hlo[2])
        y0 = hhi[1] - CROWN_DOWN * (hhi[1] - hlo[1])
        vs = [((p[0] - (lo[0] + hi[0]) / 2) * k + cx, (p[1] - lo[1]) * k + y0, (p[2] - (lo[2] + hi[2]) / 2) * k + cz) for p in vs]
        skin = [((head_bone, 0, 0, 0), (1.0, 0.0, 0.0, 0.0))] * len(vs)
        vs, fs, skin = weld(vs, fs, skin)
        out.append((wid, label, 'hat', '', 0, rig_index[rig], vs, fs, skin, len(fs)))
    # armour: the leather armour's box onto the tunic's torso, the same move for every armour
    torso_vs, _ = read_obj(root / ARMOUR_TORSO)
    alo, ahi = box(torso_vs)
    for variant, rig, files in ARMOUR_FIT:
        names = [n for n, _ in rig_list[rig_index[rig]][1]]
        pts, skins, core = [], [], []
        for f in files:
            g = Gltf(root / FANTASY / f'{f}.gltf')
            gnames = [g.nodes[i]['name'] for i in g.j['skins'][0]['joints']]
            for _, _, p in g.pieces(lambda n: True):
                pos = g.acc(p['attributes']['POSITION'])
                js = g.acc(p['attributes']['JOINTS_0'])
                ws = g.acc(p['attributes']['WEIGHTS_0'])
                for v, j, w in zip(pos, js, ws):
                    if not f.endswith('_Body'):
                        continue
                    pts.append(v)
                    skins.append((tuple(names.index(gnames[int(x)]) for x in j), w))
                    top = gnames[int(j[max(range(4), key=lambda q: w[q])])]
                    if top.startswith('spine') or top.startswith('clavicle'):
                        core.append(v)
        tlo, thi = box(core)
        mid = [(tlo[i] + thi[i]) / 2 for i in range(3)]
        amid = [(alo[i] + ahi[i]) / 2 for i in range(3)]
        ks = [(thi[i] - tlo[i]) / (ahi[i] - alo[i]) * ARMOUR_ROOM[i] for i in range(3)]
        for wid, label, path in ARMOUR:
            vs, fs = read_obj(root / path)
            vs = [tuple((p[i] - amid[i]) * ks[i] + mid[i] + ARMOUR_SHIFT[i] * (thi[i] - tlo[i]) for i in range(3)) for p in vs]
            # each point skinned as the tunic's body is around it (its nearest few points, nearer
            # counting more): spread so the plates bend gently, and from the body only, not its
            # sleeves (a spike at the side must not go with the arm)
            skin = []
            for v in vs:
                near = sorted(range(len(pts)), key=lambda i: (pts[i][0] - v[0]) ** 2 + (pts[i][1] - v[1]) ** 2 + (pts[i][2] - v[2]) ** 2)[:ARMOUR_SPREAD]
                acc = {}
                for i in near:
                    d = math.dist(pts[i], v) + 0.01
                    for j, w in zip(*skins[i]):
                        acc[j] = acc.get(j, 0.0) + w / d
                top = sorted(acc.items(), key=lambda x: -x[1])[:4]
                top += [(0, 0.0)] * (4 - len(top))
                total = sum(w for _, w in top)
                skin.append((tuple(j for j, _ in top), tuple(w / total for _, w in top)))
            vs, fs, skin = weld(vs, fs, skin)
            out.append((wid, label, 'coat', variant, 0, rig_index[rig], vs, fs, skin, len(fs)))
    return out


# how a crown sits: its width against the head's, how far down from the top of the head its band's
# foot is (of the head box's height), how far back it is set (of its depth)
CROWN_WIDTH = 1.05
CROWN_DOWN = 0.3
CROWN_BACK = 0.0
# an armour's room over the tunic's torso (x, y, z) and how far it is moved (of the torso's size)
ARMOUR_ROOM = (1.08, 1.0, 1.12)
ARMOUR_SHIFT = (0.0, 0.0, 0.0)
# how many of the tunic's points around each of an armour's its skin is taken from
ARMOUR_SPREAD = 12


def write(root, here):
    rig_list = rigs(root, here)
    rig_index = {r[0]: i for i, r in enumerate(rig_list)}
    blob = bytearray(b'FWEA' + struct.pack('<I', 3))
    blob += struct.pack('<I', len(rig_list))
    for name, joints, head, foot in rig_list:
        blob += s(name) + struct.pack('<H', len(joints))
        for n, p in joints:
            blob += s(n) + struct.pack('<3f', *p)
        blob += struct.pack('<6f', *head[0], *head[1]) + struct.pack('<6f', *foot[0], *foot[1])
    items = []
    for wid, label, slot, variants in WORN:
        for variant, sources in variants.items():
            vs, fs, skin, tags = [], [], [], []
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
                    tri = [tuple(i[0] + base for i in tri) for tri in zip(*[iter(g.acc(p['indices']))] * 3)]
                    fs += tri
                    tags += [1 if is_skin(mat) else 0] * len(tri)
            if not vs:
                raise SystemExit(f'{wid} {variant}: nothing found')
            vs, fs, skin, split = weld(vs, fs, skin, tags)
            kind = 2 if slot in ('top', 'legs', 'feet') else 0
            items.append((wid, label, slot, variant, kind, rig_index[rig], vs, fs, skin, split))
    items += worn_props(root, rig_list, rig_index)
    for variant, folder, chars, rig in (('m', MEN, MEN_CHARACTERS, 'modular_men'), ('f', WOMEN, WOMEN_CHARACTERS, 'modular_women')):
        canon = [n for n, _ in rig_list[rig_index[rig]][1]]
        for file, label in chars:
            g = Gltf(root / folder / f'{file}.gltf')
            names = [g.nodes[i]['name'] for i in g.j['skins'][0]['joints']]
            remap = [canon.index(n) for n in names]
            for slot, piece in PIECES:
                vs, fs, skin, tags = [], [], [], []
                for _, mat, p in g.pieces(ends(*piece.split('|'))):
                    base = len(vs)
                    vs += g.acc(p['attributes']['POSITION'])
                    js = g.acc(p['attributes']['JOINTS_0'])
                    ws = g.acc(p['attributes']['WEIGHTS_0'])
                    skin += [(tuple(remap[int(x)] for x in j), w) for j, w in zip(js, ws)]
                    tri = [tuple(i[0] + base for i in tri) for tri in zip(*[iter(g.acc(p['indices']))] * 3)]
                    fs += tri
                    tags += [1 if is_skin(mat) else 0] * len(tri)
                if not vs:
                    raise SystemExit(f'{file}: no {piece}')
                vs, fs, skin, split = weld(vs, fs, skin, tags)
                items.append((file.lower(), label, slot, variant, 2, rig_index[rig], vs, fs, skin, split))
    for wid, label, path, up, fwd, grip, length in HELD:
        vs, fs = read_obj(root / path)
        x, y, z = frame(axis(up), axis(fwd))
        lo, hi = box(vs)
        k = length / max(h - l for l, h in zip(lo, hi))
        vs, fs, _ = weld(to_frame(vs, grip, (x, y, z), k), fs)
        items.append((wid, label, 'hand', '', 1, None, vs, fs, None, len(fs)))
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
        items.append((wid, label, 'hip', '', 1, None, local, fs, None, len(fs)))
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
        items.append((wid, label, 'back', '', 1, None, local, fs, None, len(fs)))
    blob += struct.pack('<I', len(items))
    for wid, label, slot, variant, kind, rig, vs, fs, skin, split in items:
        blob += s(wid) + s(label) + s(slot) + s(variant) + struct.pack('<B', kind)
        if kind != 1:
            blob += struct.pack('<H', rig)
        blob += pack_mesh(vs, fs)
        if kind != 1:
            blob += pack_skin(skin)
        if kind == 2:
            blob += struct.pack('<I', split)
    (here / 'wear.bin').write_bytes(bytes(blob))
    print('wear.bin', len(blob), 'bytes,', len(items), 'items')


# --- the modular bodies ----------------------------------------------------------------------------

def mat_mul(a, b):
    """Column-major 4x4 product."""
    return [sum(a[r + 4 * k] * b[k + 4 * c] for k in range(4)) for c in range(4) for r in range(4)]


def mat_inv(m):
    a = [[m[r + 4 * c] for c in range(4)] + [1.0 if r == k else 0.0 for k in range(4)] for r in range(4)]
    for c in range(4):
        p = max(range(c, 4), key=lambda r: abs(a[r][c]))
        a[c], a[p] = a[p], a[c]
        d = a[c][c]
        a[c] = [x / d for x in a[c]]
        for r in range(4):
            if r != c:
                f = a[r][c]
                a[r] = [x - f * y for x, y in zip(a[r], a[c])]
    return [a[r][4 + c] for c in range(4) for r in range(4)]


def trs(m):
    """Translation, rotation (x, y, z, w) and scale of a column-major matrix without shear."""
    t = [m[12], m[13], m[14]]
    cols = [m[0:3], m[4:7], m[8:11]]
    sc = [math.sqrt(sum(x * x for x in c)) for c in cols]
    r = [[cols[c][k] / sc[c] for c in range(3)] for k in range(3)]   # r[row][col]
    tr = r[0][0] + r[1][1] + r[2][2]
    if tr > 0:
        q = math.sqrt(tr + 1.0) * 2
        x, y, z, w = (r[2][1] - r[1][2]) / q, (r[0][2] - r[2][0]) / q, (r[1][0] - r[0][1]) / q, 0.25 * q
    elif r[0][0] > r[1][1] and r[0][0] > r[2][2]:
        q = math.sqrt(1.0 + r[0][0] - r[1][1] - r[2][2]) * 2
        x, y, z, w = 0.25 * q, (r[0][1] + r[1][0]) / q, (r[0][2] + r[2][0]) / q, (r[2][1] - r[1][2]) / q
    elif r[1][1] > r[2][2]:
        q = math.sqrt(1.0 + r[1][1] - r[0][0] - r[2][2]) * 2
        x, y, z, w = (r[0][1] + r[1][0]) / q, 0.25 * q, (r[1][2] + r[2][1]) / q, (r[0][2] - r[2][0]) / q
    else:
        q = math.sqrt(1.0 + r[2][2] - r[0][0] - r[1][1]) * 2
        x, y, z, w = (r[0][2] + r[2][0]) / q, (r[1][2] + r[2][1]) / q, 0.25 * q, (r[1][0] - r[0][1]) / q
    return t, [x, y, z, w], sc


def modular_body(path, dst):
    """A modular character as a figure body: its head, body, legs and feet as one skinned mesh,
    its skeleton's joints set to their bind pose (the files hold an animation's first frame)."""
    g = Gltf(path)
    skin = g.j['skins'][0]
    ibm = g.acc(skin['inverseBindMatrices'])
    bind = {j: mat_inv(list(m)) for j, m in zip(skin['joints'], ibm)}
    parent = {}
    for i, n in enumerate(g.nodes):
        for c in n.get('children', []):
            parent[c] = i
    pos, jnt, wgt, idx = [], [], [], []
    for _, _, p in g.pieces(ends('_Head', '_Body', '_Legs', '_Pants', '_Feet')):
        base = len(pos)
        pos += g.acc(p['attributes']['POSITION'])
        jnt += g.acc(p['attributes']['JOINTS_0'])
        wgt += g.acc(p['attributes']['WEIGHTS_0'])
        idx += [i[0] + base for i in g.acc(p['indices'])]
    keep = ('name', 'children')
    nodes = [{k: n[k] for k in keep if k in n} for n in g.nodes]
    for i, n in enumerate(g.nodes):
        if i in bind:
            p = parent.get(i)
            local = mat_mul(mat_inv(bind[p]), bind[i]) if p in bind else bind[i]
            t, r, sc = trs(local)
            nodes[i].update(translation=t, rotation=r, scale=sc)
        else:
            for k in ('translation', 'rotation', 'scale', 'matrix'):
                if k in n:
                    nodes[i][k] = n[k]
    body = next(i for i, n in enumerate(g.nodes) if 'mesh' in n and 'skin' in n and any(n['name'].endswith(e) for e in ('_Body',)))
    out = bytearray()
    views, accessors = [], []

    def put(data, ct, typ, count, extra=None):
        while len(out) % 4:
            out.append(0)
        views.append({'buffer': 0, 'byteOffset': len(out), 'byteLength': len(data)})
        out.extend(data)
        accessors.append({'bufferView': len(views) - 1, 'componentType': ct, 'count': count, 'type': typ, **(extra or {})})
        return len(accessors) - 1

    lo, hi = box(pos)
    attrs = {
        'POSITION': put(b''.join(struct.pack('<3f', *p) for p in pos), 5126, 'VEC3', len(pos), {'min': lo, 'max': hi}),
        'JOINTS_0': put(b''.join(struct.pack('<4H', *map(int, t)) for t in jnt), 5123, 'VEC4', len(jnt)),
        'WEIGHTS_0': put(b''.join(struct.pack('<4f', *t) for t in wgt), 5126, 'VEC4', len(wgt)),
    }
    indices = put(b''.join(struct.pack('<I', i) for i in idx), 5125, 'SCALAR', len(idx))
    skin2 = {'joints': skin['joints'], 'inverseBindMatrices': put(b''.join(struct.pack('<16f', *m) for m in ibm), 5126, 'MAT4', len(ibm))}
    nodes[body].update(mesh=0, skin=0)
    doc = {
        'asset': {'version': '2.0', 'generator': '3DTools figures/assets/extract_wear.py',
                  'copyright': 'Quaternius (CC0 1.0) - Ultimate Modular Men / Women'},
        'scene': 0, 'scenes': g.j['scenes'], 'nodes': nodes,
        'meshes': [{'name': 'body', 'primitives': [{'attributes': attrs, 'indices': indices}]}],
        'skins': [skin2], 'accessors': accessors, 'bufferViews': views, 'buffers': [{'byteLength': len(out)}],
    }
    text = json.dumps(doc, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    out += b'\0' * (-len(out) % 4)
    total = 12 + 8 + len(text) + 8 + len(out)
    Path(dst).write_bytes(struct.pack('<III', 0x46546C67, 2, total) + struct.pack('<II', len(text), 0x4E4F534A) + text
                          + struct.pack('<II', len(out), 0x004E4942) + bytes(out))
    print(Path(dst).name, Path(dst).stat().st_size)


if __name__ == '__main__':
    write(Path(sys.argv[1]), Path(__file__).parent)
    for name, folder, file in MODULAR_BODIES:
        modular_body(Path(sys.argv[1]) / folder / f'{file}.gltf', Path(__file__).parent / f'{name}.glb')
