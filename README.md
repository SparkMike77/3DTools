# 3DTools

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/Z3Z12C0H1I)

A 3D-printing workbench in the spirit of Microsoft 3D Builder. Open STL, 3MF, OBJ and STEP models;
repair, simplify, combine, cut, texture and measure them; make parts from settings; export.
One Windows program written in Rust, MIT licensed ([third-party notices](THIRD-PARTY-NOTICES.md)).

## Install

Run `3DTools_<version>_x64-setup.exe` from a [release](../../releases). No admin needed. The
installer isn't signed, so SmartScreen may warn: More info > Run anyway.

## Features

- **Arrange:** move / rotate / scale handles with snapping, exact typed values, align, spread,
  patterns, groups, hide and lock, lay on a face
- **Combine:** exact union, subtract, intersect and hull
- **Mesh:** automatic health check, repair, simplify, separate, clean to CAD shapes
- **Cut:** by plane (tilted or on a face), or section to a 2D outline
- **2D shapes:** draw, combine, offset, then extrude, loft, sweep or revolve
- **Text, pictures and SVG:** any font; height maps, lithophanes, traced outlines
- **Makers:** boxes and enclosures (also from Gerber files), Gridfinity, openGrid, terrain and map
  puzzles, brackets, pulleys, medallions, cookie cutters, vases, GoPro mounts
- **Parts library:** dev boards with case cut-outs, motors, servos, extrusion, bearings, inserts,
  gears, capstan and cycloidal drives
- **Miniatures:** posable, dressable tabletop figures and sci-fi models
- **Texture:** knurl, hex, stone, wood grain or your own picture, wrapped without seams
- **Inspect:** measure, fit holes and faces, compare two meshes, wall thickness
- **STEP editing:** resize holes, change fillet radii, push / pull faces
- **Head scans:** rebuild, mirror and reshape scanned heads (see the HeadFit app in `scanner/`)
- **Projects:** `.3dtools` files, branching undo history, crash recovery

Press **F1** in the app for how-tos.

## AI agents (MCP)

`3DTools.exe --mcp` is an MCP server that drives the open editor, so you watch each change happen.

```
claude mcp add 3dtools -- "C:\Users\<you>\AppData\Local\3DTools\3DTools.exe" --mcp
```

## Build

```
cd engine
cargo build --release -p editor   # target/release/3DTools.exe
cargo test --release
```

Installer: `cargo tauri build` in `engine/crates/editor`. The engine's crates are described in
[engine/README.md](engine/README.md).
