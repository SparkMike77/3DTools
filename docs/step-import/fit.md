# How it fits 3DTools

[← STEP import](README.md)

## Today's path for a file

1. The editor's `openFiles(paths)` ([app.js](../../editor/renderer/app.js)) calls the engine's
   `open` command for each file.
2. `open` ([sidecar/src/commands.rs](../../engine/crates/sidecar/src/commands.rs)) calls
   `meshio::read_mesh`, which picks a reader by extension (`.stl`, `.3mf`, `.obj`;
   `INPUT_EXTS` in [meshio](../../engine/crates/meshio/src/lib.rs)). It returns `Mesh`es (f64
   vertices, triangles, name), stores them and sends them to the page.
3. Notes such as "turned upright (OBJ files have Y up)" come back as `notes` and are shown as a
   toast.

STEP fits this path for a first, mesh-only version: add `.step`/`.stp` to `INPUT_EXTS` and route
them to a new `stepfile` crate that returns `Vec<Mesh>`. Then open-file dialogs, drag-and-drop, the
`.step` association and the MCP `open_files` tool all work with no other changes.

## Keeping it parametric: the recipe model

3DTools already has what a parametric STEP part needs. A part can carry a **`recipe`**: makers,
gears, threads, text, shapes, pictures and SVGs keep their settings in it. **Edit** rebuilds the
part from the recipe and puts the new one where the old one was (`runMaker` in app.js), and
projects save it (`projectData()` writes `recipe` and `genCenter`).

A STEP part would get a recipe too:

```js
part.recipe = {
  kind: 'step',
  source: 'b3f9…',       // key of the STEP text kept in the project (deflated), shared by all parts from that file
  file: 'bracket.step',  // shown in Edit
  solid: 'Bracket/Body', // which solid in the file (assembly path)
  fineness: { chord: 0.01, angle: 10 },   // mm / degrees: how close the mesh follows the true surface
  holes: { 'f132': 6.2 } // later: recognised features and the values you set
};
```

- **Edit STEP part…** shows the fineness (for a smoother cylinder or fewer triangles) and, later,
  the recognised holes. Applying it re-reads the exact geometry and meshes it again, losslessly,
  however often you change your mind. That's what an STL can't do.
- The project keeps the STEP text once per file (STEP compresses about 5–10×), plus the meshes as
  today, so a project opens fast and doesn't need to re-mesh.
- As with makers, **a mesh operation ends the recipe**. After Combine, Cut, Repair or Simplify the
  result is a plain mesh: the engine's exact booleans work on triangles, not B-rep. That's already
  how a gear behaves after you cut it, so it's familiar.

## Assemblies, names, colours, units

| STEP | 3DTools |
|---|---|
| assembly tree (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`) | a **group** per sub-assembly, the existing group feature |
| product names | part names |
| placements | each part's matrix (the mesh stays in its own frame, so instances are shared) |
| repeated instances (8 identical screws) | shared geometry, as `projectData()` already de-duplicates |
| colours | part colour; per-face colour needs per-triangle colour, which parts don't have yet |
| units (inch, metre) | converted to mm, with a note when they weren't mm |
| several bodies in one part | separate parts, like 3MF objects |

## Engine side

- A new crate `engine/crates/stepfile`: `read(bytes, fineness) -> Vec<StepSolid { path, name,
  colour, matrix, mesh }>`, plus a `features(solid)` call for phase 3. It wraps the chosen reader.
- The `open` command gains STEP; a new `step_mesh` command re-meshes one solid from kept STEP text
  (for Edit). Both take the progress and memory limits that other long commands have, since big
  assemblies can be slow.
- The parsed B-rep can be cached in the engine's store by `source` key, so Edit doesn't parse
  again.

## Editor and agent side

- File dialogs and drag-and-drop: add `step`/`stp`. Help: a "STEP files" topic. **? > Sources**:
  credit the reader.
- MCP: `open_files` takes STEP once `meshio` does. Phase 3 adds a `step_features` tool (list holes
  with their diameters) and lets the existing `make`-style update set them. The `agent_tools.json`
  test makes sure each new tool has a handler.
- Tests: a few NIST files (public domain) in the engine tests; a STEP open in the smoke test and
  the MCP test.
