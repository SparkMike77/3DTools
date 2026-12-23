// "How to" help: the ? button at the right of the top bar opens a list of short how-tos inside the
// app. To add one, add an entry to TOPICS: a title (what someone wants to do) and its body (HTML:
// paragraphs and lists; <kbd> for keys, <b> for buttons as they are labelled). Links open in the
// browser. "Sources" credits what 3DTools incorporates: keep it to permissive licences (no GPL or
// other copyleft; the only exception is five MPL-2.0 libraries Tauri itself needs, see
// engine/about.toml), and add an entry whenever a design, data set or library is brought in.

const TOPICS = [
  {
    title: 'Add another object to what is already open',
    body: `
      <p><b>Add Object…</b> (in the Open menu, the folder button ▾ at the far left of the top bar, or <kbd>Ctrl</kbd>+<kbd>O</kbd>) adds STL, 3MF, OBJ and STEP files to the scene without removing anything; each
      is set down at a free spot on the plate. Pick several files at once in the dialog if you like.
      Dropping files onto the window does the same. A FigureBuilder figure (<code>.figure</code>) comes in as a figure-maker
      figure with its body, proportions, pose and head scan, printed at the scale you last used, and the figure maker
      opens on it so you can dress it. STEP files (<code>.step</code>, <code>.stp</code>, from CAD
      programs such as Fusion, Onshape, SolidWorks or FreeCAD) are meshed from their exact surfaces, staying within
      0.02 mm of them: each solid becomes a part, named after the file when there is only one, else after its part
      in the assembly (an assembly's parts open as a group; click one part's name in the list to pick it alone).
      A large or thread-heavy file can take several seconds. A STEP part keeps its exact shape: <b>Edit STEP
      part…</b> meshes it again at another <b>fineness</b>, and lists the <b>round holes</b> found in it, each with
      the diameter to print. Holes often print a little small: <b>Every hole ±</b> then <b>Set</b> makes them all
      bigger at once (0.2 mm is a good start), or change one; 0 fills a hole in. A countersink stays as it is and a
      drill point keeps its angle; a hole ending in a slanted or curved face shows greyed out. <b>Rounded edges</b>
      lists the fillets with their radius, up to what fits; 0 makes an edge sharp. Straight rounds between flat faces,
      rounds that go all the way round a circular edge (the foot or top of a round boss, the edge of a hole), and
      rounds meeting at rounded corners (as on a rounded box) can all take another radius, each its own: where three
      of one radius meet the corner is a ball, otherwise it is mitred. A straight round between two flat ends takes a
      second radius too (the small box after it) and tapers from one to the other, toward the axis its row names. A
      variable round (its radius changes along it) shows its range and stays as it is unless you give it one radius
      or a taper. <b>Pick a face…</b> then click a flat face of the part to <b>push or pull</b> it: millimetres out
      along it, negative in. With <b>Stretch the faces beside it</b> on, flat and slanted faces beside it are extended
      or cut back, walls, cylinders and cones beside it carry on, rounds along it move with it, and its holes go on
      through what it gains, as CAD does (its edge may run across a hole); a face whose neighbours cannot be stretched
      says so; turn the option off to move just its own outline (as in SketchUp). The project keeps the STEP file, so all this works
      after saving and reopening.
      Combining, cutting, repairing or simplifying a STEP part makes it an ordinary mesh. 3MF files saved by slicers (Bambu Studio, OrcaSlicer,
      PrusaSlicer) open with every object they hold, at their own units (inches, centimetres and so on are turned into mm).</p>
      <p><b>New Project</b> (in the same menu, or <kbd>Ctrl</kbd>+<kbd>N</kbd>) clears the scene for a fresh, unsaved project, asking first if there are unsaved changes.</p>
      <p>Opening a <b>.3dtools project</b> is different: it replaces the whole scene (and asks first if
      there are unsaved changes). <kbd>Ctrl</kbd>+<kbd>N</kbd> starts an empty scene.</p>
      <p>Other ways to add something alongside what is there:</p>
      <ul>
        <li><b>Add a shape</b> (+ and a cylinder ▾): cube, cylinder, sphere and other shapes, gears, bolts, socket head cap screws and nuts.</li>
        <li><b>Add a 2D shape</b> (+ and a dotted square ▾): flat outlines to extrude or revolve, <b>Draw outline</b> (<kbd>P</kbd>), and from a file a <b>Picture / SVG</b> or <b>Trace a photo to scale</b>.</li>
        <li><b>Makers</b> (the hammer button ▾): ready-made parts with settings (boxes, Gridfinity bins, brackets, extrusion corner brackets and end caps…).</li>
        <li><b>Modules</b> (the brick button ▾): electronics to design a case around (Heltec LoRa boards, ESP32-C3 SuperMini,
          T-Display, XIAO, Raspberry Pis, ReSpeaker), each optionally with <b>cut-outs</b> to subtract from the case and <b>standoffs</b>;
          <b>Motors</b> (NEMA 17 stepper, N20 and TT gear motors) with cut-outs for their mounts,
          and <b>Servos</b> (9 g micro and standard size), each with a horn (arms, cross or disc, splined to fit) and a panel cut-out.</li>
        <li><b>Structural</b> (the bridge button ▾): framing to build with: <b>2020</b>, <b>2040</b> and <b>4040 extrusion</b> (T-slot or V-slot) cut to any length,
          standing or lying, <b>T-nuts</b> for their 6 mm slot (sliding or hammer-head, M3 to M5), printable <b>corner brackets</b>
          and <b>end caps</b>; <b>608</b> and <b>LM8UU bearings</b> and <b>smooth rod</b>, each with the pocket or hole to subtract;
          <b>heat-set inserts</b> (M2 to M5) with the pocket to print; and printable <b>zip-tie anchors</b>.</li>
        <li><b>Machines</b> (the locomotive button ▾): <b>gears</b> (straight, helical or herringbone, with round, D or hex bores and a hub with a set
          screw) and <b>gear pairs</b> from a ratio (by the pinion's teeth, or by the distance between the shafts), and
          <b>bevel gears</b> turning the drive through 90° (mitre gears at 1:1), every tooth kept printable for your nozzle; a <b>capstan drive</b> (cable, no backlash) with its NEMA 17 plate, or a <b>geared capstan drive</b> (a gear
          pair in front of it, with all the gear pair's settings, the ratios multiplying, and a top bridge), or a
          <b>right-angle capstan drive</b> (the motor lying down, its shaft pointing at the drum through a bevel pair, the
          plate with an upright wall for the motor); and a
          <b>cycloidal drive</b> (10:1 to 40:1 in one stage), all laid out assembled.</li>
        <li><b>Models</b> (the figure button ▾): a human <b>figure</b> for tabletop games (male, female, a male or female mannequin, or a modular man or woman), shaped to the
          character's <b>height</b> and <b>weight</b> (the body mass index sets how much girth it carries, most at the
          waist), <b>muscle</b>, shoulder and hip span, and head and hand size (heroic proportions); standing (arms at the
          sides, A-pose or T-pose) or in any of 84 <b>poses</b> caught from Quaternius's animations (sword and shield,
          pistol, spells, crouching, kneeling, sitting, fallen, zombie…), at the <b>moment</b> through it you choose; at 28, 32, 35, 54 or 75 mm scale (feet to eyes of a man 1.8 m tall) or 1 : N, on a
          round base of 25 to 60 mm or none. Dress and equip it. The clothes, <b>hair</b> and <b>beards</b> are <b>grown
          from the body itself</b>, so they always print whole: a shirt (short or long sleeves, or sleeveless), a tunic,
          trousers, knee breeches, shorts, plate leg armour, skirts, shoes, boots and tall boots, a long coat, a robe, a jerkin, a
          breastplate and plate with pauldrons; cropped, short, bob, shoulder-length, long, ponytail, bun or mohawk hair;
          a moustache, goatee, short, full or long beard. Each is the part of the body it covers cut at clean lines and
          stood out from it as a closed layer, with a raised band at its cuffs and hems and a sole under footwear (hair
          and beards thin out to their edge); skirts, a tunic's, coat's or robe's tails hang straight down from the waist
          round the legs, wherever the pose puts them, long hair down the back and a long beard down the chest. They fit
          the male and female bodies and the mannequins, which also take a <b>hat</b>: a hood grown over the head and shoulders or a peaked
          hood close round the head (long hair tucked in), or a crown, a flat-topped great helm, a round-topped knight's helm, a ball cap,
          a fedora or a top hat, each built up round the head's own outline as one closed solid; and a <b>belt</b>. The <b>modular</b> man and woman are built from their own <b>head</b>, <b>top</b>, <b>legs</b> and
          <b>feet</b> pieces (a witch, a king, a space suit…, the head with its hat or hair on), mixed as you like. Every body
          takes a <b>pack, cape or wings</b> on the back, something hung on <b>each hip</b> (a pouch, a sword, dagger or knife, a holstered
          pistol…) and something held in <b>each hand</b> (a sword, greatsword, dagger or knife, axes, a bow, darts, guns, a torch, books, a chalice, crystals, a skull, a pan, a mug, a grenade, a buckler, a heater, round or tower shield…), the hand closing
          into a solid fist round it (an empty hand is a solid open hand, a punch a fist; <b>gauntlets</b> go over either): a blade held just under its guard, a shield on the outside of the fist. Everything follows the body into any pose. The male and female <b>head</b> can be swapped for
          a modular man's or for a <b>head scan</b> (STL, OBJ or 3MF, Z up and facing the front), sized to the head and cut
          at the neck.
          Each item comes out as its own part in its own colour, so you can see them apart (or choose one solid to print).
          And a <b>model</b>: a mech, cyberpunk drone or turret, alien or sci-fi creature, as modelled or caught at a moment
          of one of its own animations, at the same scales and any size, by colour or as one solid, on a round base that
          fits it (flyers held up on a <b>post</b>); pieces of it that touch nothing else are held on by small struts.
          <b>Auto-update</b> remakes it as soon as a setting changes; <b>Reset</b> puts every setting back (the plain
          figure, standing).</li>
        <li><b>Text</b> (<kbd>T</kbd>).</li>
        <li><b>Duplicate</b> (one cylinder becoming two, or <kbd>Ctrl</kbd>+<kbd>D</kbd>) copies the selected object.</li>
        <li><b>Rename</b> an object in the name field under Selection: click it, double-click the object in the list,
          or press <kbd>F2</kbd>, then type and press <kbd>Enter</kbd> (<kbd>Esc</kbd> keeps the old name). Copies and
          cut pieces are named after it: <i>Lid 2</i>, <i>Lid A</i> and <i>Lid B</i>, never <i>Lid A B copy</i>.</li>
      </ul>`,
  },
  {
    title: 'Save your work, undo, and get work back after a crash',
    body: `
      <p><b>Save</b> (<kbd>Ctrl</kbd>+<kbd>S</kbd>, in the floppy-disk menu at the left of the top bar) writes the
      whole scene to one <b>.3dtools project</b>: every object at full precision, with its place, colour and
      settings, and the plate size. <b>Save As…</b> (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>) saves a copy
      under a new name and carries on with it. Double-click a project in Explorer, open it, or drop it on the window
      to bring it back. The title shows • while there are unsaved changes, and closing asks first.</p>
      <p><b>If 3DTools crashes</b> or the computer loses power: while there are unsaved changes the project is also
      kept in a recovery file, written every minute. The next time 3DTools starts it asks what to do with it:</p>
      <ul>
        <li><b>Recover</b> opens the work as it was at most a minute before. It isn't saved anywhere yet: save it to keep it.</li>
        <li><b>Discard</b> throws it away for good.</li>
        <li><b>Later</b> (or closing the question) leaves it, and asks again next time.</li>
      </ul>
      <p>Saving, starting a new project or closing 3DTools normally removes the recovery file.</p>
      <p><b>Undo and redo</b> (<kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd>, or click a step in the history
      strip above the status bar) go through the last <b>100 steps</b>. Doing something new after going back starts a
      branch instead of throwing the later steps away: the ⑂ button where the history splits switches between
      branches. Steps older than 100 are forgotten, along with any object only they could bring back, so a long
      session doesn't fill the memory. Opening a project starts the history afresh.</p>`,
  },
  {
    title: 'Let an AI agent work in the editor',
    body: `
      <p>An AI agent such as Claude can use 3DTools for you: add shapes, text, gears, threads and any maker, move, turn
      and size them, combine and cut them, repair and check them, take pictures of the view, export for the slicer and
      save projects. It works <b>in this window</b>, so you see each change happen, and every change is an ordinary step
      in the history: <kbd>Ctrl</kbd>+<kbd>Z</kbd> undoes it. You can keep working too; the agent waits while something you
      started is running.</p>
      <p>The agent reaches 3DTools through <b>MCP</b>, the way AI apps connect to tools. In the agent's MCP settings, add a
      server that runs <code>3DTools.exe --mcp</code> (an installed 3DTools is in <code>AppData\\Local\\3DTools</code> in your
      user folder). For Claude Code: <code>claude mcp add 3dtools -- "C:\\Users\\<i>you</i>\\AppData\\Local\\3DTools\\3DTools.exe" --mcp</code>.
      If 3DTools isn't open, the agent's first request opens it.</p>
      <p>The agent won't throw away unsaved work: starting a new project, opening another or closing 3DTools is refused
      while there are unsaved changes, unless the agent is told to discard them. Only this computer can connect, and
      only a program that can read your 3DTools settings folder.</p>`,
  },
  {
    title: 'Choose how hard Repair tries',
    body: `
      <p><b>Settings…</b> next to <b>Repair</b> (in Repair and rebuild) sets how Repair works, and Boolean and Cut
      when they repair an object first. The settings are kept for next time; <b>Defaults</b> puts them back.</p>
      <ul>
        <li><b>Move the surface at most</b>: a repair that would move the surface further than this is refused
          and nothing changes. For parts that must stay true to their measurements (<b>Precise</b> sets 0.01 mm).</li>
        <li><b>Retry with coarser welds</b> and <b>Retry with close layers flattened</b>: what Repair tries when
          merging overlaps fails, and how far it may go. <b>Make it work</b> lets both go much further.</li>
        <li><b>Repair before a Boolean / Cut when needed</b>: switch off to repair by hand only. A Boolean or Cut
          that needs a repair then stops with an error instead, and the Settings… button turns amber as a reminder.</li>
      </ul>`,
  },
  {
    title: 'Rebuild a broken mesh by slicing',
    body: `
      <p><b>Rebuild</b> under <b>Rebuild by slicing</b> (in Repair and rebuild) remakes the selected object from
      horizontal layers, the way a slicer sees it: each layer is filled as one region, so overlaps fuse, walls and gaps
      with no thickness disappear and holes in the mesh are closed. Whatever was wrong with the mesh, the result is one
      clean solid. Use it when Repair can't fix an object.</p>
      <ul>
        <li><b>Layer</b> is the layer height (0.001 to 5 mm, 0.02 to start). Slopes come out as steps of that height,
          up to one layer fuller than they were; anything thinner than a layer from top to bottom is lost or becomes a
          whole layer. Sideways, detail is kept to a thousandth of a millimetre.</li>
        <li>Under the button, 3DTools works out how many layers and about how many triangles it will make. Thin layers
          on a tall object make large meshes: a rebuild of more than three million triangles asks first. A thicker
          layer is smaller and quicker.</li>
        <li>The object is sliced the way it stands on the plate: turn it first if another direction suits its shape
          (long sloped faces upright give the fewest steps).</li>
      </ul>`,
  },
  {
    title: 'Wrap objects in a hollow shell',
    body: `
      <p><b>Shell</b> (in Change the shape › Combine, under Hull) works like Hull but makes the wrapping hollow: a shell
      with walls of an even thickness around everything selected. Your objects are kept, and the shell is added around
      them in one piece. Use it for covers, cases and enclosures.</p>
      <ul>
        <li><b>Thickness</b> is how thick the wall is (mm). The wall is never thinner than this. Where it curves it can
          come out a little thicker, up to about 2% of the standoff.</li>
        <li><b>Standoff</b> is the least gap between the objects and the inside of the shell (mm). Nothing is ever closer
          to the wall than this. 0 makes the inside touch the objects' outermost points.</li>
        <li><b>Bottom</b> says how the shell ends underneath:
          <ul>
            <li><b>Closed, rounded</b>: sealed all round, rounded underneath like the rest.</li>
            <li><b>Closed, flat</b>: sealed, with the underside cut flat so it sits on the plate. The floor is still at
              least the thickness.</li>
            <li><b>Open</b>: cut off level with the bottom of the objects, leaving a cover that sits over them on the
              plate, open underneath.</li>
          </ul></li>
        <li>Like Hull, the shell is convex: it goes straight across hollows and gaps between the objects. Its corners
          and edges come out rounded, as if a ball had been rolled around the objects, and its flat faces stay flat.</li>
        <li>A closed shell has the objects sealed inside it. To open one up, cut it (for example along a lid line), or
          choose an open bottom.</li>
      </ul>`,
  },
  {
    title: 'Hinge walls together to print a box flat',
    body: `
      <p><b>Hinge</b> (in Change the shape) joins two walls with a pinned hinge, so a box can be printed lying flat and
      folded up afterwards. Design the box assembled, as separate wall objects, then hinge each wall to its neighbour,
      lay them flat with <b>Unfold</b>, and print. After printing, push a length of filament or a metal rod through each
      hinge's knuckles.</p>
      <ul>
        <li><b>Pick an edge…</b>, then point at the edge where two walls meet: it lights up, and a click marks the
          stretch the two walls share as the hinge line (a dashed part is edge the other wall doesn't reach). Esc or
          Cancel stops.</li>
        <li><b>Knuckles</b> says where the hinge's barrel goes: <b>on the corner</b> (round the corner where the walls
          meet), <b>outside the corner</b>, or <b>in the inside corner</b>. An inside hinge cuts the outer corner back,
          because walls that open outward round an inside pin would otherwise hit each other.</li>
        <li><b>Pin</b> is the rod or filament's diameter and <b>Play</b> is added to it for the hole, so the pin slides
          in. <b>Count</b> (odd) and <b>Size</b> (the knuckles' diameter) are worked out for you when left blank; the
          boxes show what was chosen. <b>Gap</b> is the space between neighbouring knuckles and <b>Clearance</b> the space
          round the other wall's knuckles as it turns.</li>
        <li>The knuckles show in place as you change the settings, in their walls' colours. Settings that can't work
          (knuckles too small for the pin, an edge too short for that many) say why, and Make hinge waits until they're
          changed. Settings that work but are worth knowing about are noted in orange: knuckles standing out past
          walls thinner than they are, a wall too thin to hold the hinge well, knuckles so short they could snap.</li>
        <li><b>Make hinge</b> adds the knuckles, alternating between the walls, with the hole for the pin, and cuts each
          wall where the other wall's knuckles swing. Hinges stay with their walls through later changes such as cutting
          a hole in a wall, and are saved with the project.</li>
        <li><b>Unfold</b> (with a hinged wall selected) swings every wall joined to it by hinges round them until they all
          lie flat, then sets them on the plate. The selected wall stays where it is; with several selected, the
          flattest does. 3DTools then checks whether any walls overlap lying flat (a wall landing on another, or on
          the wall it's hinged to) and says which: they can't print in one piece like that. A ring of walls each hinged to the next can't unfold in one piece either, so
          the hinge that closes the ring is left as it is.</li>
        <li><b>Fold</b> swings them back, exactly to where they were assembled. Both are single steps that Undo takes
          back.</li>
      </ul>`,
  },
  {
    title: 'Make a geodesic dome',
    body: `
      <p><b>Makers › Geodesic dome</b> makes a dome of triangles: an icosahedron with each face cut into smaller
      triangles and pushed out onto a sphere, cut off at a level base. Use it for models, lampshades and planters, or
      to plan a real greenhouse or shelter and print its hubs.</p>
      <ul>
        <li><b>Diameter</b> is the sphere's, measured to the middle of the struts. <b>Frequency</b> (2V, 3V…) is how
          many triangles to each edge of the icosahedron: higher is rounder, with more and shorter struts. <b>Fraction</b>
          is how much of the sphere is kept. The base is always level; at a few frequency and fraction pairs the lowest
          points have to be moved up a little for that, and the form says by how much.</li>
        <li><b>Faces</b> sets every triangle open (a frame of struts and hubs) or solid (a panel in it). <b>Choose
          faces</b> switches single triangles: click one in the view, or Shift+click for its whole row. All solid, All
          open and Invert do every face. Choose on the dome made in one piece; the choice carries over to the parts.</li>
        <li>Under the faces, a line says what the dome is made of: each strut letter (A is the shortest) with how many
          and how long between hub centres, the hubs by how many struts meet at them, and the dome's size. Anything to
          watch out for is shown below it in yellow, and again in a message after each make: struts or panels too thin
          to print well, long thin struts that will bend, a levelled base, and parts bigger than the plate.</li>
        <li><b>Made as</b>: <b>One piece</b> is the whole dome as one object. <b>One of each</b> makes each different
          strut, hub and panel once, named with how many to print ("Strut A x 30"). <b>Every part</b> makes them all.
          Parts are laid out flat on the plate and lettered where there's room.</li>
        <li><b>Strut joints</b> (parts only): <b>Glue</b> hubs have a short stub along each strut to glue it to.
          <b>Sockets</b> take the struts pushed in, with optional <b>Lock pins</b> through hub and strut.
          <b>Bolted plates</b> are flat hubs with bolt holes; each strut ends in a flat end bent to lie on the plate,
          and prints on its side. <b>Snap-in</b> sockets have a ridge that clicks into a groove near each strut end.
          <b>Clearance</b> is the gap left in every joint so the parts go together.</li>
        <li><b>Panel joints</b>: <b>Glue</b>, <b>Screw tabs</b> (a tab over the strut, screwed into a pilot hole) or
          <b>Snap pegs</b> (split pegs that click through holes in the strut). Tabs and pegs need the panels Outside or
          Inside the struts. The two panels on a strut take turns, each tab fitting a notch in the next panel.</li>
        <li><b>Struts</b>: Printed, or bought stock for a real dome: <b>Dowel or tube</b> and <b>Timber</b> go into
          sockets or onto glue stubs; <b>Conduit</b> has its ends flattened, drilled and bent, and bolts to plate hubs.
          With bought struts only the hubs (and the panels, if you tick Print the panels) are made, One piece becomes a
          full-size preview, and the <b>Cut list</b> shows each strut letter's count, length to cut and what to do to
          its ends, the hubs to print and the panels to cut from sheet, in mm or inches. <b>Save cut list…</b> writes
          it to a text file.</li>
        <li>Strut width is the stock's diameter (or side, for timber). Check a test hub against your real stock before
          printing them all: bought dowel and tube vary.</li>
      </ul>`,
  },
  {
    title: 'Sources',
    body: `
      <p><b>3DTools would like to thank the following sources for licensing their work so that we can incorporate it:</b></p>
      <h4>Designs and standards</h4>
      <ul>
        <li><b>Gridfinity</b> by <a href="https://www.youtube.com/@ZackFreedman">Zack Freedman of Voidstar Lab</a>: the
          42 mm modular storage grid behind the Gridfinity bin, baseplate and tool holder makers.
          <a href="https://thangs.com/designer/ZackFreedman/3d-model/Gridfinity%20Baseplates-60925">Gridfinity</a> ·
          <a href="https://www.printables.com/model/417152-gridfinity-specification">specification</a>,
          MIT licence (© Zachary Freedman and Voidstar Lab LLC).</li>
        <li><b>openGrid</b> by <a href="https://www.printables.com/@DavidD">David D</a>: the 28 mm wall and desk
          mounting system behind the openGrid board, snap and connector makers.
          <a href="https://www.printables.com/model/1214361-opengrid-walldesk-mounting-framework-and-ecosystem">openGrid</a> ·
          <a href="https://www.opengrid.world/">opengrid.world</a>,
          <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>. 3DTools' boards and snaps are its own
          implementation of the published dimensions: compatible, not official or endorsed.
          The dimensions were confirmed against
          <a href="https://github.com/morganp/openscad-opengrid">openscad-opengrid</a> by morganp (MIT) and
          <a href="https://github.com/ClassicOldSong/openGrid-Studio">openGrid-Studio</a> by Yukino Song
          (Apache 2.0), which credits David D, Hands on Katie and her community, Pedro Leite and mitufy.</li>
        <li><b>Module dimensions</b>: the Modules are 3DTools' own simplified models, drawn from the makers' published
          dimensions: <a href="https://heltec.org/project/wifi-lora-32-v3/">Heltec</a> datasheet drawings (WiFi LoRa 32 V3
          and V4, Wireless Stick V3), <a href="https://datasheets.raspberrypi.com/">Raspberry Pi</a> mechanical drawings
          (Pi 4 B, 3 B+, Zero 2 W), and <a href="https://wiki.seeedstudio.com/xiao_esp32s3_getting_started/">Seeed Studio</a>'s
          XIAO ESP32S3 dimension drawing and ReSpeaker 2-Mics Pi HAT board drawing,
          <a href="https://www.espboards.dev/esp32/esp32-c3-super-mini/">espboards.dev</a>'s to-scale ESP32-C3 SuperMini
          drawing, and <a href="https://wiki.lilygo.cc/products/t-display-series/t-display/">LilyGO</a>'s T-Display product
          photos and published size. The servos are drawn from the SG90 datasheet drawings of
          <a href="https://www.towerpro.com.tw/">TowerPro</a> and
          <a href="https://www.kjell.com/globalassets/mediaassets/701916_87897_datasheet_en.pdf">Luxorparts</a>, and TowerPro's
          MG996R drawing. Not endorsed by any of them.</li>
        <li><b>Extrusions and T-nuts</b>: 3DTools' own sections, drawn from the 20-series profile's common dimensions
          (20 mm cells, 6.2 mm slot openings, 4.2 mm centre bores), not any one brand's drawing.</li>
        <li><b>Machines</b>: 3DTools' own. Gears are involute; bevel gears use Tredgold's approximation (each end's
          teeth are the involute of the virtual spur gear on its back cone); the cycloidal disc follows the standard
          cycloidal-drive equations (an epitrochoid offset by the pins' radius).</li>
        <li><b>Motors and hardware</b>: 3DTools' own simplified models. The N20 from
          <a href="https://www.pololu.com/category/60">Pololu</a>'s micro metal gearmotor drawing, the TT gear motor from
          <a href="https://www.adafruit.com/product/3777">Adafruit</a>'s drawing, the NEMA 17 from the NEMA frame size;
          the 608 and LM8UU bearings and smooth rod are standard sizes; the heat-set inserts use common published sizes for
          3D printing (check your brand's). Not endorsed by any of them.</li>
      </ul>
      <h4>Data</h4>
      <ul>
        <li><b>Figures</b>: the bodies of the Models menu's figures are <a href="https://quaternius.com">Quaternius</a>'s
          "Universal Base Characters" (male and female) and the mannequins of his "Universal Animation Library" 1 and 2;
          the poses are moments of the animations of his Universal Animation Library 1 and 2; the belts and
          gear are from his "Modular Character Outfits - Fantasy", "Ultimate Modular Men", "Ultimate Modular Women",
          "Ultimate RPG Items", "Ultimate Gun Pack", "Survival Pack" and "Sci-Fi
          Essentials Kit"; the models are from his "Animated Mech Pack", "Cyberpunk Game Kit", "Modular SciFi MegaKit"
          and "Sci-Fi Essentials Kit"; all CC0 (public domain); reshaped, fitted and posed by 3DTools.</li>
        <li><b>Terrain Tiles</b> (<a href="https://registry.opendata.aws/terrain-tiles/">Terrain Tiles on AWS</a>,
          made by Mapzen with <a href="https://github.com/tilezen/joerd">Tilezen joerd</a>, MIT): elevation for the terrain
          and map puzzle makers. As its <a href="https://github.com/tilezen/joerd/blob/master/docs/attribution.md">attribution
          terms</a> ask:
          <ul class="small-list">
            <li>ArcticDEM terrain data DEM(s) were created from DigitalGlobe, Inc., imagery and funded under National Science Foundation awards 1043681, 1559691, and 1542736;</li>
            <li>Australia terrain data © Commonwealth of Australia (Geoscience Australia) 2017;</li>
            <li>Austria terrain data © offene Daten Österreichs – Digitales Geländemodell (DGM) Österreich;</li>
            <li>Canada terrain data contains information licensed under the Open Government Licence – Canada;</li>
            <li>Europe terrain data produced using Copernicus data and information funded by the European Union - EU-DEM layers;</li>
            <li>Global ETOPO1 terrain data U.S. National Oceanic and Atmospheric Administration;</li>
            <li>Mexico terrain data source: INEGI, Continental relief, 2016;</li>
            <li>New Zealand terrain data Copyright 2011 Crown copyright (c) Land Information New Zealand and the New Zealand Government (All rights reserved);</li>
            <li>Norway terrain data © Kartverket;</li>
            <li>United Kingdom terrain data © Environment Agency copyright and/or database right 2015. All rights reserved;</li>
            <li>United States 3DEP (formerly NED) and global GMTED2010 and SRTM terrain data courtesy of the U.S. Geological Survey.</li>
          </ul></li>
      </ul>
      <h4>Software</h4>
      <ul>
        <li><a href="https://threejs.org/">three.js</a> (MIT): the 3D view.</li>
        <li><a href="https://tauri.app/">Tauri</a> with its dialog and opener plugins (MIT or Apache 2.0): the
          application window, file dialogs and questions, on the system's own web view (WebView2), with
          <a href="https://tokio.rs/">Tokio</a> (MIT) and <a href="https://github.com/microsoft/windows-rs">windows-sys</a>
          (MIT or Apache 2.0).</li>
        <li><a href="https://github.com/serdarvaran/stepmesh">stepmesh</a> (MIT or Apache 2.0; used under MIT): opening
          STEP files. 3DTools' STEP reader began as a copy of it: reading the file, the exact surfaces and meshing
          them watertight are its work; 3DTools added its own triangulation, tolerance for real-world files and
          triangulated solids.</li>
        <li><a href="https://github.com/elalish/manifold">Manifold</a> by Emmett Lalish and The Manifold Authors
          (Apache 2.0), through <a href="https://github.com/larsbrubaker/manifold-rust">manifold-rust</a>, Lars
          Brubaker's pure-Rust port (Apache 2.0): Merge, Subtract and Intersect. 3DTools carries its boolean engine
          only, without the rest of the library.</li>
        <li><a href="https://github.com/iShape-Rust/iOverlay">iOverlay</a> (MIT or Apache 2.0): 2D outlines, offsets
          and booleans, in the compiled engine.</li>
        <li><a href="https://github.com/georust/earcut">earcut for Rust</a> (MIT or Apache 2.0), a port of Mapbox's
          <a href="https://github.com/mapbox/earcut">earcut</a> (ISC): filling flat faces with triangles, in the compiled
          engine.</li>
        <li><a href="https://github.com/meerk40t/svgelements">svgelements</a> (MIT): how SVG files are read; the
          engine's own reader follows its rules for units, the viewBox, styles and curves.</li>
        <li>In the compiled engine (Rust): <a href="https://github.com/georust/robust">robust</a> (Shewchuk's adaptive
          predicates), <a href="https://github.com/rust-num/num-bigint">num-bigint</a> and num-traits / num-integer,
          <a href="https://github.com/image-rs/image">image</a> with png, zune-jpeg, gif, bmp, image-webp and tiff
          (reading pictures, resampled the way <a href="https://python-pillow.org/">Pillow</a> does it),
          <a href="https://github.com/zip-rs/zip2">zip</a> with flate2 and zlib-rs and
          <a href="https://github.com/RazrFalcon/roxmltree">roxmltree</a> (reading and writing 3MF files, reading SVG files),
          <a href="https://github.com/harfbuzz/ttf-parser">ttf-parser</a> (text from your fonts),
          <a href="https://github.com/serde-rs/json">serde_json</a> (the makers' settings and the editor's messages),
          <a href="https://github.com/rust-lang/regex">regex</a> (reading Gerber and drill files, and SVG path data and styles),
          <a href="https://github.com/algesten/ureq">ureq</a> with <a href="https://github.com/sfackler/rust-native-tls">native-tls</a>
          (downloading elevation tiles, over the system's own TLS): all MIT or Apache 2.0 (some also Zlib, BSD or Unlicense).</li>
      </ul>
      <p class="muted small">3DTools deliberately uses no GPL code; the only copyleft-licensed parts are five small MPL 2.0 libraries inside Tauri (the window), included unmodified. Its geometry engine is written
        from published methods (for example Zhou, Grinspun, Zorin and Jacobson, <i>Mesh Arrangements for Solid
        Geometry</i>, 2016), not from other programs' source, apart from the STEP reader, which began as stepmesh
        (above).</p>
      <p class="muted small">3DTools itself is free software under the MIT licence: use it, copy it, change it and
        share it freely. The licences of everything it includes are in THIRD-PARTY-NOTICES.md, installed beside
        the program.</p>`,
  },
];

const $ = (s) => document.querySelector(s);

function render(open) {
  const list = $('#help-list');
  list.replaceChildren(...TOPICS.map((t, i) => {
    const item = document.createElement('section');
    item.className = `help-topic${i === open ? ' open' : ''}`;
    const head = document.createElement('button');
    head.className = 'help-title';
    head.textContent = t.title;
    head.addEventListener('click', () => render(i === open ? -1 : i));
    const body = document.createElement('div');
    body.className = 'help-body';
    body.innerHTML = t.body;
    item.append(head, body);
    return item;
  }));
}

export function showHelp(topic = 0) {
  render(topic);
  $('#help-dialog').hidden = false;
}

export function hideHelp() { $('#help-dialog').hidden = true; }

export function helpOpen() { return !$('#help-dialog').hidden; }

export function setupHelp() {
  $('#help-btn').addEventListener('click', () => (helpOpen() ? hideHelp() : showHelp()));
  $('#help-close').addEventListener('click', hideHelp);
}
