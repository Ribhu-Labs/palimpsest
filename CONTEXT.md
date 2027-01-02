# Context

The project's words. Agents use these words with these meanings in code,
Issues, PRs and documents. `VISION.md` governs where this file differs.

## Parts and people

| Word | Meaning |
| --- | --- |
| core | The Rust library that holds all game truth and runs every simulation. Has no game engine in it. |
| client | The Godot front end. Shows the core's world and sends player commands to it. Holds no game truth. |
| binding | The crate `crates/godot`, which gives the core to Godot as one class, `Core`, which is one game. Calls the core, converts values, writes and reads the file of a save, reads `narrator.toml` for the provider, and beside the game keeps only how many differences its load found, and, until the game next changes, what is near the player, and, until the client takes it, what the steps told of a fight ([ADR 0015](docs/adr/0015-godot-binding-and-headless-tests.md), D8). |
| narrator | A language model reached through one interface in the core. Proposes; never decides. The game works without it. |
| provider | One implementation of the narrator interface: an HTTP endpoint, or the recorded fake used in tests. |
| editors | The local web app for GMs and modders: pack editor, generator preview, universe inspector, graph views. Built on the core. |
| mod | A content pack that is not part of the base game. Same format and loader as every pack. |
| GM | The game, quest and world designer. Writes content packs before play; never acts during play. |
| player | The one human playing. |
| milestone | One numbered stage of `VISION.md`, built by one teamflow run. |

## The universe

| Word | Meaning |
| --- | --- |
| setting | One game, made from a set of content packs. Has its own saves. |
| realm | A separate universe within one setting, with the shared timeline and save. The root of the path ID hierarchy. |
| system | A star system within a realm. |
| system grid | How many cells a realm has along each side of the flat lattice of its generated systems: the `system_grid` of its `realm` record. Every cell holds one system. A realm without it has no generated systems ([ADR 0019](docs/adr/0019-generated-systems.md), D2). |
| body | A star, planet, moon, station or asteroid field within a system. |
| environment | What a body is like at its surface, for life: pressure, oxygen, temperature, radiation and toxicity. A pack gives it to a body of its own, and the generator `system` to each body that it makes ([ADR 0019](docs/adr/0019-generated-systems.md), D13). A body without one is harmless ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md)). |
| biome | One of six kinds of place on a body with wildlife, by latitude and by height, each with a temperature that follows from the body's environment. Computed, never stored ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), W2). |
| species | A kind of animal of a body, not one animal and not a population: its body plan, size, diet, behaviour, speed, density, biomes, proportions and colour. Generated in a slot of the body, or a `species` record of a pack ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), W4 to W6). |
| herd | The animals of one species that live in one region. Their number follows from the game time, and of a hunted herd also from what its last kill left and when, which is stored. Its ID is that of the region plus `herd-` and the slot of the species, and it is no entity ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), W7 and W8). A `herd` is also one of the behaviours of a species, which says how its animals live. |
| animal | One of a herd: an entity, whose ID is that of the herd plus a number, one of the lowest numbers that have not been killed, as many as the herd has. Computed, never stored; `Core::nearby` gives those near the player ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), W8 and W9). Near the player it can flee, hunt and attack, which is live state and not stored, but for the hurts of the player (N1 to N7 there). |
| region | A part of a body's surface. |
| region grid | How many regions a body has along each side of each of its six faces. |
| site | A place within a region: a settlement, ruin, cave, wild area or anomaly. |
| anomaly | A site that leads to another anomaly, which can be in another realm. Made by packs, never by a generator. The other one need not lead back ([ADR 0012](docs/adr/0012-realms-and-anomalies.md)). |
| ship | What the player flies, built of modules. A `ship` record of a pack describes it; its ID is directly under a realm, so it does not change when the ship moves. A setting has at most one in milestone 2 ([`record.rs`](crates/core/src/record.rs) has the fields). |
| aboard | The player in the ship while it is flown. Aboard means flying: a take-off puts the player aboard and a landing sets them down, and no other command boards or leaves a ship ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D11 and D16). |
| jump | The drive taking the ship to another body, in game time and with the player aboard ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D24). The command is `JumpTo`. `Core::jump()` is the player's hop, another thing with the same name. |
| fuel | What the tanks of the ship hold, in whole units. A jump between systems takes one for each light year, and the tanks fill by themselves ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D36 and D38). |
| landed | The ship standing at a site, with nobody aboard ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D13). Not the event `Landed`, which is the player coming down from a jump or a fall. |
| landing place | Where a landing at a site puts the ship (`Core::landing_place`). |
| bay | A place for one module of a ship, counted from 0 at the front. A ship's record says how many it has, and they are filled from the front without a gap ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D30). |
| refit | Putting a module in a bay of the landed ship, or taking one out, at a settlement, for the prices of the module kinds. The command is `Refit` ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D30 to D34). |
| module | A part of a ship, in one of its bays. What a module is, such as an engine, is its module kind: a definition that a `module_kind` record gives, with a plain name as its ID. |
| frame | A coordinate space (realm, system, body or surface) with 64-bit coordinates, nested in its parent. The frame of a system holds that of every body in it, also of a moon, and the frame of a body holds the surface frames of its regions. The frame of a realm holds the places of its systems, in metres, and a distance there is a straight line ([ADR 0019](docs/adr/0019-generated-systems.md), D4). |
| on rails | Moving by a formula of game time (orbits, rotation), never by stepping a simulation. |
| epoch | Game time 0, the start of the game. Where a body is then is part of its orbit. |
| axial tilt | The angle between the north pole of a body and the third axis of the frame of its system. Not the angle to the plane of its orbit ([ADR 0007](docs/adr/0007-frames-and-celestial-motion.md), D1). |
| sky | What a place of the player has around it at a game time: each other body of the system, with its direction along east, north and up of the player's region (for a ship at a body without regions, of the player's place), and its angular radius. Bodies below the horizon are in it. |
| floating origin | The client's practice of rendering around the player, moving the world instead of the camera far from zero. |

## State

| Word | Meaning |
| --- | --- |
| content pack | Authored data written by the GM. Read-only at play time. Applied in load order: records merge field by field, and of pieces a whole file wins. |
| load order | The order in which a setting's packs apply: each pack after its dependencies, and otherwise as the setting lists them. |
| record | One entry of a content pack, with a type and an ID. Describes an entity or a definition, such as an item kind. Packs that have the same record are merged field by field. |
| item kind | What an item is, such as a hand lamp. Defined by a record; its ID is a plain name. |
| plain name | A name with the form of one path ID segment: `hand-lamp`. The ID of a definition, a pack or a setting. |
| generator | A function that makes part of the world from a seed. Has a name and a version. |
| generator set | The generators in use, by name. One can be replaced by another with the same name. |
| layer | One of three sources of an entity's state, each overriding the one before: generated, authored, saved. |
| entity | Anything in the world with an identity: body, region, building, NPC, animal, item, ship, quest, faction, market. |
| path ID | An entity's ID, made from where it sits in the hierarchy, for example `gen:/prime/sol-7/planet-3/region-12/site-3/tavern/table-2`. |
| parent | Three things. In a path ID: the step above, which never changes. Of a site, building, container, item, resident, vehicle, ship or animal: what it is directly in now (`Entity::parent`, `Core::contents`), a region, site, building or container, the line for a vehicle, the herd for an animal, the site where the ship is landed, or that site's region once the world no longer has the site, or the region under it while it is flown, the player for an item that they carry, or the body for a promoted item or a ship where the world no longer has the region, and the site for a resident on the way between home and work. The fact of a drop has the one that the item was dropped in (`Dropped::parent`), and that of a throw the one that it landed in. That of an item in the air is the region under it. The ID of an item does not follow it when it is moved, so this can differ from the step above. In the record of a body: the body that it goes round, if there is one; the step above in its ID is the system. The parent of a frame is none of these, but the frame that it is nested in ([ADR 0007](docs/adr/0007-frames-and-celestial-motion.md), D1). |
| position | A point on a body: the body's path ID, and three coordinates in metres from its centre, along axes that turn with it. Of a body itself: where its centre is in the frame of its system, or from the body that it goes round. That is computed, never stored. Of a system: its place in the frame of its realm, in metres. |
| slot | The named place a generator gives an entity within its parent. Part of a generated path ID; never a spawn order number. |
| decision | A choice made by the player, an NPC, the narrator or a simulation rule. |
| macro state | Markets, production, factions, relations, territory, laws, settlements, populations, the transport network, and NPCs' own lives, relationships, memories and goals. The only state that NPCs, the narrator and simulation rules change. |
| fact | A stored record of a decision or its outcome, with its cause. |
| cause | Who or what made a fact: the player, an NPC's path ID, the narrator, or a simulation rule. |
| fact log | All facts in order: the universe's history. |
| command | What a caller asks the core to do for the player, such as a teleport, a wait, a take, a drop or a consult. What is stored of a game changes only by its start, by commands, by the live steps that reach a whole game hour, the deadline of a consult or the arrival of a ride, or in which a thrown item lands, an attack kills, an animal hurts the player, what harms them changes or they die, and by an answer of the narrator to a consult. A command works, and the fact log then holds what it did, or it fails and adds nothing of its own. Either way the commit of the live steps before it comes first. With no other fact between them, two waits are one fact, and a move, such as a teleport or the use of an anomaly, can take an earlier move out of the log, as an `endured` can an earlier one ([ADR 0005](docs/adr/0005-core-api-facts-and-state.md), D13). |
| event | What the core says that a command, a live step or an answer of the narrator made happen. Not stored. |
| replay | Applying a fact log to a new game with the same setting and seed, which gives the same state again. |
| state hash | A hash of what a save of the game would store now, but for the fact log and what the header says of the format, the setting and the generators: the seed, the time and the stored state, with the live steps since the last commit, and the ride while there is one, which a save has in its fact log alone. Tests and tools compare two games of one setting by it. |
| save | What is stored of one game, as lines of JSON: a header, the state of the player, of each promoted entity and of each market that a macro tick has changed, the suspended lines, the demand shifts, the player's purse, the hunted herds, the dead residents, and the fact log. Loading it gives the same game, with the player at rest: how fast they fall is not stored, nor how a thrown item flies, nor how fast the ship flies and how it is turned, nor where an animal that acts is, nor what a target has lost: a load ends a fight, and an attack that no step has resolved. Of an open consult it has the fact alone. If a generator or a pack has changed since, the load keeps the facts, the promoted entities, those markets, the suspended lines, the shifts, the purse, the hunted herds and the dead, and its report says what differs ([ADR 0006](docs/adr/0006-save-format.md); [ADR 0008](docs/adr/0008-live-level-and-gravity.md), Consequences). |
| load report | What a load says of the differences between a save and the world that it is loaded into: generators and packs that are not those in its header, and a player, a body under the player or a parent of a promoted item that this world does not have. No error, and not stored. The lines of the second kind come back at every load until the game or the world changes ([ADR 0006](docs/adr/0006-save-format.md)). |
| carried | With the player, and not in a place of its own. An item is so from when the player takes it until they drop it, throw it or use it up. One in the air is not, but the stored state, and so a save, has it as carried until it lands. |
| throw | The player sending a carried item flying, at a heading and a pitch. Input, like a jump; where the item lands is a fact ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), T1 to T5). |
| attack | The player striking with a carried weapon or with none, at a heading and a pitch, which the next live step resolves. Input, like a throw; what it kills is a fact, and what it only wounds is not stored ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), C1 to C5). An animal that hunts attacks too, in its reach, by a rule and no input (N5 there). |
| weapon | An item whose kind has a `damage`: one used close up, or one that is `ranged` ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), C2). |
| use | The player using up a carried item whose item kind feeds, waters or heals them. It is then nowhere in the world ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), D8). |
| condition | The player's health, its ceiling, hunger, thirst and fatigue at a game time, what each harm takes from them, and whether they are dead. Computed from the facts of use, sleep, exposure and hurts and the time since, never stored. The needs lower the ceiling and never kill ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), D6, D7 and E4). |
| harm | What an environment takes from the health of a player: a lack of oxygen, temperature, radiation and toxins. A carried item whose item kind protects against it, a building (but not on a ride), and the ship while the player is aboard keep it off. The fact `endured` says from when on what harms ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), E1 to E3). |
| death | The player with no health left, which a harm or the hit of an animal brings. After it only a load goes on ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), E5). |
| touch | A player fact that changes an individual entity's state. Looking is not a touch. Only the player touches. |
| promotion | Copying a touched entity's full state into the save, so that no change of a generator or a pack can change it. The kill of a resident copies their home, work and shift. A kill of an animal promotes nothing: a herd is a population, which is macro state, and its `herd` line is stored macro state ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), C6 and C7). |
| compaction | Merging aged minor facts not caused by the player into summaries, to bound save growth. |
| derived consequence | A result computed from facts by a rule when needed, never stored. |

## Simulation

| Word | Meaning |
| --- | --- |
| game time | The time in the game's world, from its start. Only waits and live steps make it pass. |
| time unit | The smallest step of game time. 60 are one game second. |
| standard day | 86,400 game seconds, whatever the body. |
| live | The simulation level of entities near the player: updated every frame. |
| live step | One step of the player's motion: walking, jumping and falling for 1/60 s, in which 24 time units of game time pass, what they threw flies on, and an attack is resolved. On foot, and not on a ride, the animals near the player act, and those that hunt attack ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), N1 to N6). Aboard the ship it flies the ship instead, and the player with it ([ADR 0020](docs/adr/0020-ships-flight-and-the-drive.md), D19 and D22). On a ride it takes the player along with the vehicle ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D36). The client asks for one on every physics frame. The one in which the clock reaches a whole game hour or the deadline of a consult also makes a commit, and then runs the macro tick or the fallback, and the one that reaches the arrival of a ride makes a commit and the arrival. One in which a thrown item lands, an attack kills, an animal hurts the player, what harms the player changes or they die makes a commit too. Not stored ([ADR 0008](docs/adr/0008-live-level-and-gravity.md)). |
| commit | Making facts of the live steps since the last commit: a wait for the time that they took, and, but on a ride, a move to where the player is now. The core does it before a command, in the live step that reaches a whole game hour, the deadline of a consult or the arrival of a ride, or in which a thrown item lands, an attack kills, an animal hurts the player, what harms them changes or they die, and in a `Core::pump` that finds the answer to the open one. A save has those facts too, and the running game does not change. Not the commit of git ([ADR 0008](docs/adr/0008-live-level-and-gravity.md), D9 to D11). |
| macro tick | One step of the macro level: notable NPCs, traders, markets, factions, settlements and the transport network, at every whole game hour, in every realm of the setting. It has a rule for markets ([ADR 0010](docs/adr/0010-macro-tick-and-market.md)) and one for the lines that a market supplies ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D42). |
| lazy | The simulation level of everything else: computed directly from stored state, facts and elapsed game time. |
| notable | An NPC that acts on its goals at each macro tick. |
| resident | An NPC that follows a schedule and is computed lazily. An entity of a generated settlement, never stored ([ADR 0009](docs/adr/0009-lazy-resident-schedules.md)). One that the player killed is gone, and the save holds them as they were ([ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), C7). |
| population | A count of people or animals in a place, not individuals. That of a species in a region is the count of its herd (`Core::population`, [ADR 0022](docs/adr/0022-life-wildlife-and-combat.md), W7). |
| schedule | A notable's or resident's daily plan: where it is at each game time. A resident's shift has the way to work and back in it. |
| local hour | The hour of the day at a site, from 0 to 24. It is 12 when the star, the one body of the system without a parent, is highest there. Where a body has no day of its own, it is that of the standard day ([ADR 0009](docs/adr/0009-lazy-resident-schedules.md)). |
| proposal | A structured action the narrator suggests; becomes a fact only if the core accepts it. |
| consult | The player asking the narrator for news at a market. A fact of the player, which is open until its outcome: the proposal that the core accepted, or the fallback. Its deadline is 10 game minutes later. One is open at a time ([ADR 0011](docs/adr/0011-narrator-interface.md)). |
| demand shift | A percentage by which a market uses more or less than its record says, from the outcome of a consult on. In the code and in ADR 0011 also just "shift", which is not the shift that a resident works. The last one of a market holds ([ADR 0011](docs/adr/0011-narrator-interface.md)). |
| transcript | What the recorded fake of the narrator plays in a test: a list of replies, each with the request that it was for, if it is a recording. A fixture, no golden data ([ADR 0011](docs/adr/0011-narrator-interface.md), D8). |
| life | An NPC's home, household and family, job, education, time off, relationships and life events. Macro state. |
| life event | A change in an NPC's life: birth, growing up, graduating, hiring, losing a job, moving, marriage, children, retirement, death. |
| transport network | The lines, stops, vehicles, timetables, fares and capacity that everyone travels by. Macro state. |
| line | One route of the transport network, with its stops, vehicles, seats and fare. A `line` record of a pack describes it, directly under a system or a body, or the generator `line` makes it between the ports of a body ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md)). A line that a market supplies is suspended by a macro tick that finds the market with no stock, and runs again by one that finds stock, or that finds that its record names no market any more: nobody sets out on a suspended line (D42 and D43 there). |
| stop | A site that a line goes to, at its centre. Not a station, which is a kind of body. |
| port | A settlement of a body that generated lines join. A body has a few at most, chosen among its settlements with the generator `port`; computed, never stored ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D17). |
| vehicle | What runs on a line. Where it is follows from the game time, and, while its line is suspended, from the hour that it was; it is never stored. While it is on the ground it is an entity, with a slot under its line. It faces the way that it goes. |
| departure | A vehicle leaving a stop at a time, for the next one. |
| ride | The player on a vehicle, from their boarding to the arrival at the stop of their ticket ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D31 to D37). Where they are follows from the game time, and they are not aboard, which is said of the ship. |
| trip | One journey over the transport network or by own means, with route, time and cost. The core plans it, and the command `Travel` can make it ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D12 and D39). |
| purse | The player's money and the ticket that they hold, as a save has them from the first fact of either on. Money is a whole number of its smallest unit ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D26). |
| ticket | The right to one ride on a line to one of its stops, bought at one of its other stops for the line's fare. One is held at a time, and one for a suspended line gives way to the next ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D27 to D30 and D44). |
| sim-first | The fast-travel flavour where the core computes the trip, runs the elapsed time and resolves what happens on the way. It is the command `Travel`, which leaves the facts of the trip by hand, so the choice of flavour is the client's and no state of the game ([ADR 0021](docs/adr/0021-transport-network-and-fast-travel.md), D39). |
| world-grounded | The fast-travel flavour where fast travel exists only through in-world transport. |
| conflict report | The loader's list of which pack set each field of each record. |
| fallback | The rule- or template-based behavior used when the narrator is unavailable, late or rejected. |
| hydrate | Make engine objects in the client from the core's state. |
| dehydrate | Remove the client object of an entity that is no longer near the player, that the player carries, or that is no longer in the world. The core already has all of its state, so nothing is written back. |
| piece | What the client shows for an entity: a file `pieces/<ID>.glb` of a pack, or a list of boxes made in code. Its ID is the kind of entity that it is for, such as `building/house`, that of a part of an animal, such as `animal/biped-limb`, or that of a module kind of a ship, such as `module/engine`, or what is before the slash, for every ID that starts so. A module that is shown without a file is a box, with its name over it while the player is not aboard, and a module whose kind no pack has has no box ([ADR 0018](docs/adr/0018-assets-of-milestone-2.md), D2). A kind that the kit does not have is shown as a plain box, but a ship as its modules ([ADR 0016](docs/adr/0016-client-rendering-and-floating-origin.md), D6 and "Pieces from a pack"). |
| kit | The pieces that the client has of its own, made of boxes, in `godot/kit.gd`. A file of a pack goes before them. |
| gate | `scripts/gate.sh`: the checks every PR passes before merge. A PR must also pass the base gate. |
| release package | The archive that `./scripts/release.sh` makes of one commit: the exported client, the editors, the packs and settings, licence texts and notices, and the source of that commit, for a person to use without a build ([ADR 0017](docs/adr/0017-release-package.md)). The owner publishes it. |
| base gate | `scripts/base-gate.sh`: main's check of every PR, run by CI after the PR's own gate. Compares the PR with main, and runs main's gate against the PR if `scripts/` or a `tests/acceptance/` directory differs from main's. |
| acceptance test | A test in `tests/acceptance/` that proves one acceptance criterion of a milestone by driving a public surface the way a player or a modder would. Once on main, it changes only by the owner's decision. |
| client session | A run of the Godot project by a script, without a person. The script plays, checks what it gets, and quits. It prints the line `SESSION-OK` when all its checks held. The gate's step `client sessions` runs every `godot/tests/session_*.gd`, and the acceptance sessions have a step of their own ([ADR 0015](docs/adr/0015-godot-binding-and-headless-tests.md), D4 to D6). Elsewhere the word "session" alone can mean something else, such as that of a browser. |
| golden data | Data recorded earlier that tests compare with, in files under `golden/`: generator hashes, and the sample saves of each save format ([ADR 0006](docs/adr/0006-save-format.md), D7, says when a format gets another one). Append-only by line. |
