# Libraries

[← STEP import](README.md)

Reading STEP takes three things: a **Part 21 parser** (easy), building the **B-rep** from its
entities (moderate) and **tessellating** trimmed surfaces into a watertight mesh (hard, especially
B-spline surfaces and their trimming curves). 3DTools' rules apply: permissive licences only, and
native engines.

| Library | Licence | Language | Reads | Status (Dec 2026) | Verdict |
|---|---|---|---|---|---|
| **truck** (`truck-stepio` + `truck-meshalgo`) | Apache-2.0 | Rust | Part 21 → truck B-rep, with assemblies (`truck-assembly`); robust triangulation; also has modeling and booleans | Active (commits through 2026-11-29). The **reader is on GitHub master only**: the last crates.io release (0.3.0, Sept 2024) predates it. The README says "reads/writes"; issue reports from a month ago say read wasn't there, which master now contradicts | **Test first**. The most complete pure-Rust kernel, and its B-rep could later support edits |
| **stepmesh** | MIT or Apache-2.0 (dual; we take MIT) | Rust | Part 21 → watertight, consistently oriented triangle solids, assemblies placed, mm units; all analytic surfaces, rational B-splines, extrusion/revolution/offset surfaces; refuses what it can't mesh faithfully, with an error naming the reason | New (created 2026-11-03), one author, 73 downloads | **Test second**. Its stated goals (watertight, honest failures) are exactly 3DTools' needs. Young, so it needs checking on real files |
| **step_link** | MIT or Apache-2.0 | Rust | Part 21 → B-rep (planes, cylinders, cones, spheres, tori, B-splines); Delaunay tessellation via `spade` | New (2026-11), tested on one real export | Reference only for now |
| **Foxtrot** (Formlabs) | MIT / Apache-2.0 | Rust | Part 21 parser generated from the EXPRESS schema; own constrained Delaunay; renders real-world assemblies | Experimental, no commits since 2022 | Reference: good ideas to borrow (its parser and CDT), but not something to depend on |
| **ruststep** | Apache-2.0 | Rust | Part 21 parsing and schema code generation only; no geometry | Last commit 2025-03 | Used *inside* truck-stepio; not on its own |
| **OpenCascade (OCCT)** | LGPL-2.1 + OCCT exception | C++ | Everything: all APs, history-free B-rep, colours, names, PMI (XDE), tessellation; the reader FreeCAD, KiCad and most open tools use | Mature | **Excluded** by the permissive-only rule. It would also bring a large C++ build into the native-Rust engine and need dynamic linking to meet LGPL terms |
| stpview | GPL-3.0 | Rust | reads + tessellates | New | Excluded (GPL) |
| Write our own | MIT | Rust | whatever we build | | Plausible later: ~97% of faces in real files are analytic ([counts](what-step-holds.md#what-the-nist-files-actually-contain)). Trimmed B-spline faces are the long tail where the time goes |

> **Tested 2026-12-03: [shoot-out results](shootout.md).** stepmesh: 27 of 28 NIST files,
> all watertight. truck-stepio: AP242 doesn't parse; AP203 comes out mostly open, with wrong volumes.

## Choosing

None of the pure-Rust options has a track record like OpenCascade's, so the decision should rest on
a **shoot-out on real files** ([plan, phase 0](plan.md#phase-0-reader-shoot-out)) rather than on
READMEs:

- the 17 NIST AP242 files plus the 11 AP203 geometry-only ones;
- 3–5 files from the CAD you actually use (Fusion, Onshape, FreeCAD), plus a few downloads
  (McMaster-Carr, GrabCAD, a KiCad 3D model);
- measure: does it read, how many solids, **all closed (watertight)?**, speed, triangle count, and
  whether 3DTools' own `check` passes on the result.

Whichever wins goes behind a small adapter crate (`engine/crates/stepfile`), so the reader can be
swapped later, for example for our own, without touching the editor.

## Licensing checklist

- stepmesh is MIT or Apache-2.0 (dual-licensed; 3DTools takes the MIT option, the same as its own licence); truck is Apache-2.0. Both are fine. Add them to `THIRD-PARTY-NOTICES.md` (cargo-about) and
  the **? > Sources** page.
- A git dependency on truck should be **pinned to a commit**, since its reader isn't released.
  Before release, check the whole dependency tree with cargo-about for any copyleft crate.
