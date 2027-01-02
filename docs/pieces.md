# Pieces: how one is ordered, made, judged and changed

A piece is what the client shows for an entity: a file of a pack, or boxes made in code where no pack
has one. This document takes a piece from a wish to the game and says how it is changed later. It
covers the kinds of milestone 1: sites, buildings, containers, items and residents, and of milestone 2
the parts of animals and the modules of ships. What is decided for the new kinds of milestone 2 is in
[ADR 0018](adr/0018-assets-of-milestone-2.md), and each comes into this document with the Issue that
lets a file show it.

Read two parts of [VISION.md](../VISION.md) first: "Original work only" and "Visual language:
NASApunk". The words used here are in [CONTEXT.md](../CONTEXT.md). Why the client reads a piece as it
does is in [ADR 0016](adr/0016-client-rendering-and-floating-origin.md), "Pieces from a pack".

Pieces are made on a Mac, and nobody has followed this document there as it stands. "Seen on the Mac"
means the report of whoever made the first piece, a locker, on 2026-12-24 (PR #205).

## What there is and what is missing

Nobody keeps a list. The game wants a file for each kind that [godot/kit.gd](../godot/kit.gd) has
boxes for, and what there is lies under `packs/<pack>/pieces/`. A client session prints both after its
checks. On Linux, after the setup of [README.md](../README.md):

```sh
./scripts/godot-session.sh res://tests/session_pieces.gd
```

On a Mac, after "Build and open the client" of [mac.md](mac.md#build-and-open-the-client), it is the
first block of [Run one session by hand](mac.md#run-one-session-by-hand), with this session in place of
the one that it names. The lines stand above `SESSION-OK`. They come only if every check held;
otherwise the session says what is wrong. With one trial piece, for houses, they look
like this:

```text
animal: boxes
building: boxes
building/house: demo/pieces/building/house.glb, 5504 bytes, 48 triangles
container: boxes
item: boxes
module: boxes
resident: boxes
site: boxes
vehicle: boxes
```

`boxes` means that no pack has a file for that ID, so the client shows the boxes of its kit. A more
exact ID has a line only if it has a file. If more than one pack has the file, the line names the one
that the client shows. A pack that the demo setting does not list counts too, and for the same ID a
file of the demo's packs goes before its file. The demo itself does not show such a pack. A line that
names a file means that the file and its name are good, not that the world of a game has an entity of
that kind.

The last frames of the same session show all of these side by side, in the order of the lines, next to
a post of 1.8 m and in light like the client's by day. On Linux the skill
[verify](../.claude/skills/verify/SKILL.md) writes them, with this session in place of the one that it
names. For a Mac the commands are in [mac.md](mac.md#run-one-session-by-hand). On Linux the
architect and the quality reviewer of PR #205 looked at this picture (the review of 2026-12-26 on that
PR). For a Mac that look is open as #228. The session checks by numbers that the post and every piece
stand on the ground, beside each other and in the camera's view.

What is ordered is the open Issues in the form below. Which piece comes next is the owner's choice.

## Order a piece

An order is an Issue on the Forgejo forge, for the agent on the owner's Mac. The owner asks for it, and
for the kinds of milestone 2 the run may file it too
([ADR 0018](adr/0018-assets-of-milestone-2.md), D9). For a piece that the owner asks for directly on the
Mac no Issue is needed. No unit of the run takes an order. A kind is ordered only once the
[tables below](#the-rules-of-a-piece) have it; the row `item` of the size table covers every item kind,
so a new one can be ordered once its record is on `main`.

It has only what is special to this piece. Say one thing where one is meant. What is left open on
purpose is said to be the maker's choice.

```text
Title: Make the <name> piece: <pack>/<ID>

Rules, steps, check and sending: docs/pieces.md.

- Who does it: the agent on the owner's Mac. No unit of the run takes this Issue.
- Pack and ID: <pack>, <ID>
- What it is: <one sentence>
- What a player must see from 5 m away: <what it is for, which side is the front>
- Parts and colours: <each part, with a colour of the palette>
- The maker's choice: <what is left open, or: nothing>
- What it must not have: <...>
- Tighter limits: <a smaller size or fewer triangles than the table allows, or: none>
- What it replaces: <the boxes of the kit, or which file>
```

## The rules of a piece

**Where and which name.** `packs/<pack>/pieces/<ID>.glb`. The pack is the one that the order names, or
else `demo`. The ID is the kind of an entity: `pieces/building/house.glb` is for houses,
`pieces/building.glb` for every building that has none of its own. Small letters, digits and single
hyphens, exactly as in this list:

| ID | Shown for |
| --- | --- |
| `site`, or `site/settlement`, `site/ruin`, `site/cave`, `site/wild`, `site/anomaly` | the marker in the middle of a site |
| `building`, or `building/house`, `building/workshop`, `building/store`, `building/ruin`, `building/shelter` | a building |
| `container` | a locker in a building |
| `item`, or `item/breaker-bar`, `item/cable-spool`, `item/hand-lamp`, `item/patch-kit`, `item/pressure-suit`, `item/ration-pack`, `item/rivet-driver`, `item/seal-gauge`, `item/water-flask` | an item |
| `resident` | a resident |
| `animal`, or `animal/biped-trunk`, `animal/biped-head`, `animal/biped-limb`, and the same three for `quadruped`, `hexapod` and `winged`, or `animal/winged-wing` | a [part of an animal](#parts-of-animals) |
| `module`, or `module/cockpit`, `module/landing-gear`, `module/fuel-tank`, `module/jump-drive`, `module/engine`, `module/heavy-engine` | a [module of a ship](#modules-of-ships) |
| `vehicle`, or `vehicle/tram`, `vehicle/train`, `vehicle/bus` | a vehicle of a line |

An item kind and a module kind are records of a pack, so a new pack can have more, and `vehicle/shuttle`
and `vehicle/ferry` are kinds where a pack has such a line. The market has no
piece yet: do not make one before this list has it. A ship as a whole has none: it is its modules.

Only the `.glb` files and the `.json` of each lie in `pieces/`, no hidden file and no link: look for a
`.DS_Store` before you commit. The directory is called `pieces`, in small letters. A Mac also finds
`Pieces` and Linux does not, so the check refuses a pack that has it in another case. It refuses a
wrong name too, also one after the slash:
[session_pieces.gd](../godot/tests/session_pieces.gd) asks the core for the kinds of the settings under
`settings/` that list the pack (`_kinds` and `_fault_of_a_piece` there). So a pack that no setting lists
can have only the IDs without a slash.

**Format.** One binary glTF 2.0 file (`.glb`) with everything in it. Not `.gltf`, `.blend`,
`.fbx`, `.tscn`, `.tres` or any other: some of them can hold a script or start a program. No
extension of glTF (no compression, and materials left at plain colour, metallic and roughness),
no animation, skin, morph target, camera or light. No images: a piece has plain colours only.

**Units and axes.** Metres, +Y up. The front is +Z, as glTF has it. The game turns what has a
direction, such as the ship: its +Z points where the nose of the ship points and its +Y where the
top of the ship points, which is away from the body while the ship is level, so its +X is on the
ship's left ([ADR 0018](adr/0018-assets-of-milestone-2.md), D10). A module turns with its ship, so it
has +Z to the ship's nose and +X to its left. Animals have a direction too, and so a part of an animal
has +Z to the animal's front and +X to its left. A vehicle has +Z to the way that it goes and +X to its
left. No other kind in the table above has a direction: for a piece of one of them +X is east and +Z
is south.

**Origin.** (0, 0, 0) is the entity's place on the ground: the middle of the base. The ground is
not flat, so a building and a vehicle may go down to 0.5 m below it. Of a part of an animal it is the middle of
the part ([Parts of animals](#parts-of-animals)), and of a module of a ship the middle of its base
([Modules of ships](#modules-of-ships)).

**Size.** Inside this box, in metres, transforms of the nodes included. The walls that a player
sees stop nobody: nothing collides.

| Kind | x, from the middle | z, from the middle | y | Triangles |
| --- | --- | --- | --- | --- |
| site | 2 | 2 | -0.5 to 0.1 | 2,000 |
| building | 4.5 | 4.5 | -0.5 to 6 | 5,000 |
| container | 0.7 | 0.7 | -0.1 to 1.2 | 1,000 |
| item | 0.3 | 0.3 | -0.05 to 0.6 | 500 |
| resident | 0.5 | 0.5 | -0.05 to 1.9 | 2,000 |
| animal | 0.5 | 0.5 | -0.5 to 0.5 | 500 |
| module | 1.5 | 1.5 | 0 to 3 | 3,000 |
| vehicle | 1.5 | 6 | -0.5 to 4 | 5,000 |

Of `module/<kind>` the box is not that of this row but the `size` of the kind's record
([Modules of ships](#modules-of-ships)); the triangles are.

A corner may lie exactly on a limit. The check allows 1 mm more on each side, because a number is
rounded when a node moves it. Do not build into that millimetre.

**Pieces can stand in each other.** Lockers and items get random places in a building, and nothing
keeps them apart. So two lockers can overlap, or a locker can hide an item. That is known and no
fault of a piece. Keep what sticks out at the sides, such as grips, short: each centimetre makes it a
little more likely. Generated buildings do not overlap: at the full size 1 m stays between two.

**A building stays open, with its floor no higher than 0.05 m.** What lies in it is an entity of
its own and has to be seen and reached. It can lie up to 5.5 m from the middle along x and along z,
or wherever a pack or the player puts it, so also outside the piece. Every building has the same
piece size whatever its record says.

**Limits of a file.** 4 MiB, 64 nodes, 16 parts of meshes (primitives), 8 materials. The client
also refuses a file with more than one scene or a node outside of it, more than 64 KiB of JSON, an
accessor with more than 65,536 entries, more than 65,536 corners or `indices` in all, or a key
`extras` in its JSON. Blender writes that key for custom properties, so export without them. A mesh
is a plain list of whole triangles: no lines, points, strips or fans. A corner has only `POSITION`,
`NORMAL`, `TANGENT`, `TEXCOORD_0`, `TEXCOORD_1` and `COLOR_0`. All text in the file is plain ASCII,
the names of objects and materials too, and has no zero character. The client refuses the file
otherwise.

The session also wants at least one triangle in a piece. The client does not ask for one.

All pieces of the repository together: 64 MiB. Every version stays in git's history for ever and
goes to the GitHub mirror, so send a piece when it is done, not each try. The numbers are our
judgment, not measured.

**Colours.** The palette of [godot/palette.gd](../godot/palette.gd). glTF wants linear numbers:

| Colour | sRGB | `baseColorFactor` |
| --- | --- | --- |
| warm white | `#F2EFE6` | 0.8879, 0.8632, 0.7913 |
| light grey | `#C9CCCF` | 0.5841, 0.6038, 0.6240 |
| graphite | `#2E3033` | 0.0273, 0.0296, 0.0331 |
| bare metal | `#8A8D91` | 0.2542, 0.2664, 0.2831 |
| safety orange | `#F26A1B` | 0.8879, 0.1441, 0.0110 |
| signal yellow | `#F5C400` | 0.9131, 0.5520, 0.0000 |
| deep blue | `#123A6B` | 0.0060, 0.0423, 0.1470 |
| space black | `#050608` | 0.0015, 0.0018, 0.0024 |

Hulls are white and grey; orange and yellow are accents.

**Original work.** No name, shape, logo or texture from any game, film or product, and none as a
prompt for a tool. No model, texture or font from a library or a shop, also a free one: the vision
wants original work, and it would bring a licence.

**Where it comes from.** Beside each `.glb` a text file of the same name, such as `house.json`,
because no diff shows what is in a `.glb`:

```json
{
  "made": "2026-12-28",
  "tool": "<program and version, and the model that drove it or made the shape>",
  "inputs": "none, or what went in and who made it",
  "terms": "<under which terms the tool gives its output, with a link; they have to let this repository hold the piece and publish it under its licence>"
}
```

The file has just these four texts, and none is empty. Any `inputs` but `none`, also that of a piece
shaped by hand, stops `scripts/release.sh` (its case is "a piece with inputs, which may need a licence" in
`scripts/test-gate-tests.sh`), and the Issue that adds the first such piece has to decide what the script
does then ([ADR 0017](adr/0017-release-package.md), D8).

No name, account or path of a person in it or in the `.glb`: the mirror carries both. The script that
makes the piece, if there is one, comes with it, as `art/<pack>/<ID>.py`. A `.blend` stays on the Mac.

`terms` says for each tool what holds, where that stands, and that this repository may hold the piece
and publish it under its licence. This was enough for the first piece, by the reading of the research
team, which is no legal advice:

> Blender: its GPL applies to the program and not to the artwork made with it,
> https://docs.blender.org/manual/en/latest/getting_started/about/license.html. Claude: Anthropic
> assigns its rights in the output, if any, to the user, under
> https://www.anthropic.com/legal/consumer-terms (section 4) and
> https://www.anthropic.com/legal/commercial-terms (section B). Neither forbids to publish it here.

The quoted text leaves a condition out: by the research team's reading of 2026-12-26 (#265), which is no
legal advice either, both of Anthropic's terms assign those rights only subject to compliance with the
terms. Nothing here says that the condition is met. The `terms` of a next piece made with Claude names
it. For the rest, a next piece made with the same tools can use the same text, if whoever makes it opens
the links again.

**Audio.** Agents may make it, but nothing in the game plays a sound before the audio hooks of
milestone 4, so it has no place, name or format yet. Keep it on the Mac.

## Parts of animals

Species are generated, so no file can exist for each. The client builds an animal from parts, by the
numbers of its species: its size, which is how long its trunk is, and its girth, limb length and head
size ([ADR 0018](adr/0018-assets-of-milestone-2.md), D11). The ID of a part is
`animal/<body plan>-<part>`.

| Body plan | `trunk` | `head` | `limb` | `wing` |
| --- | --- | --- | --- | --- |
| `biped` | 1 | 1 | 2 | none |
| `quadruped` | 1 | 1 | 4 | none |
| `hexapod` | 1 | 1 | 6 | none |
| `winged` | 1 | 1 | 2 | 2 |

**A file of a part is 1 m in each direction,** about its middle, and the client stretches it to the
size that the part has in a species, by another measure in each direction. So a shape has to stand
being stretched. Its colours are not shown: the whole animal has the one colour of its species. All
the limbs of an animal show one file and both wings show one file, none of them mirrored.

**Joints.** Code turns a limb and a wing as the animal goes; a file has no joint in it.

- A limb hangs from its joint, which is the middle of its top face, and swings forth and back. The
  limbs stand in pairs under the trunk.
- A wing sticks out from its joint at the side of the trunk and flaps up and down. The joint is the
  middle of that face of the wing which is toward the trunk: -X for the left wing and +X for the
  right one, so both ends have to look right.

The sizes and places are in `_make` of [godot/wildlife.gd](../godot/wildlife.gd). In the row of
`session_pieces.gd` a part stands with its middle on the ground, so half of it is under the ground.

## Modules of ships

A ship is shown as its modules in a row, the first in front, and a pack's record of a module kind says
how large one is: `size`, in cells of 3 m along the ship's right, forward and up. So a file of
`module/<kind>` is at most that wide along x, that long along z and that high. With `size = [1, 2, 1]`
that is 1.5 m from the middle along x, 3 m along z, and 0 to 3 m along y.

A file `module.glb` is for every module kind that has no file of its own, so it has the box of one cell,
which every module has room for.

- Its origin is the middle of its base, where the box of the kit has it. Nothing goes below it.
- The front is +Z, to the ship's nose. The modules of a ship touch: the +Z side of one meets the
  module in front of it.
- A file has no name on it, so its shape has to say what it is. Its colours are shown.

## Shared measures

So that pieces look as if they belong together. This is the research team's first judgment, and the
owner can change it.

| What | Measure |
| --- | --- |
| A person; eyes; a door | 1.8 m; 1.7 m; 1.0 by 2.1 m |
| Edges | bevel of 0.01 to 0.02 m, one segment |
| Panel seams | 0.01 m wide |
| Handrails | 0.04 m thick, at 1.0 m on a building |
| Paint, all colours of the palette but bare metal | metallic 0, roughness 0.7 |
| Bare metal | metallic 0, roughness 0.4 |
| Safety orange | what a hand grips or a person must find |

Metallic is 0 everywhere because the client has no surroundings to mirror: `godot/sky.gd` has one
background colour and one ambient light. A metallic surface would be nearly black (from knowledge of
Godot, not seen). With metallic 0 no part of the locker turned black in the client's light and
background (seen on the Mac).

## Make it with Blender

These steps and the export call worked as written in Blender 5.2.6, and the file had no extension of
glTF (seen on the Mac). In another version nobody has seen them. If one does not fit yours, do what
gives the same file, and say so in the PR.

1. Work in a folder outside the clone. A `.blend` stays there.
2. Drive Blender by a Python script, so that the shape can be made again (see
   [The script](#the-script)). Note what `blender --version` prints. `--factory-startup` opens a scene
   with a cube, a camera and a lamp: delete them first.
3. Blender is Z up: 1 unit is 1 m, height is Z, the front is -Y. The exporter turns that into +Y up
   with the front at +Z.
4. Give each material a Principled BSDF with only base colour, metallic and roughness set. Take the
   three numbers of the column `baseColorFactor` as they are: Blender wants linear numbers too. Set IOR
   to 1.5 and the specular level to 0.5, or the exporter may write an extension of glTF, and those are
   refused.
5. Join everything into one object, apply location, rotation and scale, check that the normals point
   outward, and select only that object.
6. Export. `out` is where the `.glb` goes (see [The script](#the-script)). `export_animations`,
   `export_skins`, `export_morph` and `export_texcoords` are on by default, so they have to be turned
   off. If your version does not know one of the names, leave that one out and say so:

   ```python
   bpy.ops.export_scene.gltf(
       filepath=out, export_format="GLB", use_selection=True, export_apply=True, export_yup=True,
       export_animations=False, export_skins=False, export_morph=False, export_texcoords=False,
       export_cameras=False, export_lights=False, export_extras=False,
       export_draco_mesh_compression_enable=False)
   ```

7. Render at least three pictures: the front from 5 m away at 1.7 m eye height, a view from close
   above, and the back. Look at them. Change what does not look right, then export again.

If Blender always writes something that is refused here, do not edit the file by hand: say in the PR
what it is. The research team then decides about the rule.

## The script

The script that makes the piece is its source, and is kept in the repository as `art/<pack>/<ID>.py`,
for example `art/demo/container.py`. It is one file, with no name or account in it and no path of your
machine. It downloads nothing, and this runs it:

```sh
blender --background --factory-startup --python <file>
```

Let it write into the folder in which you run that command, for example with
`out = os.path.abspath("container.glb")`, as `art/demo/container.py` has it (seen on the Mac).
Then copy the `.glb` into the clone.

With it the piece can still be changed if the Mac is lost, and a reviewer can read it, which nobody can
do with a `.glb`. It lies outside `packs/`, so it goes to no player. The script of the locker made the
same bytes when it was run again on the same Mac and in the same Blender (seen on the Mac). Nothing
here relies on that.

A `.blend` is not kept: it is binary, each version would stay in git and on the public mirror for ever,
and it can hold paths of the machine that saved it (from knowledge of Blender). A piece that was shaped
by hand has no script. Its `inputs` then says so, and its `.blend` is only as safe as the Mac's own
backup.

## Check it and send it

**See and check it.** Run the first block of [Run one session by hand](mac.md#run-one-session-by-hand)
with `res://tests/session_pieces.gd`. CI runs the same check, and only it says whether a file is good.
The second block there writes the picture of the row, which has every piece. Then start the client to
see the piece in its place. The client reads a file only when an entity of its kind is within 200 m,
and that of a module when a ship with such a module is, and no locker stands at the start of the demo.
So a view without the line `Pieces` does not mean that a file is good. If the client refuses one, it shows the boxes as before, and the line says why.

**What the session does not check.** Check in Blender that all faces point outward. Search the files,
the script too, for your name, your account and paths of your machine. Then read the text that
is anywhere in the `.glb`, because the mirror carries it:

```sh
python3 -I -c 'import re, sys
d = open(sys.argv[1], "rb").read().replace(b"\0", b"")
d = re.sub(rb"\\u00([0-7][0-9a-fA-F])", lambda m: bytes([int(m[1], 16)]), d)
runs = re.findall(rb"[ -~]{6,}", d)
for part in dict.fromkeys(p for run in runs for p in re.split(rb"[][{},]+", run)):
    print(part.decode())' <file>
```

It prints every run of 6 or more printable ASCII characters in the whole file, cut at commas and
brackets, and each part once. First come the keys and names of the JSON, then chance text out of the
numbers of the shape. Read it to the end. It does not show a text of fewer than 6 characters that
stands alone, a letter outside ASCII, or a text that is compressed, encoded or cut into pieces. So it
finds what a tool wrote by itself. It is no proof against somebody who hides something.

### Send it

A PR has the `.glb` and the `.json` of each piece, and its script if it has one, and nothing else.

1. Clone from the Forgejo forge, with the owner's own login.
   [.claude/teamflow.json](../.claude/teamflow.json) has the address of the server, `forgejo_url`;
   the page of this repository there shows the address to clone. Never clone from or push to the
   GitHub mirror. No token goes into a file of the repository. An agent pushes its own branch only,
   never `main`, and merges nothing.

   The mirror also carries the author and the committer of each commit. Before the first one, set in
   the clone what may be public: `git config user.name "<name>"` and
   `git config user.email "<address>"`. Without them git can make both up from the account and the
   name of the computer.
2. Make one branch, `art/<short-name>`, from up-to-date `main`. It adds or changes files under
   `packs/<pack>/pieces/` and, for the script, `art/<pack>/`, and nothing else: no other code, no
   `pack.toml` and no record. Pieces are no part of a pack's version. The type `art/` is for pieces
   only. A commit is named
   `feat(packs): <what it adds>`, with a last line `Refs: #<n>` if there is an Issue. Finder can
   leave a `.DS_Store` in any folder, which is no part of the PR: `find . -name .DS_Store -delete`, in
   the root of the clone, removes them.
3. Open a PR on Forgejo to `main`, with the
   [PR template](../.github/pull_request_template.md) filled in: which pieces, with what they were
   made, the session and the pictures that were looked at on the Mac, and under "Not verified"
   that the gate ran in CI only. If there is no Issue, write "No Issue: a piece under docs/pieces.md"
   in place of the line `Closes`. Under "Red/green" write that a piece has no test of its own.
4. The owner then tells the run "review PR #N". The review team reviews it as a PR that the
   implementation team did not open, and merges it. Requests for changes come back to the owner.
   A person sets the goal. Nobody has to approve each piece before its PR (the research team's
   reading of the owner's words, #189).

## Who judges, and how a piece is changed or removed

**The review team** judges the rules, original work, what the order asks, and the terms: the reviewer
opens the links in `terms` and says in the review whether they let this repository hold the file and
publish it under its licence. **How a piece looks is the owner's,** whenever the owner sees it, before or after the merge.
Nobody has to approve it first. "I do not like it" is a new order.

**To change or replace a piece,** send new files at the same paths in a new PR, with the `.json`
written anew. git has the old ones, so no file name has a version, and there is no folder for old
pieces.

**To remove a piece,** remove the `.glb` and the `.json` in a PR, and the script if there is one. The
client then shows the boxes again, or the next file that fits.
