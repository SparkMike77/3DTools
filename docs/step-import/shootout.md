# Phase 0: reader shoot-out results

[← STEP import](README.md) · program and raw output: [shootout/](shootout/)

Run 2026-12-03 on NIST's public test set: 17 AP242 files (editions 1–3) and 11 AP203 files, 28 in
all and 14 distinct parts, from several commercial CAD systems. Each file was read by
**truck-stepio** (GitHub master, commit `94a2088`) and **stepmesh 0.1.0**. "Closed" means every
mesh edge is used exactly twice, once in each direction: a watertight solid, ready to print.

## Summary

| Reader | Files read | Solids closed | Notes |
|---|---|---|---|
| truck-stepio, assembly route | 0 of 28 | none | AP242: the tokenizer fails on the header, before `DATA;` (17 of 17). AP203: parses, but finds no solids |
| truck-stepio, raw shells (the route its own tests use) | 10 of 11 AP203 | **2 of 13** | Volumes wrong by orders of magnitude (e.g. 20 mm³ for a 332,000 mm³ part); one panic ("tolerance must be no less than 1e-6") |
| stepmesh, default 0.003 mm | 15 of 28 | 15 of 15 | The 13 failures: 12 × "a boundary point lies off the surface", 1 × unsupported `TESSELLATED_SOLID` |
| stepmesh, 0.01 mm | 22 of 28 | 22 of 22 | |
| **stepmesh, 0.05 mm** | **27 of 28** | **27 of 27** | Only failure: `TESSELLATED_SOLID`, a file holding triangles instead of exact geometry |

stepmesh speed: under 0.3 s for most parts at 0.05 mm, 1.9 s for the largest (ctc_02, 157k
triangles). At 0.01 mm the largest took 8.7 s and made 1.1M triangles.

## The results are consistent

The same part exported in different editions gives the same volume through stepmesh. The small
differences come from mesh fineness:

| Part | AP203 | AP242 e1/e2 | AP242 e3 | Spread |
|---|---|---|---|---|
| ftc_06 / stc_06 | 3,323,519 mm³ | 3,323,442 | 3,323,559 | 0.004% |
| ftc_08 / stc_08 | 503,575 | 503,622 | 503,578 | 0.009% |
| ftc_09 / stc_09 | 136,523 | 136,523 | 136,521 | 0.002% |
| ctc_02 | 47,106,519 | 47,111,723 | | 0.011% |

(0.05 mm runs. Values agree to within what 0.05 mm of deflection should allow.)

## Why stepmesh failed at its default

Its "a boundary point lies off the surface" check compares each face's edge points against the
surface using **the mesh fineness setting** (0.003 mm by default). But CAD files are only accurate
to their own stated tolerance (`UNCERTAINTY_MEASURE_WITH_UNIT`), which in the NIST files is **up to
0.01 mm**, so honest files fail a check that is 3× stricter than the file itself. That's a bug in
stepmesh, and an easy fix: check against the file's own uncertainty (or `max(uncertainty,
deflection)`) and keep the deflection setting for fineness only. With that fix, a fine mesh and
broad file support no longer conflict.

## Verdict

- **truck-stepio is out.** It can't read AP242 at all, and its AP203 meshes are mostly open with
  wrong volumes. truck is a promising kernel, but its STEP reading isn't ready.
- **stepmesh is the reader to build on**, with these changes (the last two found in
  [run 3](#run-3-a-real-print-project-l-one-robot-arm-solidworks-2024)):
  1. the tolerance fix above;
  2. `TESSELLATED_SOLID` / `TRIANGULATED_FACE` support: files that already hold triangles. That's
     the easiest geometry there is; it just isn't read yet;
  3. fix the self-intersections on near-touching faces;
  4. read colours; report progress on slow (threaded) parts.
- It's new, with a single author, so 3DTools should **vendor it** (copy it in as
  `engine/crates/stepfile`, keeping its MIT notice) rather than depend on a crate that might
  stall. We would also send the fixes upstream.
- Its internal model (`stepmesh::internals`: `Brep`, `Face`, `Surface`, `Curve`) keeps the exact
  surface types, so cylinders, cones and planes are there for [phase 3 hole
  recognition](plan.md#phase-3-recognised-features-holes-first). It's marked "not a stable
  interface", which is another reason to vendor.

## Run 3: a real print project (L-ONE robot arm, SolidWorks 2024)

2026-12-04. 15 single-part STEP files from a downloaded desktop robot-arm project, all exported
by SolidWorks 2024 as AP214. They include threaded screws, gears, a worm wheel and shells, with
45+ B-spline faces in the big shells. Part names are Chinese. Raw output:
[shootout/run3-l-one-solidworks.txt](shootout/run3-l-one-solidworks.txt). This time the meshes
were also opened in **3DTools itself** (a test editor driven over MCP) and run through its
**Check**, which also catches self-intersections.

| | Read | Closed | 3DTools Check valid |
|---|---|---|---|
| truck-stepio | 15 of 15 | 9 of 15 (the threaded and B-spline parts come out open) | 2 of 2 tested |
| stepmesh, 0.003 mm (default) | 11 of 15 | 11 of 11 | |
| stepmesh, 0.01 mm | **15 of 15** | 15 of 15 | 13 of 15 |
| stepmesh, 0.05 mm | **15 of 15** | 15 of 15 | 14 of 15 |

- **truck reads SolidWorks AP214** (unlike NIST's AP242). But it leaves the threaded screws and the
  B-spline shells open, and its meshes are coarse: the gripper jaw comes out at 5,648 mm³ against
  5,886 mm³, 4% short.
- **stepmesh** read everything at 0.01 and 0.05 mm, with volumes stable across settings
  (e.g. the fixed base: 136,449 / 136,451 / 136,462 mm³). At the default it failed 4 files: 3 ×
  the tolerance bug above, and 1 × "the spline mesh does not reach the tolerances" (a thread).
- **New stepmesh bug: self-intersections.** The two base variants (固定相连底座 and 易拆卸底座,
  near-identical) are watertight but have 2–22 self-intersections at every setting. truck's
  coarser mesh of the same parts passes Check, so the model is fine and stepmesh's tessellation
  is at fault (probably two nearby faces meshed independently until they cross).
- **Slow on threads.** The screws take 3 s even at 0.05 mm (12 s at the default); the big shells
  take 5 s. Everything else is under 1.5 s. It's fine in the engine process, but it needs a progress
  report and the existing cancel.
- **Names**: stepmesh decodes STEP's Unicode escapes, so 上臂螺丝 ("upper arm screw") arrives
  intact. (The file header holds the filename in GBK, Chinese Windows' code page, but the reader
  doesn't need it.)
- Screenshot check: shells, threaded screws, gears and jaws all look right.

## Not covered yet

- **Assemblies**: every file so far is a single part. stepmesh claims assembly support (placements
  applied, one solid per instance). Needs a real multi-part file.
- Fusion, Onshape and FreeCAD exports (SolidWorks AP214 is now covered).
- Colours: not read by stepmesh. Every L-ONE file has one `COLOUR_RGB`.
