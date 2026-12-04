"""The MCP server end to end: 3DTools --mcp as an AI agent's client starts it, driving an editor
window it opens itself (in an agent folder of its own, so it never reaches an editor you have
open). Goes through every tool, checks the answers, and closes the editor at the end.

    python editor/tests/mcp_test.py [--exe engine/target/release/3DTools.exe]

Exits 1 if anything failed.
"""
import argparse, base64, json, os, shutil, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
ap = argparse.ArgumentParser()
ap.add_argument("--exe", default=os.path.join(here, "..", "..", "engine", "target", "release", "3DTools.exe"))
ap.add_argument("--keep", action="store_true", help="keep the scratch folder (screenshot, exports)")
opts = ap.parse_args()

tmp = tempfile.mkdtemp(prefix="3dtools-mcp-")
server = subprocess.Popen([opts.exe, "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8",
                          env=dict(os.environ, THREEDTOOLS_AGENT_DIR=tmp))
failures = []
calls = 0


def rpc(method, params=None, notify=False):
    global calls
    msg = {"jsonrpc": "2.0", "method": method, "params": params or {}}
    if not notify:
        calls += 1
        msg["id"] = calls
    server.stdin.write(json.dumps(msg) + "\n")
    server.stdin.flush()
    if notify:
        return None
    line = server.stdout.readline()
    if not line:
        raise SystemExit("the MCP server closed")
    reply = json.loads(line)
    assert reply.get("id") == calls, reply
    return reply


def check(what, ok, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}" + (f": {detail}" if detail and not ok else ""))
    if not ok:
        failures.append(f"{what}: {detail}")


def tool(name, /, refuse=False, **args):
    """The tool's answer (JSON) and the raw MCP result; `refuse`: it should fail."""
    r = rpc("tools/call", {"name": name, "arguments": args})["result"]
    texts = [c["text"] for c in r["content"] if c["type"] == "text"]
    try:
        data = json.loads(texts[0]) if texts else None
    except ValueError:
        data = texts[0]
    failed = r.get("isError", False)
    check(f"{name} {json.dumps(args)[:70]}" + (" refused" if refuse else ""), failed == refuse, json.dumps(data)[:300])
    return data, r


def added(answer, n=1):
    parts = answer.get("added", []) if isinstance(answer, dict) else []
    check(f"  {n} part(s) added", len(parts) == n, json.dumps(answer)[:200])
    return [p["id"] for p in parts]


try:
    init = rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "mcp_test", "version": "1"}})
    check("initialize", init["result"]["serverInfo"]["name"] == "3dtools", init)
    rpc("notifications/initialized", notify=True)
    tools = rpc("tools/list")["result"]["tools"]
    check("tools listed", len(tools) >= 30, len(tools))

    scene, _ = tool("get_scene")   # opens the editor
    if not isinstance(scene, dict):
        raise SystemExit(f"the editor did not answer: {scene}")
    check("starts empty", scene["parts"] == [] and scene["project"]["unsaved"] is False, scene)
    info = json.load(open(os.path.join(tmp, "agent.json")))

    # shapes, a hole through one, turn, size, cut, undo
    box, = added(tool("add_shape", kind="box", settings={"x": 40, "y": 30, "z": 20}, name="Base")[0])
    cyl, = added(tool("add_shape", kind="cylinder", settings={"radius": 6, "height": 40})[0])
    tool("add_shape", refuse=True, kind="box", settings={"depth": 1})
    tool("move", parts=[cyl], to=[0, 0, 10], anchor="center")
    holed, = added(tool("combine", op="subtract", parts=[box, "Cylinder"])[0])
    checks, _ = tool("check", parts=[holed])
    check("  the holed box is a valid solid", checks["checks"][0]["valid"], checks)
    tool("rotate", parts=[holed], axis="z", degrees=90)
    scaled, _ = tool("scale", parts=[holed], size=[None, 80, None])
    part = next(p for p in tool("get_scene")[0]["parts"] if p["id"] == holed)
    check("  turned and scaled: 60 x 80 x 40", [round(x) for x in part["size"]] == [60, 80, 40], part["size"])
    halves = added(tool("cut", parts=[holed], axis="z", at=10)[0], 2)
    undone, _ = tool("undo")
    check("  undo brings the uncut part back", undone["undone"] == ["Cut"] and undone["added"][0]["id"] == holed, undone)
    tool("redo")
    tool("undo", refuse=False, steps=100)
    tool("undo", refuse=True)
    tool("redo", steps=100)

    # generators and makers
    gear, = added(tool("add_gear", type="spur", settings={"module": 1.5, "teeth": 30})[0])
    tool("add_gear", refuse=True, type="spur", settings={"teth": 3})
    added(tool("add_thread", type="bolt", settings={"diameter": 6, "length": 25})[0])
    added(tool("add_text", text="3DTools", size=8)[0])
    found, _ = tool("list_makers", search="bevel")
    check("  makers found", any(m["id"] == "bevel_pair" for m in found["makers"]), found)
    desc, _ = tool("describe_maker", maker="bevel_pair")
    check("  settings described", any(s["key"] == "pinion_teeth" for s in desc["settings"]), desc)
    pinion, _wheel = added(tool("make", maker="bevel_pair", settings={"ratio": 2})[0], 2)
    tool("make", refuse=True, maker="bevel_pair", settings={"bogus": 1})
    remade, _ = tool("make", update=pinion, settings={"pinion_teeth": 16})
    check("  remade with 16 teeth", "16T" in remade["added"][0]["name"] and len(remade["removed"]) == 2, remade)

    # arranging
    copies = added(tool("duplicate", parts=[gear], count=2)[0], 2)
    tool("rename", part=gear, name="Main gear")
    tool("select", parts=["Main gear"])
    tool("move", by=[0, 60, 5])   # the selection
    tool("drop_to_plate", parts=["Main gear"])
    part = next(p for p in tool("get_scene")[0]["parts"] if p["name"] == "Main gear")
    check("  on the plate", abs(part["min"][2]) < 1e-6, part)
    tool("delete", parts=copies)
    tool("delete", refuse=True, parts=[99999])

    # mesh work
    hull, = added(tool("hull", parts=[halves[1]])[0])
    simple, = added(tool("simplify", parts=[gear], ratio=0.5)[0])
    fixed, = added(tool("repair", parts=[simple])[0])   # a new part in its place, as every mesh change makes
    simple = fixed
    tool("separate", parts=[hull])

    # a STEP part: its hole found, made bigger, refusals
    step_file = os.path.join(here, "..", "..", "engine", "crates", "stepfile", "tests", "fixtures", "box_with_hole.step")
    stepped, = added(tool("open_files", paths=[os.path.abspath(step_file)])[0])
    holes, _ = tool("list_holes", part=stepped)
    check("  one 5 mm hole through it", [(h["diameter"], h["through"], h["resizable"]) for h in holes["holes"]] == [(5.0, True, True)], holes)
    bigger, _ = tool("edit_step_part", part=stepped, every_hole=0.2)
    stepped, = added(bigger)
    holes, _ = tool("list_holes", part=stepped)
    check("  printed at 5.2 mm", abs(holes["holes"][0]["printed"] - 5.2) < 1e-9, holes)
    checks, _ = tool("check", parts=[stepped])
    check("  still a valid solid", checks["checks"][0]["valid"], checks)
    tool("edit_step_part", refuse=True, part=stepped, holes={"999": 3})
    tool("list_holes", refuse=True, part="Main gear")

    # a STEP part with a countersink, a drill point and rounded edges (modelled in SolidCraft)
    block_file = os.path.join(here, "..", "..", "engine", "crates", "stepfile", "tests", "fixtures", "features_block.step")
    block, = added(tool("open_files", paths=[os.path.abspath(block_file)])[0])
    holes, _ = tool("list_holes", part=block)
    kinds = sorted(e["kind"] for h in holes["holes"] for e in h["ends"])
    check("  a countersink and a drill point", kinds == ["countersink", "drill point", "open", "open"], kinds)
    rounds, _ = tool("list_rounded_edges", part=block)
    check("  an outside edge and an inside corner, both resizable",
          sorted((f["side"], f["resizable"]) for f in rounds["rounded_edges"]) == [("inside corner", True), ("outside edge", True)], rounds)
    faces, _ = tool("list_flat_faces", part=block, limit=3)
    top = max(faces["faces"], key=lambda f: f["center"][2] * (abs(f["normal"][2]) > 0.99 and f["normal"][2] > 0))
    changed, _ = tool("edit_step_part", part=block, every_hole=0.3,
                      fillets={f["id"]: f["radius"] + 1 for f in rounds["rounded_edges"]}, faces={top["id"]: 2})
    block, = added(changed)
    checks, _ = tool("check", parts=[block])
    check("  holes, rounds and a face changed: still a valid solid", checks["checks"][0]["valid"], checks)
    rounds, _ = tool("list_rounded_edges", part=block)
    check("  the rounds remembered", all(abs(f["now"] - f["radius"] - 1) < 1e-9 for f in rounds["rounded_edges"]), rounds)
    tool("edit_step_part", refuse=True, part=block, fillets={rounds["rounded_edges"][0]["id"]: 500})

    # rounds meeting at rounded corners change as one set; a face stretches its neighbours
    fixtures = os.path.join(here, "..", "..", "engine", "crates", "stepfile", "tests", "fixtures")
    corners, = added(tool("open_files", paths=[os.path.abspath(os.path.join(fixtures, "corners_block.step"))])[0])
    sets, _ = tool("list_rounded_edges", part=corners)
    edges = sets["rounded_edges"]
    check("  8 rounds, all meeting at corners, one set", len(edges) == 8 and all(f.get("meets_corners") for f in edges)
          and len({f["set"] for f in edges}) == 1, sets)
    # all R4.5 but one at R3: the corners at its ends are mitred
    radii = {f["id"]: 4.5 for f in edges}
    radii[edges[0]["id"]] = 3
    corners, = added(tool("edit_step_part", part=corners, fillets=radii)[0])
    # a straight round between flat ends tapers
    tapered, = added(tool("open_files", paths=[os.path.abspath(os.path.join(fixtures, "variable_round.step"))])[0])
    var, _ = tool("list_rounded_edges", part=tapered)
    one = next(f for f in var["rounded_edges"] if f.get("can_taper"))
    check("  a variable round that can taper", one["kind"] == "variable", var)
    tapered, = added(tool("edit_step_part", part=tapered, fillets={one["id"]: [1, 3]})[0])
    var, _ = tool("list_rounded_edges", part=tapered)
    check("  the taper remembered", next(f for f in var["rounded_edges"] if f["id"] == one["id"])["now"] == [1, 3], var)
    # faces stretch their neighbours: into a hole, and where a slanted face meets a cylinder
    stretched = []
    for name in ("stretch_block.step", "chamfer_hole.step", "slant_disc.step"):
        part, = added(tool("open_files", paths=[os.path.abspath(os.path.join(fixtures, name))])[0])
        faces, _ = tool("list_flat_faces", part=part)
        top = max((f for f in faces["faces"] if f["normal"][2] > 0.999), key=lambda f: f["center"][2])
        part, = added(tool("edit_step_part", part=part, faces={top["id"]: 3})[0])
        stretched.append(part)
    checks, _ = tool("check", parts=[corners, tapered, *stretched])
    check("  mitred corners, the taper and the stretched parts are valid solids", all(x["valid"] for x in checks["checks"]), checks)
    tool("delete", parts=[corners, tapered, *stretched])

    # pictures, files, projects
    _, raw = tool("screenshot", view="home")
    img = [c for c in raw["content"] if c["type"] == "image"]
    check("  a PNG", bool(img) and base64.b64decode(img[0]["data"])[:4] == b"\x89PNG")
    if img:
        open(os.path.join(tmp, "view.png"), "wb").write(base64.b64decode(img[0]["data"]))
    out, _ = tool("export", path=os.path.join(tmp, "all.3mf"))
    check("  exported", os.path.getsize(os.path.join(tmp, "all.3mf")) > 1000, out)
    tool("export", path=os.path.join(tmp, "gear.stl"), parts=[simple])
    opened, _ = tool("open_files", paths=[os.path.join(tmp, "gear.stl")])
    tool("new_project", refuse=True)
    tool("close_editor", refuse=True)
    tool("save_project", path=os.path.join(tmp, "test.3dtools"))
    before = sorted(p["name"] for p in tool("get_scene")[0]["parts"])
    tool("new_project")
    tool("open_project", path=os.path.join(tmp, "test.3dtools"))
    after = sorted(p["name"] for p in tool("get_scene")[0]["parts"])
    check("  the project reopens the same", before == after, (before, after))
    again, _ = tool("edit_step_part", part="box_with_hole", fineness=0.01)
    check("  the STEP file came back with the project", isinstance(again, dict) and len(again.get("added", [])) == 1, again)
    tool("save_project")

    # closing, and opening again on the next call
    tool("close_editor")
    for _ in range(50):
        if not os.path.exists(os.path.join(tmp, "agent.json")):
            break
        time.sleep(0.2)
    check("closed cleanly (agent file gone)", not os.path.exists(os.path.join(tmp, "agent.json")))
    again, _ = tool("get_scene")
    check("the next call opens a new editor", again["parts"] == [], again)
    tool("close_editor")
finally:
    if os.path.exists(os.path.join(tmp, "agent.json")):   # stopped part way: close the test's editor
        try:
            rpc("tools/call", {"name": "close_editor", "arguments": {"discard_unsaved": True}})
        except Exception as e:
            print("could not close the editor:", e)
    server.stdin.close()
    server.wait(10)
    if opts.keep:
        print("scratch folder:", tmp)
    else:
        time.sleep(1)
        shutil.rmtree(tmp, ignore_errors=True)

print(f"\n{'FAILED: ' + str(len(failures)) if failures else 'MCP test passed'} ({calls} calls)")
sys.exit(1 if failures else 0)
