# 3DTools

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/Z3Z12C0H1I)

A 3D-printing workbench in the spirit of Microsoft 3D Builder (which Microsoft is winding down):
open STL, 3MF, OBJ and STEP models, repair, simplify, combine, cut, texture and measure them, make parts
from settings, and export. One Windows program, `3DTools.exe`, written in Rust (the geometry engine
and the window) with the editor's page in JavaScript. Windows 11 already has the web view
(WebView2) it draws in; the installer fetches it on a Windows 10 machine without it.

3DTools is free software under the [MIT licence](LICENSE): use it, copy it, change it and share
it freely. What it includes from others, and their licences, is in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Install

Run `3DTools_<version>_x64-setup.exe` from a release. It installs for the current user (no
administrator needed), adds a Start menu entry and opens `.3dtools` projects with a double-click.
The installer isn't signed, so Windows SmartScreen may say it doesn't recognise it: More info, then
Run anyway.

## Build and test

With Rust installed (`rustup`):

```
cd engine
cargo build --release -p editor     # target/release/3DTools.exe
cargo test --release                 # the engine's tests
```

The tests live with the crates; `engine/crates/sidecar/tests/` drives the engine with the same
messages the editor sends (exact volumes for booleans of boxes, analytic ones for spheres,
valid solids from every maker, and so on). `engine/README.md` describes the crates. GitHub runs
the tests on every push and pull request (`.github/workflows/test.yml`). The editor's page has a smoke
test that runs in the real program (add, merge, undo, cut, make a gear, export, reopen, save and
reopen a project): `powershell -File editor/tests/run-smoke.ps1` after building, and the MCP server
has its own (`python editor/tests/mcp_test.py`, see AI agents below).

**A release:** set the version in `engine/Cargo.toml` (the program and the installer both take
it from there), then with the Tauri CLI (`cargo install tauri-cli`) and cargo-about
(`cargo install cargo-about --features cli`). The notices are checked as they are made: a
dependency under a licence not listed in `engine/about.toml` stops them:

```
cd engine
cargo about generate -m crates/editor/Cargo.toml about.hbs -o ../THIRD-PARTY-NOTICES.md
cd crates/editor
cargo tauri build      # engine/target/release/bundle/nsis/3DTools_<version>_x64-setup.exe
```

## Editor

An interactive editor in the spirit of 3D Builder: put models on a build plate, drag them around,
rotate, scale, mirror, repair, simplify and combine them, then export. It is one program,
`3DTools.exe`: a Tauri window on the system's web view (WebView2) showing the page in
`editor/renderer/` (three.js for the view), and the compiled engine, which the window runs as a
second process of the same program (`3DTools.exe --engine`) so that a task can be cancelled, and a
crash or running out of memory costs only that task. No Python, Node or installer is needed:

```
cd engine
cargo build --release -p editor
target/release/3DTools.exe
```

The page is built into the program, so a change to `editor/renderer/` needs the build again. For
scripted checks, `THREEDTOOLS_EDITOR_SCRIPT` names a file holding the body of an async function to
run in the page once it has loaded; what it returns is printed (`[script] ...`), a screenshot is
saved to `THREEDTOOLS_EDITOR_SHOT` if that is set, and the program quits. F12 opens the developer
tools. The engine also builds on its own as `tools3d-sidecar` (`-p sidecar`).

**Memory:** the engine stays within 8 GB (`THREEDTOOLS_MEMORY_ASK_GB` sets another amount). A step
that would need more stops before allocating it and asks, saying how much it needs and how much
the computer has free; Continue runs it with that much allowed, for that task only. Behind that,
a hard limit 2 GB above the allowance (a Windows job object) makes a step whose estimate was
wrong fail with a message, and the engine restart, instead of taking the whole machine.

- **Panel:** Align, Pattern, Mesh, Texture, Cut, Place on a surface and Combine fold away with a
  click on their heading; the editor remembers which are folded.
- **Arrange:** drag objects across the plate, or use the move / rotate / scale handles (W / E / R),
  with snapping to 1 mm, 15° and 5% steps (G toggles it). Size and position can be typed in exactly;
  **Scale** by a percentage of the current size: with the padlock closed all axes follow one
  value, open each has its own; the selection keeps its bottom centre, so it stays on the plate.
  Arrow keys nudge (Shift = 10 mm, PageUp/PageDown for height). D drops objects onto the plate;
  **Lay on a face** (L) turns an object so the face you click lies on the plate.
  **Keep objects on the plate** (Build plate section, on by default) sets opened files down on the
  plate at a free spot and keeps objects that rest on the plate there when rotated, scaled or
  edited; off, files keep the coordinates they were saved with and nothing is moved down unasked.
  The **transform bar** at the bottom of the view does the same from one place: Move / Rotate /
  Scale, then X Y Z for that mode (position, angles, or size), units (mm or inches, and % of the
  current size when scaling), and one button for the mode: **Centre** (to X 0, Y 0, height kept),
  the scale **padlock** (the same one as the panel's), or **Reset rotation** (back to the
  orientation the object was made or opened in).
- **Groups, hiding, locking:** Group (Ctrl+G) makes the selected objects one unit: a click on any of
  them selects them all (the list shows the group with its members, which can still be picked one by
  one); Ungroup (Ctrl+Shift+G) splits it. Hide (H) takes objects out of view, out of reach and out of
  "Export all" (Shift+H or "Show n hidden" brings them back). Lock keeps an object in view but makes
  it unselectable, so it can't be moved or changed by accident (it still works as a surface to place
  things on or measure). The eye and padlock in the list toggle each object.
- **Align:** with two or more selected, line up their left / centre / right sides (and front / back,
  bottom / top) with the edge or centre of the whole selection; **Spread** leaves equal gaps between
  three or more.
- **Patterns:** copies in a row (a step in X / Y / Z) or around a circle (count, angle, centre). Or
  Tinkercad-style: duplicate (Ctrl+D), move or turn the copy, and each further Ctrl+D repeats that step.
- **Measure (M):** click two points for the distance and its X / Y / Z parts. Clicks near a corner
  snap to it, empty space measures on the plate, and two parallel faces also give the distance
  straight across (a wall's thickness); other faces give their angle.
- **Mesh:** each opened model is checked in the background; problems show as a banner with a Repair
  button. **Settings…** next to Repair chooses how hard it tries (the retries below, their reach and
  steps), how far it may move the surface (beyond that it changes nothing), and whether Boolean and
  Cut repair by themselves; one set for the whole app, the last used kept. Simplify keeps a chosen
  percentage of triangles. Separate splits an object into its solids
  (a cavity stays with the shell around it).
- **Combine:** Merge, Subtract (the object chosen under *Cut from*, the first selected by default,
  minus the others, optionally keeping the cutting objects; hovering Subtract shows the cutters in
  see-through red; if that object is in a group, every selected member of the group is kept and cut,
  and stays grouped) and Intersect, on two or more selected objects (Ctrl+click). With three or more,
  each is joined to the first in turn. When detailed objects lie flush where they overlap (lined-up
  ends, a shared base) and the exact cut fails, their flush faces there are moved 2-20 µm (into the
  first object, or out of it for Subtract) and it is tried again; the message says when. **Hull** wraps the
  selection in the smallest convex shape around it, like shrink-wrap (two spheres become a capsule);
  on 2D shapes it gives a 2D outline.
- **Shapes with settings:** Rounded box (size and edge radius) and Tube (diameter, wall, height)
  keep their settings: "Edit shape…" changes them in place.
- **Gears** (add a shape > Gear…): involute spur gears (a helix angle makes them helical), racks,
  worms and worm wheels, by module and tooth count, with a bore. Parts of the same module mesh; the
  dialog says how far apart to put the centres. **Bolts, socket head cap screws, nuts and threaded
  rods** (ISO metric, the coarse pitch filled in for the size; cap screws get the ISO 4762 head and
  hex socket) with a fit clearance for printing. Both stay editable.
  Engine: `engine/crates/forms` (`gears.rs`).
- **Cut (C):** a cutting plane through the selection, across X, Y or Z, laid on a clicked face, or
  dragged along its arrow and tilted about X, Y and Z with the **Tilt handles** (rings; E); the
  position and the tilt (degrees about X, then Y, then Z) can be typed in. Only the plane moves:
  the object's move / rotate bar is put away while cutting.
  Keep both halves as separate objects, or only the one above (the arrow's side) or below. Enter
  cuts, Esc cancels.
- **2D shapes:** circle, square, right / isosceles / equilateral triangles, hexagon and octagon,
  flat on the plate, or your own: **Draw outline** (P) takes clicks on the plate (on the 1 mm grid
  with Snap, 15 degree steps with Shift; click the first point, double-click or Enter closes it,
  Backspace drops the last point), and an outline that crosses itself is filled the usual way.
  They move, turn and stretch only across the plate. Merge / Subtract / Intersect
  combine them exactly in 2D (the compiled engine, on a 1 nm grid) into new 2D shapes. **Grow / Shrink** moves an outline out or
  in (round corners where it grows), **Round corners** rounds every corner to a radius.
  **Extrude** raises them straight up, optionally twisting (degrees) and tapering (top size %) on the
  way; **Loft** joins one shape on the plate to a second one a set height above it (square to
  circle, say); **Sweep** stands one shape up and runs it around the outline of another, mitring
  the corners like a picture frame;
  **Revolve** spins them around a dashed axis line on the plate (around Y or X, at a typed position,
  any angle), standing the result upright by default (the shape's top ends up on top). A shape
  crossing the axis is folded onto one side first, so the solid is still clean.
- **Text (T):** any installed font and style, size as the height of capital letters, depth, letter
  gap, alignment, several lines. **Picture / SVG** (in the 2D shape menu): a picture comes in as a plate (1 mm by default,
  the picture's shape, showing the picture), which one click turns into a height map, a lithophane
  or an extruded outline (dark or light areas, with a threshold) of the same width in the same spot; an SVG's filled shapes are extruded, or
  come in as a 2D shape to extrude, revolve or combine with other 2D shapes.
  Generated objects keep their settings: "Edit text…" changes them and rebuilds the object in place.
- **Makers** (toolbar): ready-made parts with settings, each staying editable ("Edit box…" remakes
  it in place; a box and its lid are remade together):
  - *Box / enclosure*, sized by its inside: no lid, a lift-off lid with a locating lip, or a
    screw-down lid with corner posts (pilot holes) and clearance holes; optional board standoffs
    (spacing, height, pilot hole: 58 x 49 mm for a Raspberry Pi).
  - *PCB enclosure* from a board's Gerber files (the .zip for the board house, or the outline layer
    with its drill file beside it): the outline sizes the box, mounting holes (2.5-4.5 mm by
    default) become standoffs with pilot holes, with room above the board for its parts.
  - *Gridfinity bin* (cells wide and deep, 7 mm height units, stacking lip, magnet holes, solid) and
    *baseplate*, to the open Gridfinity spec (42 mm grid, 0.5 mm clearance, the 45° / vertical / 45°
    base profile). *Gridfinity tool holder*: a solid bin with a pocket traced from a photo of a tool
    on plain paper (or the selected 2D shape), scaled to the tool's real length, with clearance and
    a finger notch; the bin is sized to fit.
  - *openGrid* (the 28 mm wall and desk mounting system by David D, CC BY 4.0; our own
    implementation of its published dimensions, compatible but not official): *board* (Full 6.8 mm
    or Lite 4 mm, tiles across and up or fitted to a width / height with the rest as a border, a
    border all round, cut corners, countersunk screw holes at every 1st / 2nd / 3rd node, connector
    slots on every edge without a border); *snap* (Full or Lite, flexing nubs that catch the
    groove, optional countersunk screw hole for a mounting snap, corner clearance); *connector*
    (joins boards edge to edge, clearance). Tests check a seated snap and a connector across two
    boards overlap nothing, and that a snap pulled 0.3 mm out catches.
  - *Terrain model* of a real place (latitude, longitude, area across, exaggeration, flat sea), or of
    a height-map picture, cut to a square, rectangle, circle or hexagon. Elevation comes from the
    public Terrain Tiles on AWS, downloaded once per tile and cached in `~/.3dtools/tiles`.
    *Map puzzle*: the same terrain as an interlocking jigsaw (pieces across / down, fit clearance,
    a variation number for other piece shapes), spread out to print.
  - *2020 bracket*: flat L, T and straight plates with a hole per 20 mm (2020 or 4040 faces,
    optional head recess), or a 90° angle bracket with gussets.
  - *Wheel / pulley*: GT2 timing pulleys by tooth count (flanges, hub, bore, optional M3 set-screw
    hole), V-groove wheels with seats for a pair of bearings (623 / 625 / 608 / 688), spoked wheels.
  - *Medallion*: a disc with a rim, raised text in any font (fitted automatically) and a hanging
    hole; the text can be its own object for a second colour.
  - *Cookie cutter* from a picture (dark shape on light, or the reverse) or from the selected 2D
    shape: blade, height, and a grip lip printed on the plate.
  - *Vase*: drag the points of the profile (+ / − point), height, smooth, ribbed, twisted or stone
    outside, with its own wall and floor or as a closed solid for spiral vase mode.
  - *GoPro*: the camera side (two fingers) and the base side (three; an M5 nut trap in a round boss, or
    in a thickened outer finger for strength) of a standard GoPro mount on a plate, to join onto your own part: finger thickness, gap,
    screw hole, hole height, plate size.
- **Modules** (toolbar): electronics to design an enclosure around, each from its maker's published
  dimensions: Heltec WiFi LoRa 32 (V3 / V4) and Wireless Stick V3, ESP32-C3 SuperMini, LilyGO TTGO
  T-Display, Seeed XIAO ESP32S3 (and Sense),
  Raspberry Pi 4 B / 3 B (also 2 B, 1 B+) and Zero / Zero W / Zero 2 W, ReSpeaker 2-Mics Pi HAT. The
  board comes as plain blocks (ports, display, buttons, header pins up, down or none); *Cut-outs*
  adds one object in the same place to subtract from a case (every port, the display window and the
  buttons, with clearance, reaching past the wall), *Standoffs* posts under the mounting holes.
  *Motors*: NEMA 17 stepper (34 / 40 / 48 mm), N20 micro gear motor (Pololu's drawing) and the yellow
  TT gear motor (Adafruit's drawing), each with cut-outs for its mount (shaft, screws, pocket).
  *Servos*: the 9 g micro servo (SG90 size) and the standard servo (MG996R / S3003 size), with a horn
  on the shaft (double or single arm, cross, disc; splined or round bore with clearance, optionally
  laid flat for printing) and a cut-out for mounting through a panel (body, cable, screw pilot holes).
- **Structural** (toolbar): framing to build with. *Extrusion*: 2020, 2040 and 4040 aluminium
  extrusion, T-slot or V-slot, any length, with or without the centre bores, standing on end or lying
  along X; T-nuts for their 6 mm slot, sliding or hammer-head (drop-in), M3 / M4 / M5; printable
  corner brackets (also in Makers) and end caps (also in Makers). *Bearings*: 608 and LM8UU, each with
  an optional pocket to subtract. *Rod*: smooth rod (8 mm by default) cut to length, with a clearance
  hole. *Inserts*: heat-set inserts M2 to M5 with the pocket to print. *Cable*: zip-tie anchors.
- **Machines** (toolbar): *Gears*: one involute gear (straight, helical either hand, or herringbone;
  round, D or hex bore; a hub with an M3 set screw) or a meshing pair from a ratio, set by the
  pinion's teeth and module or by the shafts' distance (the largest printable teeth that fit), or a
  straight bevel pair turning through 90° (Tredgold's approximation; checked at the teeth's narrow
  inner end, the face at most a third of the cone). Teeth
  are checked against the nozzle (three lines thick at the pitch circle, one at the tip) and refused
  with the module that would print. *Capstan*: a cable drive: grooved drive drum, output sector or
  drum with M3 cable tensioners, NEMA 17 + 608 plate; or *Geared capstan drive*: a pinion on the motor
  drives a big gear joined to the drum on an intermediate shaft (the gear pair's settings: teeth kind,
  helix, pressure angle, backlash, by teeth or by distance), ratios multiplying, with a top bridge; or
  *Right-angle capstan drive*: the motor lying down behind an upright wall, its shaft pointing at the
  drum, a bevel pinion turning a bevel gear on top of the drum (ratio, teeth, module, face, pressure
  angle, backlash), the pinion's collar taking the 24 mm shaft with an M3 set screw. *Cycloidal*: pin ring (printed pins or dowels)
  on a NEMA 17 floor, the lobed disc, eccentric cam and output plate, checked for fit and printability.
- **Models** (toolbar): *Figure*: a human figure for tabletop games from Quaternius's CC0 rigged
  base bodies (male, female, male and female mannequins) or modular characters (a man and a woman), reshaped per vertex about its bones
  (height; weight through the body mass index, most at the waist and in front; muscle), its skeleton
  posed (shoulder and hip span, head and hand size for heroic proportions; standing with the arms at
  the sides, A- or T-pose, or any of 84 poses: a moment, every 5 %, of an animation of Quaternius's
  CC0 Universal Animation Library 1 and 2; on the modular characters' rig each joint is turned as
  the base skeleton's is), at 28 / 32 / 35 / 54 / 75 mm scale (feet
  to eyes of a man 1.8 m tall) or 1 : N, on a bevelled round base (25 to 60 mm) or none. Clothes
  *grown from the body* (figures/src/grown.rs) come first: on the base bodies and the mannequins, a
  shirt, tunic, trousers, breeches, shorts, plate leg armour (with knee cops), shoes, boots, a coat, robe, jerkin, breastplate or plate
  (and hair and beards, cut on the head's box) is the part of the body it covers (cut in the T-posed rest pose at level and cross-arm planes, the
  cut shared along mesh edges so it stays whole), stood out along smoothed normals into a closed shell
  (inner copy under the skin, walls along the cut, a raised lip at the cut, a sole underfoot; boots and
  shoes take the feet's place), so it prints whole and follows any pose; skirts and tails are built on
  the posed figure, hung from the waist straight over whatever lies below (a knee raised tents them)
  and down, as long hair down the back and a long beard down the chest; a ponytail or bun rides on the
  head. They are the base bodies' only clothes, hair and beards. Hats are made the same way: a hood
  grown from the head and shoulders (long hair tucked in), a peaked hood (built close round the head:
  a pointed arch over the face under a sharp peak, flaring out onto the shoulders), and a crown, a flat-topped great helm, a
  round-topped knight's helm, a ball cap, a fedora and a top hat built up round the head's own outline
  (as far in as the head lets a hat slide down) as closed solids fixed to the head. Then from
  Quaternius's CC0 packs: a belt worn over; the modular man and woman are made of their own head, top, legs
  and feet pieces, mixed freely. Every body takes a pack, cape or wings, something on each hip and in
  each hand (the hand curls into a loose grip round it, the same in every pose); a buckler, heater,
  round or tower shield (made here: a closed curved plate with a rim, a boss on the round ones, and a
  grip bar in the fist) in either hand stands along the forearm on the outside of the fist, between
  it and what comes at it; a sword, greatsword, dagger or knife (made here too: plain blades no thinner
  than the least wall, a round guard, grip and pommel) is held with the fist just under the guard, and
  the same blade hangs at either hip. What is held stays whole where the fist closes round it (the fist
  keeps a channel the grip fits in), so a sword prints in one piece. The body's own hands are replaced
  (fingers are too thin to print apart) by made ones in two poses: a fist when holding something or
  punching, its fingers curled round what it holds and the thumb across them, and an open hand (palm
  and fingers together, the thumb beside them). Gauntlets are those hands grown out by the wall, with
  plates across the back of the hand and the fingers and a cuff flaring up the forearm. Items are moved from the skeleton they were made
  on onto the body's (bone by bone; hats, hair and shoes by the box the head or foot fills), reshaped
  with it and posed with it; worn-over ones are pushed out from their bones and made solid where they
  are open shells; carried ones ride on the hand, hip or back. The male and female head can be
  another (a modular man's, or a head scan: sized to the head, cut at the neck). Each
  item comes out as its own part in its own colour, or everything as one solid. A bare figure is
  merged exactly (folds that skinning leaves in deep creases smoothed open first; a merge that,
  rounded back to floats, still leaves triangles crossing retried with the vertices nudged a fraction
  of a micron); a dressed one, whose parts cross themselves and each other in every way clothes can,
  is rebuilt from what it encloses on one shared labelled grid (1/420 of its height; each grid point
  goes to one part, the bare body last so nothing cuts the face or hands; non-zero winding, exact
  crossings along every grid line, made well-composed, as surface nets, crumbs dropped, simplified). The `figures`
  crate does the bodies and items, `makers/src/voxel.rs` the rebuilding.
  *Model*: Quaternius's CC0 mechs, cyberpunk drones and turrets, aliens and sci-fi creatures, each on
  its own skeleton (linear blend skinning; rigid meshes ride their node) as modelled or at a moment
  (every 5 %) of one of its own animations, at the figures' scales and any size, rebuilt on the same
  labelled grid by material colour or as one solid, on the smallest standard round base its
  footprint fits (flyers on a post); islands that touch nothing (the packs' pieces need not) are
  joined to their nearest neighbour by struts, nearest first.
- **Texture:** wraps a printable surface pattern around the selected objects: knurl, hex, bumps,
  ribs, stone, wood grain, or your own picture tiled across it (white raised, black flat). Size of
  one tile, depth, turn; **From the sides** projects it along X, Y and Z (any shape), **Wrap around**
  rolls it around the vertical axis with a whole number of tiles, so a knob has no seam. The flat
  bottom stays smooth (so it still sits on the plate) unless unticked; the top can too. **Only
  areas I pick** textures just the smooth areas you click (orange; edges sharper than 30° bound an
  area: the side of a cylinder, not its caps). See Textures below.
- **Head scan** (Makers menu, opens a popup): fixes and fits a scanned head (upright, face towards -Y, as HeadFit saves it);
  each step is a new version on the timeline. **Rebuild closed** resamples the outer skin as one
  closed surface: holes are filled smoothly (the toast says how much of the top had to be filled),
  loose pieces inside and single spikes are dropped, and a scan open at the neck gets a flat base.
  **Find the middle** shows the left-right symmetry plane (draggable; a bump or dent on one side is
  ignored); pick the side to keep and **Mirror** copies it over. **Edit profiles** shows the head
  from the front and the side, measured outline dashed: drag a handle to widen or narrow it at that
  height, or type a breadth / length to fit, or a height percentage. The reshape can never fold the
  surface over itself. **Measure round** gives the circumference, width and length at a height.
  Find the middle also lets the plane tilt (up to 10°) when that matches
  the sides better. See Head scans below.
- **Inspect**: **Click surfaces** fits whatever you click with the
  plane, cylinder, sphere or cone that covers most of it (or the kind you choose): hole or boss
  diameter, length and axis, flatness, cone angle, with its form error and sigma; the surface it
  found is tinted and axes are drawn. Two fits in a row (or any two clicked in the list) show what
  lies between them: distance between parallel faces or hole centres, angles between faces and
  axes, an axis's distance from a face. **Compare two** colours the first selected object by how
  far it is from the second (blue inside, red outside) with max / RMS deviation and the volume
  change; **Wall thickness** colours walls thinner than a limit red. Repair and Simplify say how far
  they moved the surface.
- **Clean to CAD shapes** (Mesh section): finds the planes, cylinders, spheres and cones a mesh is
  made of (within a tolerance, by default judged from the mesh's own roughness), snaps it exactly
  onto them (edges onto where two surfaces meet, corners where three do), and redraws flat faces
  with the fewest triangles, as a CAD export would. Freeform areas are left as they are.
- **Section to 2D** (Cut section): the outline where the cutting plane passes through the objects
  becomes a 2D shape (horizontal cuts keep their place in X and Y), read as straight edges, arcs and
  circles; the toast lists the diameters and radii. Nothing is cut.
- **Trace to scale** (2D shape menu > Trace a photo to scale, Picture / SVG > Trace to scale, or *Turn the picture into* on a picture already brought in,
  where the traced shape then takes the picture's place unless you keep both): a part's outline to
  scale from a picture: a flatbed scan (scaled by the DPI the
  scanner saved, or typed in), a photo with two points a known distance apart, or a photo of the
  part on a sheet of paper (click its four corners: the photo is squared up, so it can be taken at
  an angle; A4, Letter, A5 or any size). The part is told from the background by a threshold
  (automatic unless set), traced to a fraction of a pixel, read as lines, arcs and circles, and
  added as a 2D shape to extrude or cut a pocket with. Outlines touching the picture's edge (the lid,
  a shadow) are ignored unless unticked. Drop a picture on the open dialog to use it.
- **Place on a surface:** lays the selected object (text, a logo) flat on the spot you click on
  another object, facing out, either raised or cut in, then "Merge into" / "Cut into" finishes it.
  Text on a wall reads upright; on a top face it reads from the current view.
- **History:** the strip above the status bar lists every step; click one to go back to it, or to a
  later (greyed) one to go forward again. Ctrl+Z / Ctrl+Y step through it. Doing something new
  after going back starts a branch rather than discarding the greyed steps: a ⑂ button where the
  history splits lists the branches and switches to any of them (Ctrl+Y follows the one used last).
  The last 100 steps are kept; older ones are forgotten, and with them the objects only they
  could bring back, so a long session doesn't fill the memory.
  Long operations show
  progress in a strip right under the toolbar (with Cancel; background health checks only show in
  the status bar) and can be cancelled; cancelling restarts the engine and hands it the scene back.
  For Merge, Subtract and Intersect the strip says what the engine is doing and how much of it
  ("Cutting face 1,250 of 4,279 · 7,404 new triangles"); when a try fails and is retried another
  way, the bar goes back to where that try began and turns amber, saying which retry it is and why.
- **Projects:** Save (Ctrl+S) or Save As (Ctrl+Shift+S, a copy under a new name that you then keep working on) writes the whole scene to one
  `.3dtools` file: every object, its place, colour and settings (text, pictures, 2D shapes), and the
  plate size. Open (Ctrl+O, or drop the file) brings it back; Ctrl+N starts a new one. The title
  shows • while there are unsaved changes, and closing asks first. While there are unsaved
  changes the project is also kept in a recovery file, written every minute: if 3DTools crashes
  or the computer loses power, the next start offers the work back (Recover, Discard, or Later to
  be asked again next time). A clean exit or a save removes it. The undo history starts afresh
  when a project is opened. Objects are saved at full (64-bit) precision, exactly as the engine
  holds them, so a saved result opens as clean as it was made (32-bit rounding moved points by up
  to a few microns, enough to make a boolean's thinnest triangles cross). Projects saved before
  this (version 1) still open.
- **OBJ** (phone scans from KIRI Engine, RealityScan and the like, or other 3D apps) opens like STL
  and 3MF: stood upright (OBJ is Y-up) and, when it's under 3 units across, taken as metres and
  scaled to mm. Only the shape is read (no colours or textures).
- **STEP** (`.step`/`.stp`, the exchange format of CAD programs) opens from the exact surfaces:
  each solid is meshed within 0.02 mm of its true shape (the engine's `open` takes `fineness`
  for another value), watertight, in mm whatever the file's units. A file with one solid names
  the part after the file; an assembly gives one part per placed solid, named after its part.
  Solids given only as triangles (AP242's tessellated solids) open too. An assembly's parts open
  as a group. A STEP part keeps its exact shape (the project keeps the file, under `steps`):
  **Edit STEP part…** meshes it again at another fineness and resizes its **round holes** for
  print fit, gives **rounded edges** another radius and **pushes or pulls flat faces**. Holes
  are found in the exact geometry (cylinders with the material outside, going all the way round;
  coaxial halves are one hole; circles written as B-splines count) with their ends: open, flat
  bottom, countersink, drill point. A hole is made bigger by cutting its new shape, smaller by
  filling it and cutting again (0 fills it): a countersink stays, a drill point keeps its angle, and
  the sides are drawn just outside the size asked for, so it never prints smaller. Rounds are put back
  sharp and rounded again at the new radius (up to what fits): straight ones between flat faces,
  ones all the way round a circular edge (through a ring-shaped zone cleared and rebuilt, so no
  curved surface is cut along its length), rounds meeting at rounded corners (each its own radius:
  a ball corner where three of one radius meet, mitred otherwise), and variable ones (the sharp
  corner rebuilt from where they meet their faces). A straight round between flat ends can taper
  from one radius to another (`[from, to]`). A face moves CAD-style by default, its neighbours
  stretched: flat ones extended or cut back, walls, cylinders and cones carried on, rounds along
  it moved with it, its holes carried on through what it gains; or SketchUp-style, its own
  outline swept (`stretch: false`). Where changes meet at a shallow angle the result is tidied with Repair. MCP:
  `list_holes`, `list_rounded_edges`, `list_flat_faces`, `edit_step_part`. The reader is the
  `stepfile` crate, which began as [stepmesh](https://github.com/serdarvaran/stepmesh) (MIT).
- **Save menu** (the floppy disk at the left of the top bar): Save, Save As…, **Export selection…**
  (Ctrl+E) and **Export all…** write 3MF (one object each) or STL (one file). Undo and Redo are the
  clocks with arrows; move, rotate and scale are the same icons as on the floating bar. The other
  top-bar icons: Open (folder), add a shape (+ cylinder), add a 2D shape (+ dotted square; also
  Picture / SVG and Trace a photo to scale), Duplicate (one cylinder to two), Delete (cylinder with a
  red cross); hover any of them for its name and shortcut.

- **How to… (?)** at the right of the top bar (or F1) opens short how-tos inside the app; add more
  in `editor/renderer/help.js`. The tool sections of the right-hand panel start folded; the ones
  you open stay open next time.

Mouse: left-drag on empty space orbits, right-drag pans, the wheel zooms towards the cursor.

## AI agents (MCP)

An AI agent (Claude Code, Claude Desktop, or any other MCP client) can work in the editor:
`3DTools.exe --mcp` is an MCP server. Its tools do what the buttons do, in the editor's window,
so you watch each change happen, and every one is an ordinary Undo step. If the editor isn't
open, the agent's first tool call opens it. The tools:

- **Look:** `get_scene` (every part: id, name, size and position in mm, health, selection,
  unsaved changes), `screenshot` (the 3D view as a picture, from a chosen side)
- **Make:** `add_shape`, `add_text`, `add_gear`, `add_thread`, `list_makers`, `describe_maker`
  and `make` (any maker, with its settings; `make` with `update` remakes a part with new settings)
- **Arrange:** `move` (by, or to a point), `rotate`, `scale` (by a factor or to a size),
  `drop_to_plate`, `duplicate`, `rename`, `delete`, `select`
- **Change:** `combine` (union, subtract, intersect), `cut`, `repair`, `simplify`, `separate`,
  `hull`, `check`, `undo`, `redo`
- **Files:** `open_files`, `export` (.3mf or .stl), `save_project`, `open_project`,
  `new_project`, `close_editor`. The last three refuse while there are unsaved changes unless
  the agent says to discard them, which it should only do when you say so.

To connect Claude Code (an installed 3DTools is in `AppData\Local\3DTools` in your user folder):

```
claude mcp add 3dtools -- "C:\Users\<you>\AppData\Local\3DTools\3DTools.exe" --mcp
```

Claude Desktop and most other clients take it in their MCP settings JSON:

```json
{ "mcpServers": { "3dtools": { "command": "C:\\Users\\<you>\\AppData\\Local\\3DTools\\3DTools.exe", "args": ["--mcp"] } } }
```

How it works: the editor listens on a port only this computer can reach (127.0.0.1) and writes
the port and a random token to `%LOCALAPPDATA%\com.sparkmike77.3dtools\agent.json`; the MCP
server connects with that token and hands each tool call to the page (`editor/renderer/agent.js`),
which does it with the editor's own commands. The tools are described for the agent in
`engine/crates/editor/src/agent_tools.json`. `python editor/tests/mcp_test.py` goes through
every tool against a fresh editor of its own (it never reaches one you have open).
## How the engine works

### Repair (`engine/crates/repair`)

Holes, non-manifold edges and vertices, flipped and inside-out faces, duplicates, needles and debris
are fixed in stages; then overlapping and self-crossing shells are merged into one surface by the
exact mesh arrangement (`engine/crates/arrange`, winding-number classification).

- The merge is validated afterwards (closed, manifold, no intersections left, plausible volume, and
  no hole filling needed to close it). If it fails, the unmerged result is kept and the editor says
  so, so a merge never makes a mesh worse.
- When it fails, it is retried welding coarser (by default up to a ten-thousandth of the model's
  size, in 4 steps), then with close layers flattened: in the trouble spots, faces within 0.02 mm of
  a designed plane are laid exactly onto it, so two skins a hair apart become one layer in the merge.
  Leftovers of booleans on nearly coincident walls need these. All of it is in Repair settings.
- Solids that only touch (stacked, flush side by side, a corner resting on an edge, faces sharing a
  plane) are merged exactly; this was stress-tested on thousands of random grid-aligned boxes, where
  every contact is exact.
- A solid completely buried inside another is removed by the merge (it adds nothing to the union).
- Cavities (hollow parts) are kept.
- STL cannot express a vertex shared by two separate shells, so after a repair splits one,
  re-loading the STL in another program may show it as non-manifold again. 3MF keeps the split.

### Simplify (`engine/crates/simplify`)

Quadric error metric edge collapse (Garland & Heckbert): the result is valid without a repair,
open edges are held in place, and it can stop at an error limit. Simplify reports how far the
surface moved.

### Booleans and cuts

Union, intersection and difference run on the same arrangement as the merge. Each input is
repaired first unless already known clean; faces almost flush with each other are lined up first
(rounding leaves them a hair apart); the result is checked (closed, manifold, no intersections,
volume within what the operation allows), and where rounding the exact result back to floats
leaves faces crossing it is settled and checked again. A result that fails is an error, never
output.

A cut splits a solid along a plane and closes both halves with a flat face. Triangles the plane
crosses are split at shared crossing points, the cut outline (with any holes) is triangulated once
and used for both halves, and vertices lying on the plane are used as they are, so cutting through
existing corners or along a face adds no slivers. An open or self-overlapping model is repaired
first.

### Outlines

Text, picture outlines and SVG all become solids the same way: closed 2D rings are resolved under
their fill rule in the 2D engine (`engine/crates/flat`; overlapping glyph contours and separate SVG
paths are merged there), each resulting shape is triangulated (earcut) and extruded into a closed
prism. Fonts are read by `engine/crates/fonts` (ttf-parser), pictures by `engine/crates/pictures`
(resampled as Pillow does it), and SVG by `engine/crates/svgfile` (read as svgelements read it,
except that rotated, skewed or mirrored rectangles and ellipses keep their transform and the
contents of masks and markers are not drawn).

### Makers (`engine/crates/makers`)

Each maker is a function of its settings, registered with a description of them; the editor builds
its dialog from that description, so a new maker needs no UI code. Most parts are flat layers
stacked in Z (a floor, walls, posts, flanges, raised text), meshed directly by the `forms` crate's
layer stack: the cross-section between two heights is one 2D region (the 2D engine), the faces
looking up and down are the differences between neighbouring regions, and every outline is split
wherever another one has a point on it, so walls and faces meet edge to edge. That is exact and
fast (a screw-lid box with standoffs in under a second) where 3D booleans would take seconds.
Chamfered shapes (Gridfinity's feet and lip, openGrid's cells) are joined ring to ring by hand.
Only the angle bracket's holes, a pulley's set-screw hole and openGrid's slots use a 3D boolean.
Terrain is a height grid cut to an outline: whole cells inside become two triangles, cells on the
edge are clipped to it in 2D, and the outline gets a point exactly where it crosses each grid line
so the sides meet the surface edge to edge. Gerber outlines (line and arc draws) and Excellon drill
files are read by the maker itself, as are fonts, pictures and elevation tiles (downloaded once and
cached under ~/.3dtools/tiles).

### Textures (`engine/crates/texture`)

A tiled height pattern wrapped around a solid, like a displacement map. The surface is refined by
longest-edge bisection until no edge is longer than the detail size (size / 8 unless set; only the
faces being textured, with their neighbours split just enough to stay crack-free), then each vertex
moves out along its angle-weighted normal by depth x pattern height, faded to nothing towards the
faces left smooth. Patterns are exactly periodic, so a cylinder wrap closes without a seam. The
topology doesn't change, so the result stays a closed solid; only a depth deeper than a concave
detail is narrow can make it touch itself (Repair fixes that). Detail is coarsened automatically
above 3 million triangles.

### Head scans (`engine/crates/headscan`)

- `rebuild`: rays from the middle of the object on a cube-sphere grid (even spacing, no poles) keep
  the farthest surface they cross; directions that find nothing are filled with a harmonic
  interpolation from their neighbours, so the result is always one closed, valid shell. Needs the
  object to be visible from its middle (a head is; ears and nose come out as their outer skin).
  A big loose piece inside that hides the surface from the middle should be cut away first.
- `find_middle`: the upright plane, within 35° of facing X, that best maps the surface onto its
  own mirror image (best 75% of points, so local defects don't pull it).
- `mirror`: cut on the plane, keep the half the normal points into, reflect it and join the two.
- `measure` / `reshape`: width and depth silhouettes at 90 heights and at the control heights
  (bottom to 90% up; the crown follows the top one); each height is scaled about its own centre
  by ratios on a smooth curve through the controls. Coarse meshes are split first so they bend.

## HeadFit (Android app, `scanner/`)

A phone app that scans a head for helmet fitting, alone: phone on a tripod, a printed marker
collar round the neck, a slow turn on a swivel chair with sounds saying what it has captured, and
the head carved on the phone into an STL with circumference, length, breadth and head form. See
`scanner/README.md`.

## Layout

- `editor/renderer/`: the editor's page (three.js, bundled under `vendor/`); `agent.js` is the AI agent's tools
- `editor/tests/`: the smoke test and the MCP test, run against the real program
- `engine/crates/editor/`: the editor program (Tauri), which also runs as its own engine process
  (`--engine`) and as the MCP server for AI agents (`--mcp`)
- `engine/crates/sidecar/`: the engine process (JSON lines over stdin/stdout) and its tests
- `engine/crates/*`: the geometry engine, one crate per job (see `engine/README.md`)
- `scanner/`: HeadFit, the Android head-scanning app
