# 3DTools engine (Rust)

Everything 3DTools computes, and the editor program itself. The whole application is compiled:
it began as a Python package and was ported crate by crate, each checked bit for bit against the
Python output before that was removed.

## Crates

- **`exact`**: exact numbers and predicates: dyadic rationals, homogeneous constructed points
  (edge x plane, three planes), adaptive / exact `orient3d`.
- **`arrange`**: mesh arrangements, implemented from the published method (Zhou, Grinspun, Zorin,
  Jacobson, "Mesh Arrangements for Solid Geometry", SIGGRAPH 2016): every intersection point
  identified by what made it, a constrained triangulation per face, cells labelled by winding
  number. One piece for booleans, merging overlaps and fixing self-crossing shells. Coplanar
  overlaps: every face through a point counts in its winding numbers, and one face per overlap
  gives the surface.
- **`check`**: the exact health check (crossing vs touching, numerically flat slivers ignored).
- **`repair`**: welding, duplicates, non-manifold edges and vertices, orientation, hole filling,
  debris, needles, then the merge of overlapping shells on `arrange`.
- **`simplify`**: quadric error metric edge collapse.
- **`planecut`**: cutting a solid along a plane, both halves closed.
- **`inspect`**: measuring: least-squares plane / sphere / cylinder / cone / circle fits with form
  error, region growing from a picked face, whole-mesh segmentation and snapping onto the fitted
  surfaces (meeting lines and corners solved exactly), flat regions re-triangulated from their
  outlines, deviation between meshes (pseudo-normal signs), wall thickness, plane sections read as
  lines / arcs / circles, mirror symmetry, and tracing pictures (DPI from PNG pHYs / JPEG JFIF /
  EXIF, sheet squaring by a projective map, Otsu threshold, marching squares).
- **`flat`**: 2D shapes on a 1 nm integer grid: fill rules, booleans and round offsets
  (i_overlay's 64-bit engine, OGC-valid output so shapes touching at a point stay separate), and
  face triangulation (earcutr).
- **`forms`**: primitives, extrusions, lofts, sweeps, revolving, layer stacks, height fields,
  gears and threads.
- **`texture`**, **`headscan`**, **`makers`**, **`fonts`**, **`pictures`**, **`svgfile`**,
  **`meshio`** (STL / 3MF / OBJ), **`spatial`** (k-d tree, graphs, convex hulls, the harmonic
  fill), **`fixedhash`** (hash maps with a fixed seed, so every run gives the same result).
- **`stepfile`**: STEP files (ISO 10303-21): the B-rep solids decoded and meshed watertight
  from their exact surfaces, assemblies and units applied. Began as stepmesh 0.1.0 (MIT, its
  notice in `LICENSE-MIT`); 3DTools replaced its spade dependency with its own constrained
  Delaunay triangulation (`src/mesh/cdt.rs`, on `robust` only), lets edges lie up to 0.05 mm
  off their faces (real files do: `gap_tolerance`), reads tessellated solids, and reports progress.
- **`figures`**: human figures for miniatures: a small glTF binary reader, Quaternius's CC0 rigged
  bodies (`assets/`, packed by `assets/strip.py`), reshaped per vertex about their bones (weight,
  muscle) and posed by their skeleton (linear blend skinning): standing, or a moment of any of the
  Universal Animation Library 1 and 2's animations (`assets/poses.bin`, made by
  `assets/extract_poses.py`), scaled so it stands at a height; and what they wear and carry
  (`assets/wear.bin`, made by `assets/extract_wear.py` from Quaternius's CC0 outfit, character and
  prop packs; it also writes the two modular characters' bodies): the modular characters' pieces
  (head, top, legs, feet) that make their bodies, and items worn over a body (belts, a pack), retargeted from their own skeletons by
  joint name and posed with the body (`wear.rs`, `dress.rs`; poses carried onto the modular rig joint
  by joint), props on the hands, hips and back, a cape, wings, a belt; and another head in place of
  the body's (a modular man's or a scan). Hats built up round the head's own outline as closed solids (`hats.rs`: crown, helms, ball cap, fedora, top hat, a peaked hood; the plain hood is grown). Shields and blades made as closed solids (`shields.rs`, `blades.rs`); the body's hands replaced by made ones in two poses, fist or open, and plate gauntlets over them (`hands.rs`). Clothes, hair and beards grown from the body itself (`grown.rs`):
  the part of the body a garment covers cut out and stood off it as a closed shell, skirts, tails,
  long hair and beards hung on the posed figure. `examples/look.rs` renders one. And the Models menu's
  models (`models.rs`, `assets/models.bin` made by `assets/extract_models.py`): mechs, drones,
  aliens and creatures with their own skeletons and animations, posed and split by colour.
- **`sidecar`**: the engine process: the editor's commands as JSON lines on stdin / stdout, the
  meshes it works on held there, and a memory limit (a Windows job object). Its `tests/` drive it
  the way the editor does. Also a program of its own, `tools3d-sidecar`.
- **`editor`**: `3DTools.exe`, the Tauri window showing `../editor/renderer`, which runs itself
  with `--engine` as its engine process.

## Clean-room rule

Implement from papers and our own reasoning only. Never read the source of libigl, CGAL,
Manifold or ScanRuler (libigl's `copyleft.cgal`, CGAL and ScanRuler are GPL / AGPL). They may be
used locally as black-box test oracles. Permissively licensed crates (MIT / Apache) are fine as
dependencies.

## Build

```
cargo build --release -p editor   # from engine/: target/release/3DTools.exe
cargo test --release
```

Needs Rust (rustup, MSVC toolchain).
