"""Make poses.bin in this folder: every animation of Quaternius's Universal Animation Library 1 and 2
(CC0), which share the figure bodies' skeleton, sampled at every 5 % of its length.

    python extract_poses.py <UAL1_Standard.glb> <UAL2_Standard.glb>

The files without root motion ("Standard", not "_RM"). Kept per sample: each joint's local rotation
and the pelvis's local position (the other bones keep the body's own lengths).

poses.bin, little-endian:
    b"FPOS", u32 version (1), u32 joints J, J x (u8 length, UTF-8 name),
    3 x f32 the library's rest pelvis position, u32 samples S, u32 clips C,
    C x (u8 length, UTF-8 name, S x (J x 4 x i16 rotation x 32767, 3 x f32 pelvis position))
"""
import json, math, struct, sys
from pathlib import Path

SAMPLES = 21  # 0 %, 5 %, ... 100 %


def read(path):
    b = Path(path).read_bytes()
    n = struct.unpack_from('<I', b, 12)[0]
    j = json.loads(b[20:20 + n])
    return j, b[28 + n:]


def floats(j, b, i):
    a = j['accessors'][i]
    assert a['componentType'] == 5126, 'float data expected'
    v = j['bufferViews'][a['bufferView']]
    w = {'SCALAR': 1, 'VEC3': 3, 'VEC4': 4}[a['type']]
    off = v.get('byteOffset', 0) + a.get('byteOffset', 0)
    stride = v.get('byteStride', w * 4)
    return [struct.unpack_from(f'<{w}f', b, off + k * stride) for k in range(a['count'])]


def slerp(a, b, t):
    d = sum(x * y for x, y in zip(a, b))
    if d < 0:
        b, d = [-x for x in b], -d
    if d > 0.9995:
        r = [x + (y - x) * t for x, y in zip(a, b)]
    else:
        th = math.acos(d)
        s = math.sin(th)
        r = [x * math.sin((1 - t) * th) / s + y * math.sin(t * th) / s for x, y in zip(a, b)]
    n = math.sqrt(sum(x * x for x in r))
    return [x / n for x in r]


def at(times, values, t, rotation):
    if t <= times[0]:
        return list(values[0])
    for k in range(1, len(times)):
        if t <= times[k]:
            f = (t - times[k - 1]) / (times[k] - times[k - 1]) if times[k] > times[k - 1] else 0.0
            a, b = values[k - 1], values[k]
            return slerp(a, b, f) if rotation else [x + (y - x) * f for x, y in zip(a, b)]
    return list(values[-1])


def main(files):
    clips = {}
    joints = rest_pelvis = None
    for f in files:
        j, b = read(f)
        names = [j['nodes'][i]['name'] for i in j['skins'][0]['joints']]
        if joints is None:
            joints = names
            pelvis = j['nodes'][j['skins'][0]['joints'][names.index('pelvis')]]
            rest_pelvis = pelvis.get('translation', [0, 0, 0])
        assert names == joints, f'{f}: another skeleton'
        rest = {j['nodes'][i]['name']: j['nodes'][i].get('rotation', [0, 0, 0, 1]) for i in j['skins'][0]['joints']}
        for a in j['animations']:
            if a['name'] in clips:
                continue  # A_TPose is in both
            tracks = {}
            for ch in a['channels']:
                path = ch['target']['path']
                name = j['nodes'][ch['target']['node']].get('name')
                if path == 'rotation' or (path == 'translation' and name == 'pelvis'):
                    s = a['samplers'][ch['sampler']]
                    assert s.get('interpolation', 'LINEAR') == 'LINEAR'
                    tracks[(name, path)] = ([t[0] for t in floats(j, b, s['input'])], floats(j, b, s['output']))
            t0 = min(v[0][0] for v in tracks.values())
            t1 = max(v[0][-1] for v in tracks.values())
            samples = []
            for k in range(SAMPLES):
                t = t0 + (t1 - t0) * k / (SAMPLES - 1)
                q = [at(*tracks[(n, 'rotation')], t, True) if (n, 'rotation') in tracks else rest[n] for n in joints]
                p = at(*tracks[('pelvis', 'translation')], t, False) if ('pelvis', 'translation') in tracks else rest_pelvis
                samples.append((q, p))
            clips[a['name']] = samples
    out = bytearray(b'FPOS' + struct.pack('<II', 1, len(joints)))
    for n in joints:
        e = n.encode()
        out += struct.pack('<B', len(e)) + e
    out += struct.pack('<3f', *rest_pelvis) + struct.pack('<II', SAMPLES, len(clips))
    for name, samples in clips.items():
        e = name.encode()
        out += struct.pack('<B', len(e)) + e
        for q, p in samples:
            for r in q:
                out += struct.pack('<4h', *(max(-32767, min(32767, round(x * 32767))) for x in r))
            out += struct.pack('<3f', *p)
    dst = Path(__file__).parent / 'poses.bin'
    dst.write_bytes(bytes(out))
    print(len(clips), 'animations,', len(out), 'bytes')


if __name__ == '__main__':
    main(sys.argv[1:])
