"""Make a figure body in this folder from one of Quaternius's models (CC0): the skinned body mesh
only (positions, joints, weights, triangles; every primitive of it merged into one), its skin and
the node tree. Textures, materials, normals, UVs and the eyes and eyebrows are dropped.

    python strip.py <source .glb> <name>

The sources: body_male.glb, body_female.glb and body_mannequin.glb as the CoD Character Generator
packs them (Universal Base Characters, Universal Animation Library), and Mannequin_F.glb of the
Universal Animation Library 2 (written as body_mannequin_female.glb).
"""
import json, struct, sys
from pathlib import Path

NC = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4, 'MAT4': 16}
CT = {5120: 'b', 5121: 'B', 5122: 'h', 5123: 'H', 5125: 'I', 5126: 'f'}


def read(path):
    b = Path(path).read_bytes()
    n = struct.unpack_from('<I', b, 12)[0]
    j = json.loads(b[20:20 + n])
    m = struct.unpack_from('<I', b, 20 + n)[0]
    return j, b[28 + n:28 + n + m]


def values(j, bin_, i):
    """Accessor i as a list of tuples (normalized integers left as they are: weights are rescaled)."""
    a = j['accessors'][i]
    v = j['bufferViews'][a['bufferView']]
    f = CT[a['componentType']]
    n = NC[a['type']]
    size = struct.calcsize(f) * n
    stride = v.get('byteStride', size)
    start = v.get('byteOffset', 0) + a.get('byteOffset', 0)
    out = [struct.unpack_from(f'<{n}{f}', bin_, start + k * stride) for k in range(a['count'])]
    if a.get('normalized') and f != 'f':
        top = {'b': 127, 'B': 255, 'h': 32767, 'H': 65535}[f]
        out = [tuple(x / top for x in t) for t in out]
    return out


def strip(src, dst):
    j, bin_ = read(src)
    # the body: the skinned mesh with the most vertices
    skinned = [n for n in j['nodes'] if 'mesh' in n and 'skin' in n]
    count = lambda n: sum(j['accessors'][p['attributes']['POSITION']]['count'] for p in j['meshes'][n['mesh']]['primitives'])
    body = max(skinned, key=count)
    pos, jnt, wgt, idx = [], [], [], []
    for p in j['meshes'][body['mesh']]['primitives']:
        base = len(pos)
        pos += values(j, bin_, p['attributes']['POSITION'])
        jnt += values(j, bin_, p['attributes']['JOINTS_0'])
        wgt += values(j, bin_, p['attributes']['WEIGHTS_0'])
        idx += [i[0] + base for i in values(j, bin_, p['indices'])]
    out = bytearray()
    views, accessors = [], []

    def put(data, ct, typ, count, extra=None):
        while len(out) % 4:
            out.append(0)
        views.append({'buffer': 0, 'byteOffset': len(out), 'byteLength': len(data)})
        out.extend(data)
        a = {'bufferView': len(views) - 1, 'componentType': ct, 'count': count, 'type': typ, **(extra or {})}
        accessors.append(a)
        return len(accessors) - 1

    lo = [min(p[k] for p in pos) for k in range(3)]
    hi = [max(p[k] for p in pos) for k in range(3)]
    attrs = {
        'POSITION': put(b''.join(struct.pack('<3f', *p) for p in pos), 5126, 'VEC3', len(pos), {'min': lo, 'max': hi}),
        'JOINTS_0': put(b''.join(struct.pack('<4H', *map(int, t)) for t in jnt), 5123, 'VEC4', len(jnt)),
        'WEIGHTS_0': put(b''.join(struct.pack('<4f', *t) for t in wgt), 5126, 'VEC4', len(wgt)),
    }
    indices = put(b''.join(struct.pack('<I', i) for i in idx), 5125, 'SCALAR', len(idx))
    skin = j['skins'][body['skin']]
    ibm = values(j, bin_, skin['inverseBindMatrices'])
    skin2 = {'joints': skin['joints'], 'inverseBindMatrices': put(b''.join(struct.pack('<16f', *m) for m in ibm), 5126, 'MAT4', len(ibm))}
    if 'skeleton' in skin:
        skin2['skeleton'] = skin['skeleton']
    keep = ('name', 'children', 'translation', 'rotation', 'scale', 'matrix')
    nodes = [{k: n[k] for k in keep if k in n} for n in j['nodes']]
    nodes[j['nodes'].index(body)].update(mesh=0, skin=0)
    doc = {
        'asset': {'version': '2.0', 'generator': '3DTools figures/assets/strip.py',
                  'copyright': 'Quaternius (CC0 1.0) - Universal Base Characters / Universal Animation Library'},
        'scene': j.get('scene', 0), 'scenes': j['scenes'], 'nodes': nodes,
        'meshes': [{'name': j['meshes'][body['mesh']].get('name', 'body'),
                    'primitives': [{'attributes': attrs, 'indices': indices}]}],
        'skins': [skin2], 'accessors': accessors, 'bufferViews': views,
        'buffers': [{'byteLength': len(out)}],
    }
    text = json.dumps(doc, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    out += b'\0' * (-len(out) % 4)
    total = 12 + 8 + len(text) + 8 + len(out)
    Path(dst).write_bytes(struct.pack('<III', 0x46546C67, 2, total) + struct.pack('<II', len(text), 0x4E4F534A) + text
                          + struct.pack('<II', len(out), 0x004E4942) + bytes(out))


if __name__ == '__main__':
    dst = Path(__file__).parent / f'{sys.argv[2]}.glb'
    strip(sys.argv[1], dst)
    print(dst.name, dst.stat().st_size)
