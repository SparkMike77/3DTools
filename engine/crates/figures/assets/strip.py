"""Make the figure bodies in this folder from Quaternius's models (CC0), as the CoD Character
Generator packs them: the skinned body mesh only (positions, joints, weights, triangles), its
skin and the node tree. Textures, materials, normals, UVs and the eyes and eyebrows are dropped.

    python strip.py <folder with body_male.glb, body_female.glb, body_mannequin.glb>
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


def strip(src, dst):
    j, bin_ = read(src)
    # the body: the skinned mesh with the most vertices
    skinned = [n for n in j['nodes'] if 'mesh' in n and 'skin' in n]
    body = max(skinned, key=lambda n: j['accessors'][j['meshes'][n['mesh']]['primitives'][0]['attributes']['POSITION']]['count'])
    prim = j['meshes'][body['mesh']]['primitives'][0]
    out = bytearray()
    views, accessors = [], []

    def copy(i):
        a = j['accessors'][i]
        v = j['bufferViews'][a['bufferView']]
        size = struct.calcsize(CT[a['componentType']]) * NC[a['type']]
        stride = v.get('byteStride', size)
        start = v.get('byteOffset', 0) + a.get('byteOffset', 0)
        data = b''.join(bin_[start + k * stride:start + k * stride + size] for k in range(a['count']))
        while len(out) % 4:
            out.append(0)
        views.append({'buffer': 0, 'byteOffset': len(out), 'byteLength': len(data)})
        out.extend(data)
        a2 = {k: a[k] for k in ('componentType', 'count', 'type', 'normalized', 'min', 'max') if k in a}
        a2['bufferView'] = len(views) - 1
        accessors.append(a2)
        return len(accessors) - 1

    attrs = {k: copy(prim['attributes'][k]) for k in ('POSITION', 'JOINTS_0', 'WEIGHTS_0')}
    indices = copy(prim['indices'])
    skin = j['skins'][body['skin']]
    skin2 = {'joints': skin['joints'], 'inverseBindMatrices': copy(skin['inverseBindMatrices'])}
    if 'skeleton' in skin:
        skin2['skeleton'] = skin['skeleton']
    keep = ('name', 'children', 'translation', 'rotation', 'scale', 'matrix')
    nodes = [{k: n[k] for k in keep if k in n} for n in j['nodes']]
    nodes[j['nodes'].index(body)].update(mesh=0, skin=0)
    doc = {
        'asset': {'version': '2.0', 'generator': '3DTools figures/assets/strip.py',
                  'copyright': 'Quaternius (CC0 1.0) - Universal Base Characters / Universal Animation Library'},
        'scene': 0, 'scenes': j['scenes'], 'nodes': nodes,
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
    here = Path(__file__).parent
    for name in ('body_male', 'body_female', 'body_mannequin'):
        strip(Path(sys.argv[1]) / f'{name}.glb', here / f'{name}.glb')
        print(name, (here / f'{name}.glb').stat().st_size)
