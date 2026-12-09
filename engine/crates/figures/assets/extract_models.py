"""Make models.bin in this folder: creatures, mechs and machines for the Models menu (not human
figures: each has its own skeleton and its own animations), from Quaternius's CC0 packs (all
public domain: see LICENSE.txt):

    python extract_models.py <folder holding the packs as downloaded and unzipped>

Read from it: "Animated Mech Pack - March 2021-2026", "Cyberpunk Game Kit - Quaternius-2026",
"Modular SciFi MegaKit[Standard]" and "Sci-Fi Essentials Kit[Standard]" (their glTF files).

Each model: its meshes (skinned, or rigid on a node of its own), its node tree at rest, and each
of its animations sampled at every 5 % of its length (21 samples), as the local move of every
node the animation moves. A rigid mesh is skinned wholly to its node. Materials give the parts'
colours (their base colour; a textured one's is its factor, often white). Normals, UVs and
textures are dropped; vertices are welded (same position and skin) and quantized to 16 bits over
the model's box.

models.bin, little-endian, strings as u8 length + UTF-8:
    b"FMOD", u32 version (1)
    u32 models, each:
        str id, str label, str group
        u16 nodes N, each: i16 parent (-1 a root), 3 x f32 translation, 4 x f32 rotation
            (x, y, z, w), 3 x f32 scale
        u16 bones B, each: u16 node, 16 x f32 inverse bind matrix (column-major)
        u8 materials M, each: str name, u32 colour (0xRRGGBB)
        u32 vertices V, 3 x f32 min, 3 x f32 max, V x 3 x u16 position (bind pose),
            V x (4 x u8 bone, 4 x u8 weight x 255)
        u32 triangles T, T x 3 x u32 corner, T x u8 material
        u16 clips, each: str name, u16 moved nodes A, each (u16 node, u8 what: 1 translation,
            2 rotation, 4 scale), then 21 samples, each for every moved node in turn: what it
            moves of 3 x f32 translation, 4 x i16 rotation x 32767, 3 x f32 scale
"""
import math, struct, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from extract_wear import Gltf, s  # noqa: E402

MECHS = 'Animated Mech Pack - March 2021-2026/Animated Mech Pack - March 2021/Flat Colors/glTF'
CYBER = 'Cyberpunk Game Kit - Quaternius-2026/Cyberpunk Game Kit - Quaternius'
MEGA = 'Modular SciFi MegaKit[Standard]/glTF/Aliens'
ESSENTIALS = 'Sci-Fi Essentials Kit[Standard]/glTF'

# (id, label, group, file)
MODELS = [
    ('mech_george', 'George', 'Mechs', f'{MECHS}/George.gltf'),
    ('mech_leela', 'Leela', 'Mechs', f'{MECHS}/Leela.gltf'),
    ('mech_mike', 'Mike', 'Mechs', f'{MECHS}/Mike.gltf'),
    ('mech_stan', 'Stan', 'Mechs', f'{MECHS}/Stan.gltf'),
    ('cyber_runner', 'Runner', 'Cyberpunk', f'{CYBER}/Character/Character.gltf'),
    ('cyber_walker', 'Two-legged drone', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_2Legs.gltf'),
    ('cyber_walker_gun', 'Two-legged drone, gun', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_2Legs_Gun.gltf'),
    ('cyber_flyer', 'Flying drone', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_Flying.gltf'),
    ('cyber_flyer_gun', 'Flying drone, gun', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_Flying_Gun.gltf'),
    ('cyber_large', 'Heavy drone', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_Large.gltf'),
    ('cyber_large_gun', 'Heavy drone, gun', 'Cyberpunk', f'{CYBER}/Enemies/Enemy_Large_Gun.gltf'),
    ('turret_gun', 'Turret, gun', 'Cyberpunk', f'{CYBER}/Enemies/Turret_Gun.gltf'),
    ('turret_double', 'Turret, double gun', 'Cyberpunk', f'{CYBER}/Enemies/Turret_GunDouble.gltf'),
    ('turret_cannon', 'Turret, cannon', 'Cyberpunk', f'{CYBER}/Enemies/Turret_Cannon.gltf'),
    ('alien_cyclop', 'Cyclops', 'Aliens', f'{MEGA}/Alien_Cyclop.gltf'),
    ('alien_oculichrysalis', 'Oculichrysalis', 'Aliens', f'{MEGA}/Alien_Oculichrysalis.gltf'),
    ('alien_scolitex', 'Scolitex', 'Aliens', f'{MEGA}/Alien_Scolitex.gltf'),
    ('scifi_eye_drone', 'Eye drone', 'Sci-fi', f'{ESSENTIALS}/Enemy_EyeDrone.gltf'),
    ('scifi_quadshell', 'Quadshell', 'Sci-fi', f'{ESSENTIALS}/Enemy_QuadShell.gltf'),
    ('scifi_trilobite', 'Trilobite', 'Sci-fi', f'{ESSENTIALS}/Enemy_Trilobite.gltf'),
]

SAMPLES = 21


# --- matrices (column-major 4 x 4), quaternions (x, y, z, w) ---------------------------------------

def compose(t, r, sc):
    x, y, z, w = r
    m = [1 - 2 * (y * y + z * z), 2 * (x * y + z * w), 2 * (x * z - y * w), 0,
         2 * (x * y - z * w), 1 - 2 * (x * x + z * z), 2 * (y * z + x * w), 0,
         2 * (x * z + y * w), 2 * (y * z - x * w), 1 - 2 * (x * x + y * y), 0,
         t[0], t[1], t[2], 1]
    for c in range(3):
        for k in range(3):
            m[4 * c + k] *= sc[c]
    return m


def mat_mul(a, b):
    return [sum(a[r + 4 * k] * b[k + 4 * c] for k in range(4)) for c in range(4) for r in range(4)]


def point(m, p):
    return tuple(m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r] for r in range(3))


def slerp(a, b, u):
    d = sum(x * y for x, y in zip(a, b))
    if d < 0:
        b, d = [-x for x in b], -d
    if d > 0.9995:
        q = [x + (y - x) * u for x, y in zip(a, b)]
    else:
        th = math.acos(d)
        k0, k1 = math.sin((1 - u) * th) / math.sin(th), math.sin(u * th) / math.sin(th)
        q = [k0 * x + k1 * y for x, y in zip(a, b)]
    n = math.sqrt(sum(x * x for x in q)) or 1.0
    return [x / n for x in q]


def local(n):
    """A node's rest move: translation, rotation, scale."""
    if 'matrix' in n:
        raise SystemExit(f"node {n.get('name')}: a matrix, not translation / rotation / scale")
    return list(n.get('translation', [0, 0, 0])), list(n.get('rotation', [0, 0, 0, 1])), list(n.get('scale', [1, 1, 1]))


def sample(times, values, kind, interp, t):
    """A channel's value at time t."""
    if t <= times[0]:
        return list(values[0])
    if t >= times[-1]:
        return list(values[-1])
    i = max(k for k in range(len(times)) if times[k] <= t)
    if interp == 'STEP':
        return list(values[i])
    u = (t - times[i]) / max(times[i + 1] - times[i], 1e-9)
    if kind == 'rotation':
        return slerp(values[i], values[i + 1], u)
    return [x + (y - x) * u for x, y in zip(values[i], values[i + 1])]


def colour(g, prim):
    if 'material' not in prim:
        return 'Default', 0xb4b4b4
    m = g.j['materials'][prim['material']]
    f = m.get('pbrMetallicRoughness', {}).get('baseColorFactor', [0.7, 0.7, 0.7, 1])
    # linear to sRGB
    c = [round(255 * (1.055 * max(x, 0) ** (1 / 2.4) - 0.055 if x > 0.0031308 else 12.92 * x)) for x in f[:3]]
    c = [min(max(x, 0), 255) for x in c]
    return m.get('name', 'Material'), (c[0] << 16) | (c[1] << 8) | c[2]


def model(path):
    g = Gltf(path)
    nodes = g.nodes
    parent = [-1] * len(nodes)
    for i, n in enumerate(nodes):
        for c in n.get('children', []):
            parent[c] = i
    rest = [local(n) for n in nodes]
    world = [None] * len(nodes)

    def world_of(i):
        if world[i] is None:
            m = compose(*rest[i])
            world[i] = m if parent[i] < 0 else mat_mul(world_of(parent[i]), m)
        return world[i]

    bones, bone_of = [], {}

    def bone(node, ibm):
        key = (node, tuple(round(x, 9) for x in ibm))
        if key not in bone_of:
            bone_of[key] = len(bones)
            bones.append((node, ibm))
        return bone_of[key]

    mats, mat_of = [], {}
    pos, skin, tris, tmat = [], [], [], []
    for ni, n in enumerate(nodes):
        if 'mesh' not in n:
            continue
        sk = g.j['skins'][n['skin']] if 'skin' in n else None
        if sk is not None:
            ibms = g.acc(sk['inverseBindMatrices'])
            joint_bones = [bone(j, list(m)) for j, m in zip(sk['joints'], ibms)]
        else:
            # rigid on its node: in the rest pose's world, skinned to the node with the inverse of that
            w = world_of(ni)
            joint_bones = None
            inv = invert(w)
            rigid = bone(ni, inv)
        for p in g.j['meshes'][n['mesh']]['primitives']:
            if p.get('mode', 4) != 4:
                continue
            name, rgb = colour(g, p)
            if name not in mat_of:
                mat_of[name] = len(mats)
                mats.append((name, rgb))
            base = len(pos)
            vs = g.acc(p['attributes']['POSITION'])
            if sk is not None:
                js = g.acc(p['attributes']['JOINTS_0'])
                ws = g.acc(p['attributes']['WEIGHTS_0'])
                pos += [tuple(v) for v in vs]
                skin += [(tuple(joint_bones[int(x)] for x in j), tuple(w)) for j, w in zip(js, ws)]
            else:
                pos += [point(world_of(ni), v) for v in vs]
                skin += [((rigid, 0, 0, 0), (1.0, 0.0, 0.0, 0.0))] * len(vs)
            idx = [i[0] for i in g.acc(p['indices'])] if 'indices' in p else list(range(len(vs)))
            for k in range(0, len(idx) - 2, 3):
                tris.append((idx[k] + base, idx[k + 1] + base, idx[k + 2] + base))
                tmat.append(mat_of[name])
    if len(bones) > 255:
        raise SystemExit(f'{path}: {len(bones)} bones')
    pos, skin, tris, tmat = weld(pos, skin, tris, tmat)
    clips = []
    for a in g.j.get('animations', []):
        chans = {}
        end = 0.0
        for c in a['channels']:
            tgt = c['target']
            if tgt.get('path') not in ('translation', 'rotation', 'scale') or 'node' not in tgt:
                continue
            smp = a['samplers'][c['sampler']]
            times = [x[0] for x in g.acc(smp['input'])]
            values = g.acc(smp['output'])
            interp = smp.get('interpolation', 'LINEAR')
            if interp == 'CUBICSPLINE':
                values = values[1::3]
                interp = 'LINEAR'
            chans.setdefault(tgt['node'], {})[tgt['path']] = (times, values, interp)
            end = max(end, times[-1])
        start = min(min(ch[0][0] for ch in d.values()) for d in chans.values()) if chans else 0.0
        moved = sorted(chans)
        frames = []
        for k in range(SAMPLES):
            t = start + (end - start) * k / (SAMPLES - 1)
            frame = []
            for node in moved:
                d = chans[node]
                frame.append({kind: sample(*d[kind][:2], kind, d[kind][2], t) for kind in d})
            frames.append(frame)
        clips.append((a.get('name', 'Animation'), [(node, sum(b for kind, b in (('translation', 1), ('rotation', 2), ('scale', 4)) if kind in chans[node])) for node in moved], frames))
    return nodes, parent, rest, bones, mats, pos, skin, tris, tmat, clips


def invert(m):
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


def weld(pos, skin, tris, tmat):
    key, remap, out_p, out_s = {}, [], [], []
    for p, sk in zip(pos, skin):
        js, ws = sk
        pairs = sorted(((w, j) for j, w in zip(js, ws) if w > 0), reverse=True)[:4]
        total = sum(w for w, _ in pairs) or 1.0
        q = [round(w / total * 255) for w, _ in pairs] + [0] * (4 - len(pairs))
        if pairs:
            q[0] += 255 - sum(q)
        jj = [j for _, j in pairs] + [0] * (4 - len(pairs))
        k = (tuple(round(c, 6) for c in p), tuple(jj), tuple(q))
        if k not in key:
            key[k] = len(out_p)
            out_p.append(p)
            out_s.append((jj, q))
        remap.append(key[k])
    out_t, out_m = [], []
    for t, m in zip(tris, tmat):
        a, b, c = (remap[i] for i in t)
        if a != b and b != c and a != c:
            out_t.append((a, b, c))
            out_m.append(m)
    return out_p, out_s, out_t, out_m


def write(root, here):
    blob = bytearray(b'FMOD' + struct.pack('<I', 1) + struct.pack('<I', len(MODELS)))
    for mid, label, group, path in MODELS:
        nodes, parent, rest, bones, mats, pos, skin, tris, tmat, clips = model(root / path)
        blob += s(mid) + s(label) + s(group)
        blob += struct.pack('<H', len(nodes))
        for p, (t, r, sc) in zip(parent, rest):
            blob += struct.pack('<h3f4f3f', p, *t, *r, *sc)
        blob += struct.pack('<H', len(bones))
        for node, ibm in bones:
            blob += struct.pack('<H16f', node, *ibm)
        blob += struct.pack('<B', len(mats))
        for name, rgb in mats:
            blob += s(name[:200]) + struct.pack('<I', rgb)
        lo = [min(p[k] for p in pos) for k in range(3)]
        hi = [max(p[k] for p in pos) for k in range(3)]
        span = [max(h - l, 1e-9) for l, h in zip(lo, hi)]
        blob += struct.pack('<I6f', len(pos), *lo, *hi)
        blob += b''.join(struct.pack('<3H', *(round((p[k] - lo[k]) / span[k] * 65535) for k in range(3))) for p in pos)
        blob += b''.join(struct.pack('<4B4B', *js, *ws) for js, ws in skin)
        blob += struct.pack('<I', len(tris)) + b''.join(struct.pack('<3I', *t) for t in tris) + bytes(tmat)
        blob += struct.pack('<H', len(clips))
        for name, moved, frames in clips:
            blob += s(name) + struct.pack('<H', len(moved))
            for node, what in moved:
                blob += struct.pack('<HB', node, what)
            for frame in frames:
                for (node, what), v in zip(moved, frame):
                    if what & 1:
                        blob += struct.pack('<3f', *v['translation'])
                    if what & 2:
                        q = v['rotation']
                        n = math.sqrt(sum(x * x for x in q)) or 1.0
                        blob += struct.pack('<4h', *(round(x / n * 32767) for x in q))
                    if what & 4:
                        blob += struct.pack('<3f', *v['scale'])
        print(f'{mid}: {len(pos)} vertices, {len(tris)} triangles, {len(bones)} bones, {len(mats)} materials, {len(clips)} clips')
    (here / 'models.bin').write_bytes(bytes(blob))
    print('models.bin', len(blob), 'bytes')


if __name__ == '__main__':
    write(Path(sys.argv[1]), Path(__file__).parent)
