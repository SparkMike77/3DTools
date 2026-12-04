# STEP import: investigation

Branch `STEP-Import`, 2026-12-03. This looks at what it would take for 3DTools to open STEP
files (`.step` / `.stp`), and above all how much of their "parametric" nature can survive the trip.

| Page | What's in it |
|---|---|
| [What a STEP file holds](what-step-holds.md) | What "parametric" really means in a STEP file, checked against NIST's public test files |
| [Libraries](libraries.md) | The candidate readers (pure Rust and OpenCascade), with licences and status |
| [Shoot-out results](shootout.md) | truck vs stepmesh on 28 NIST files: what read, what came out watertight |
| [How it fits 3DTools](fit.md) | Where STEP slots into the engine, the editor, projects and the MCP tools |
| [Plan](plan.md) | Phases, what each one gives you, and the open questions |

## The short answer

1. **STEP files almost never carry the design history.** Fusion, Onshape, SolidWorks, Creo and NX
   all export the *finished shape*, not the sketches and features that built it. There is an ISO
   part for parametric/history exchange (10303-108/111, folded into AP242 edition 3), but none of
   NIST's 17 AP242 test files, editions 1 to 3, contain a single history or parameter entity
   ([details](what-step-holds.md#what-the-nist-files-actually-contain)). Rebuilding a feature tree
   from STEP isn't a realistic goal, and no reader we could use supports it anyway.

2. **What STEP *does* carry is worth keeping**, and is what "keeping it parametric" can mean here:
   - **exact geometry**: true planes, cylinders, cones, spheres, tori and NURBS, not triangles. Keep
     it, and the mesh can be regenerated at any fineness, as often as you like, without loss;
   - **assembly structure, part names, colours and units**;
   - **design intent you can recover**: a hole is a real cylinder with an exact axis and radius,
     so 3DTools can offer "make this hole 0.2 mm bigger" for print fit, the most useful
     parametric edit for 3D printing;
   - **AP242 semantic dimensions and tolerances** (PMI), linked to the faces they measure. NIST's
     files have ~200 of them. They could be shown later, read-only.

3. **Recommended approach**: **stepmesh** (MIT or Apache-2.0, pure Rust), vendored into 3DTools with a few
   fixes. In the [shoot-out](shootout.md) it read 27 of 28 NIST files and all 15 of the L-ONE
   robot arm's SolidWorks files into watertight solids with consistent volumes; 3DTools' Check
   passed 14 of the 15 L-ONE parts. truck-stepio read none of the NIST files correctly and left 6
   of the L-ONE parts open. Each STEP solid becomes a part
   with a new `step` recipe that keeps its exact geometry, the same way makers and gears keep their
   settings today, so **Edit** works on it ([fit](fit.md)). OpenCascade is the most capable reader
   by far, but it's LGPL, which the permissive-only licensing rule excludes.

4. **Phase 0 done** ([results](shootout.md)): NIST's test set plus a real SolidWorks print project.
   Still to test: an assembly, and Fusion/Onshape exports.
