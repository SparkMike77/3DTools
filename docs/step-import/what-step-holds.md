# What a STEP file holds

[← STEP import](README.md)

STEP (ISO 10303) is a family of standards. The file format (Part 21, `.step`/`.stp`) is plain text:
a header, then numbered entities such as `#12=CYLINDRICAL_SURFACE('',#13,6.);`. Which entities may
appear is set by the *application protocol* (AP) named in the header:

| AP | Seen from | Holds |
|---|---|---|
| AP203 | older exports, most CAD | exact solids (B-rep), assemblies, names; colours in later editions |
| AP214 | Fusion 360, SolidWorks, many others | AP203 plus colours, layers |
| AP242 ed. 1–3 | Onshape, Creo, NX, CATIA, newer exports | everything above, plus semantic PMI (dimensions, tolerances, datums), triangulated geometry beside or instead of the exact one, and, on paper, construction history |

## "Parametric" in STEP, level by level

| Level | In the standard | In real files | Can 3DTools keep it? |
|---|---|---|---|
| Exact B-rep geometry (surfaces, edges, faces, solids) | yes, every AP | always | **yes**: the core of the plan |
| Assembly tree, part names, placements | yes | nearly always | **yes**: groups, names, positions |
| Colours (per part or per face) | AP214/242 | common | **yes**: part colour (per-face colour later) |
| Units (mm, inch) | yes | always | **yes**: must convert to mm |
| Semantic PMI: dimensions and tolerances tied to faces | AP242 | MBD workflows (aerospace, auto); rare from hobby CAD | later, read-only |
| Pre-made triangles (`TESSELLATED_*`) | AP242 ed. 2+ | sometimes | yes, as a fallback when exact geometry fails |
| Parameters and constraints (ISO 10303-108) | yes | essentially never | **no**: see below |
| Construction history: sketches, extrudes, fillets in order (10303-111, AP242 ed. 3) | yes | essentially never | **no** |

### Why history doesn't come through

The history parts of STEP were defined years ago, and NIST built test translators for them. But
mainstream CAD doesn't write them: every exporter tested writes the finished B-rep, plus PMI at
best. PTC added AP242 edition 3 export to Creo 11.0.4, but its notes don't say it includes
history, and NIST's own edition 3 test files (below) contain none. A part's history is also tied
to the kernel that built it. Fillet and shell results differ between kernels, so even a file with
history couldn't be replayed faithfully by a different one.

If live parametric editing of designs from other CAD programs is the real goal, STEP is the wrong
route. It would need the native format (`.f3d`, `.FCStd`, Onshape's API) and that program's kernel.
That's a different project.

## What the NIST files actually contain

NIST's public "MBE PMI" test set (free to use, from nist.gov) has 17 AP242 files (editions 1, 2
and 3, exported from several commercial CAD systems) and 16 AP203 ones. I counted their entities.

**Parametric and history entities: none.** Searching for `PARAMETER`, `PROCEDURAL`, `HISTORY`,
`CONSTRAINT`, `VARIATIONAL`, `SKETCH`, `EXTRU`, `REVOL`, `SWEPT` and `FEATURE` turned up only PMI
datum features (`DATUM_FEATURE`, 81), `SHAPE_REPRESENTATION_WITH_PARAMETERS` (17; a placement
container, despite the name) and colour styling. That holds even for the edition 3 files.

**Geometry** (all files together, exact B-rep):

| Entity | Count | Meaning |
|---|---|---|
| `ADVANCED_FACE` | 3,843 | faces |
| `CYLINDRICAL_SURFACE` | 2,004 | holes, bosses, round edges |
| `PLANE` | 1,948 | flat faces |
| `CONICAL_SURFACE` | 403 | countersinks, chamfered holes, drafts |
| `TOROIDAL_SURFACE` | 211 | fillets around curves |
| `SPHERICAL_SURFACE` | 159 | ball ends, corner fillets |
| `B_SPLINE_SURFACE_WITH_KNOTS` | 107 | freeform (about 3% of faces) |
| `EDGE_CURVE` | 9,860 | edges: lines, circles, B-spline curves |

So about 97% of faces are *analytic* surfaces: shapes with an exact formula and a few numbers (an
axis and a radius). Tessellating those is the easy part; freeform B-spline faces are the hard part.

**PMI:** 212 `DIMENSIONAL_SIZE`, 199 `PLUS_MINUS_TOLERANCE`, 201 `GEOMETRIC_TOLERANCE` and 693
annotation planes. This is real design intent ("this hole is Ø12 +0.1/-0") attached to specific
faces, and it's the nearest thing to parameters these files have.

**Also present:** 1,248 `COMPLEX_TRIANGULATED_SURFACE_SET`. These AP242 triangle sets are mostly
for drawing the PMI annotations, but a reader can also use them as ready-made meshes.

## What this means for the design

- A STEP part in 3DTools should remember its **exact geometry**, not only the triangles made from it.
- Its editable "parameters" are **found, not read**: a cylindrical face *is* a hole with a diameter,
  even though no file says "hole". That's feature recognition, done on 3DTools' side
  ([plan, phase 3](plan.md#phase-3-recognised-features-holes-first)).
- Files with history or 10303-108 parameters aren't worth building for. If one ever turns up, say
  so in a note when the file opens, then import the shape.
