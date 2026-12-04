# Plan

[← STEP import](README.md)

Each phase is usable on its own; stop after any of them.

## Phase 0: reader shoot-out

A throwaway test program (not in the app) runs **truck-stepio** (GitHub master, pinned) and
**stepmesh** over the NIST files and a few of your own exports. For each file it records: read
OK/failed, solids, faces left unmeshed, watertight or not, time, and triangles. It writes STLs, so
3DTools' own **Check** can judge them.

**Done 2026-12-03/04: [results](shootout.md).** stepmesh wins: 27 of 28 NIST files and 15 of 15
L-ONE (SolidWorks) files read, all watertight. truck-stepio: 0 NIST files read correctly; 6 of the
15 L-ONE parts open. Still to run: an assembly, and Fusion/Onshape exports.

## Phase 0.5: vendor stepmesh

**Done 2026-12-04** (branch `STEP-Import`): `engine/crates/stepfile`, no new dependencies (spade
replaced by our own triangulator, `src/mesh/cdt.rs`, which gives the same results on all 43 test
files), 0.05 mm gap tolerance plus a per-triangle allowance for it, tessellated solids, progress.
148 tests. At 0.02 mm all 43 files read; the L-ONE bases' self-intersections no longer appear.
Not yet: colours.


Copy stepmesh into `engine/crates/stepfile` with its licence notice, then fix:

- edges checked against the file's own tolerance, not the mesh fineness;
- `TESSELLATED_SOLID` read;
- self-intersections where faces nearly touch (the L-ONE bases);
- colours read; progress reported on slow parts.

Add NIST files and a couple of L-ONE-style parts (threads, B-spline shells) to its tests. Offer
the fixes upstream. Size: 2–3 days, mostly the self-intersection fix.

## Phase 1: open STEP files as parts

**Done 2026-12-04**: Open, drag-and-drop and MCP `open_files` take `.step`/`.stp` (0.02 mm
default fineness, `fineness` on the engine's `open`); a single-solid file names its part after
the file. Help, README, Sources and notices updated. All 15 L-ONE parts open and pass Check in
the editor (33 s for the folder). Not yet: groups for assemblies, colours, the `step` recipe.


`.step`/`.stp` open like 3MF: one part per solid, named, coloured, placed, grouped by assembly,
units converted to mm. Notes for anything skipped (open surface bodies, faces that wouldn't mesh).
Works from the menu, drag-and-drop and the MCP `open_files`. Help topic, Sources credit, tests.

- Gives: STEP files you can print, mesh-only.
- Size: 2–4 days, depending on the reader.

## Phase 2: keep the exact geometry (the `step` recipe)

**Done 2026-12-04**: each STEP part carries `{kind: "step", source, file, solid, of, fineness,
holes, found}`; the project keeps the file (base64, under `steps`); **Edit STEP part…** and the
MCP tool `edit_step_part` mesh it again (`step_part` in the engine, `stepfile::read_step_solid`).
An assembly's parts open as a group. Colours: dropped (not wanted for now).


STEP parts remember their exact geometry. **Edit STEP part…** re-meshes at any fineness without
loss. Projects keep the STEP text. The recipe ends at the first mesh operation, as for makers.

- Gives: the "parametric" baseline. The part is still its CAD shape, not a frozen mesh.
- Size: 2–3 days.

## Phase 3: recognised features, holes first

**Done 2026-12-04 for holes** (`stepfile/src/holes.rs`, `sidecar/src/stepcmds.rs`): cylinders
with the material outside, all the way round (lengthwise edges shared only among the hole's own
faces, so concave fillets and slot ends are left out), coaxial halves joined; ends classed open /
flat bottom / other. Resizable when no end is "other": bigger by subtracting an exact cylinder,
smaller with a sleeve (0 fills), polygon sides outside the asked size. Dialog: per-hole diameter,
"Every hole ±" and Reset; MCP: `list_holes`, `edit_step_part` (`holes`, `every_hole`). Tried on
the L-ONE turntable and base (+0.2 mm all, 36 → 35.5 mm pockets): valid, 1.4–3.9 s. **Done 2026-12-04 too**: holes ending in cones (countersinks kept, drill points keep their
angle, flat-tipped ones their depth), circles written as B-splines (SolidCraft does), rounded
edges (fillets running straight between two flat faces; corner put back sharp, rounded again;
outside and inside; 0 = sharp; at most what fits on the faces) and push/pull of flat faces (the
face's own triangles swept; pushed in, its holes are filled first so the slab goes). MCP:
`list_rounded_edges`, `list_flat_faces`, `edit_step_part` `fillets`/`faces`. Results that come out
invalid where changes meet are tidied with Repair. Test part: `features_block.step` (SolidCraft).
**Then, 2026-12-04/05**: rounds meeting at ball corners (sets of three equal rounds per corner,
changed together: corner block less ball, rounds stopping at the ball's centre plane so the two
meet along a seam), rounds round circular edges (toroidal; rebuilt in a cleared ring zone),
variable rounds (sharp corner rebuilt by lofting through sampled sections, then one radius), and
CAD-style push/pull (the outline slides along flat neighbours, cylinders and cones, rounds along
the face ride with it; holes are filled in a push's cut region; `stretch: false` keeps the
SketchUp sweep). Test parts made with SolidCraft: `corners_block`, `curved_rounds`,
`variable_round`, `stretch_block`.

**Then, 2026-12-05**: each round takes its own radius. Corners where rounds of different radii meet
are mitred (each round extended through the corner's vertex and cut back along the planes between
them; the corner's blend face cleared to its extent); three of one radius still make a ball. A
straight round between flat ends takes `[from, to]` and is rebuilt as a ruled loft between its end
sections (exact for a linear taper), so a variable round can become one too. Stretching: walls are
known exactly from the surface (an extrusion along the move, or a B-spline whose control points
differ only along it in one direction, as SolidCraft writes some cylinders); holes (walls round
air, by their normals pointing in) are left out of the moved outline (an edge cutting into one runs
straight across), and a pulled face's holes are swept on through the new material as their
outlines' convex hulls; where a slanted face meets a wall, the corner is where the slanted plane's
line at the new height crosses the wall's outline. Tests: `mixed_corners`, `chamfer_hole`,
`slant_disc` (all SolidCraft). Still not done: rounds SolidCraft writes as B-splines (`top_rounds`,
`chamfer_round`), and holes whose outline is not convex when carried on.


On the exact geometry, find **holes**: cylindrical faces whose material is outside, with their axis,
diameter and depth, and whether they go through. Countersinks and counterbores come from the cone
and plane faces around a hole. Edit lists them:

| Hole | Ø in file | Ø to print |
|---|---|---|
| 4 × M3 clearance | 3.20 | **3.40** |
| bearing seat | 22.00 | **22.15** |

- Changing a diameter re-meshes that hole at its new size. A bigger hole works by subtracting an
  exact cylinder with the engine's booleans; a smaller one needs B-rep editing, if the reader's
  kernel can do it. truck has modelling operations; stepmesh doesn't.
- "All holes +0.2 mm" in one go: print-fit compensation, the most useful parametric edit when you
  print someone else's CAD.
- MCP: `step_features` to list them, and a way to set them.
- Then, if it's worth it: fillet radius and chamfer size, bosses, slots, and planar face offset
  (push/pull).
- Size: about a week for holes; more for each further feature type.

## Phase 4 (optional): show PMI

Show AP242 dimensions and tolerances (e.g. "Ø12 H7") on the part, read-only, and offer them as
hole defaults in phase 3: print an H7 hole a little bigger.

## Not planned

- **Replaying design history** (10303-108/111). Real files don't carry it
  ([findings](what-step-holds.md#why-history-doesnt-come-through)). If one does, say so in a note
  when the file opens.
- STEP **export**: a separate question. Meshes can't become a true B-rep, so it would only suit
  parts that still have their `step` recipe.

## Open questions for you

1. **Which CAD programs do your STEP files come from?** Fusion (AP214), Onshape (AP242), FreeCAD,
   downloads? That decides the test files, and how much AP242 and PMI matter.
2. **Is print-fit hole adjustment the editing you want**, or did you mean something else by
   keeping it parametric, such as changing overall dimensions?
3. Could you send **a STEP assembly** (several parts in one file), and a Fusion or Onshape
   export, if you have them? SolidWorks single parts are covered (L-ONE).
