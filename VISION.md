# Vision

Stated on 2026-12-22 by the human owner of the project. The design below was
worked out with the owner in conversation; the decisions in it are made, and
the research team reopens one only by deciding a `needs-discussion` Issue (see
"Precedence").

## In the owner's words

> I enjoy immersive role playing games. [...] How can I architect other
> toolkits, such as Unreal Engine, Godot, or Unity to create a similar
> immersive foundation on which me and others can create role playing
> experiences (world, lore, quests, etc)?

> I would like to build a game world that is a mix of Skyrim and Daggerfall.

> I want to be able to affect the gameworld across the entire map, and maybe
> universes.

> I want to build a game akin to Starfield, while being a mix of Skyrim and
> Daggerfall. I enjoy their self-coined Nasapunk phrase for the visual
> language and colour scheme.
> The game will also be fully fledged. [...] Space flight, life systems and
> Heath management, wildlife, celestial object simulations, economy
> simulation (X4 foundations), gravity, political simulations, base building
> and city building, SkyrimNet-esque LLM-driven consequences for player
> choice, evolved radiant AI quests, NPCs that interact with each other to
> create macro-level changes to the game world.

> I will also add: trading, factions, combat, ship combat

> NPCs change the world space at a macro level, not individual items

> I want to add mod support and editors to the vision as well.
> Simulation-side only.
> Also allow for the team to build fast travel options, both sim-first and
> world-grounded to give the player options to pick their flavour. Also build
> transport options that would reflect how in-universe NPCs would realistically
> travel inside the simulation. Same with work, education, time off,
> relationships, family life, etc.

Verbatim. "Heath" is read as "health". The games named describe kinds of
mechanics and a visual style, not content to copy (see Original work only).

## What palimpsest is

A single-player role-playing game set in an open universe. The player
travels between star systems, lands on planets and moons, walks cities and
wilderness, works, trades, builds, fights and takes sides. The universe runs
on without the player and remembers what everyone in it did.

It is also a foundation: other people build their own settings and mods on
it with content packs and the editors.

It is made of four parts:

- **The core:** a Rust library that holds all game truth and runs every
  simulation. It has no game engine in it.
- **The client:** a front end that shows the core's world in 3D and sends the
  player's actions to it. It holds no game truth. Godot is the client.
- **The narrator:** a language model reached over the network through one
  interface in the core. It enriches the game; the game works without it.
- **The editors:** tools for GMs and modders to write content packs and to
  inspect and test the simulation, built on the core (see Mods and editors).

The name: a palimpsest is a manuscript written over earlier, still visible
layers. The world is built the same way (see State model).

## Original work only

The setting, names, places, characters, factions, lore, text, art, audio,
user interface layouts, ship designs and logos are original. Nothing is
taken from Starfield, The Elder Scrolls, X4 or any other game or mod. Only the
kinds of mechanics, and the general visual style described below in our own
words, are shared.

## Visual language: NASApunk

Near-future spaceflight hardware as engineers would build it: functional,
industrial and lived-in.

- **Forms:** modular hulls and habitats; exposed structure, panel seams,
  fasteners, handrails, hatches; thermal blankets and ceramic tiles; machines
  that show how they work.
- **Colour:** warm white and light grey hulls, graphite and bare metal,
  accents of safety orange and signal yellow, one deep blue; black space.
- **Marking and type:** stencilled labels, serial numbers, hazard stripes,
  condensed sans-serif type, technical callouts.
- **Interface:** reads like an instrument panel: monospaced readouts, thin
  rules, schematic line drawings, few colours, no ornament.

**How art is made.** Agents may make any and all assets, audio included, under
the direction of a human. The game uses procedural geometry, modular kit
pieces made in code, and shaders that apply the palette and materials above.
Every visual piece has an ID, so that art made later, by people or by tools,
replaces it through a content pack without code changes. The research team
records the exact palette, type scale and material set in an ADR.

## The universe

### Structure and scale

- A **realm** holds a galaxy of **star systems**. A system holds **bodies**:
  stars, planets, moons, stations and asteroid fields. A body's surface is
  divided into **regions** and **sites** (settlements, ruins, caves, wilds).
- Most of it is generated. The GM authors key systems, places, people and
  the main story in content packs.
- A second realm exists to prove realms: a separate universe reached through
  a rare anomaly.

### Celestial simulation and gravity

- Bodies move **on rails**: orbits and rotation are computed directly from
  game time (Kepler's laws). Days, nights, seasons, eclipses and the sky
  follow from them. There is no n-body simulation.
- Each body has a gravity that changes walking, jumping, falling and thrown
  objects. In space a ship feels the gravity of the dominant nearby body.
- The core uses 64-bit coordinates in nested frames (system, body, surface).
  The client renders around a floating origin, with the standard Godot build.

### Space flight

- Ships fly under the player's control with flight assistance (the flight
  computer cancels drift unless turned off). Ships take off and land at
  sites; landing and take-off are short sequences that hide the change from
  space to surface.
- Travel between systems is by jump drive. Game time passes and the
  universe's simulation runs while the player travels.
- Ships are modular: the player buys, builds and changes them.

### Transport and fast travel

- **One transport network** carries everyone: shuttles and ferries between
  bodies, trams, trains and buses on the ground, cargo haulers, taxis, and
  private vehicles and ships. Lines have stations, vehicles, timetables, fares
  and capacity. The network is macro state: it is generated from each
  settlement's size, wealth and owner, authored where the GM wants, and
  changed by wars, strikes and shortages.
- **NPCs travel as people would:** on foot, by the network, or in their own
  vehicles if they can afford them. Trips take time and money, and the
  network's state limits them. Residents' trips are computed lazily from the
  network; notables plan theirs at macro ticks.
- **The player** uses the same network: buy a ticket, board, and ride in real
  time or skip the ride.
- **Fast travel, in the flavour the player picks** (a game option that can
  change at any time):
  - **Sim-first:** pick a destination. The core computes the trip by the
    network or the player's ship (route, time, cost, fuel, risk), runs the
    elapsed time, and resolves what happens on the way. An encounter can stop
    the trip and put the player into the live world where it happens.
  - **World-grounded:** fast travel exists only through in-world means: ride
    a line and wait or sleep in your seat, or set a ship's autopilot. Where no
    transport goes, the player travels by their own means.
  - Both use the same route, time and cost computation, so the universe is the
    same whichever flavour the player picks.

### Life

- **Life systems and health** for the player and NPCs: health, injuries,
  oxygen, temperature, radiation, toxins, hunger, thirst and fatigue, all
  driven by the environment of the body they are on. Suits, habitats and
  medicine protect against it. An NPC's death is permanent.
- **Wildlife:** species are generated for each body from its biomes (body
  plan, size, diet, behavior: grazers, herds, pack hunters, fliers).
  Populations are numbers per region that change over time; individuals are
  made only near the player. Hunting and destruction of habitat change
  populations.
- **Combat:** ground combat (ranged and melee) and ship combat.
- **Progression:** skills improve by use.

### Society

- **NPCs** have needs, goals, relationships, memories and schedules. Three
  kinds:
  - **Notable** NPCs (leaders, merchants, rivals, anyone a story needs) act
    on their goals at every macro tick: they trade, ally, feud, marry, plot,
    found businesses and seek office. Their acts change the universe at the
    macro level only (see Who changes what).
  - **Residents** follow schedules and are computed lazily.
  - **Populations** are counts per settlement, not individuals.
- **NPC lives:** every notable and resident has a home, a household and
  family, a job (employer, role, shifts, wage), education (school, training,
  qualifications), time off (leisure places, holidays, pastimes),
  relationships (friends, partners, rivals) and life events (birth, growing
  up, graduating, hiring, losing a job, moving, marriage, children,
  retirement, death).
  - Daily schedules are computed from the life: shifts, school hours, the
    commute over the transport network, errands, time off and sleep.
  - Life events follow from macro state: a closed factory makes unemployment,
    a war takes people away, a boom brings people in. Notables' events happen
    at macro ticks, residents' are computed lazily, and populations change as
    counts by age, occupation and education.
- **Economy**, on the model of X4: goods move through production chains (raw
  materials, refined goods, parts, modules, ships). Mines, farms, factories,
  stations and outposts produce and consume. Each market has stock and prices
  from supply and demand. NPC traders carry goods along routes, and the player
  sees them as ships when near. Shortages, surpluses, wars, piracy and the
  player's actions spread through the network.
- **Trading:** the player buys and sells at markets, hauls cargo, takes
  trade contracts, smuggles contraband, and can own production.
- **Politics:** factions (governments, companies, criminal groups, religious
  orders) hold territory, set laws (bounties, tariffs, contraband) and have
  relations with each other. Their leaders, notable NPCs, decide on war,
  peace, treaties, embargoes, elections and succession at macro ticks. Wars
  change territory and the economy.
- **Settlements** grow and decline with their economy, safety and
  government. A settlement's buildings and layout are computed by its
  generator from its macro state (size, wealth, owner); promoted entities in
  it stay where they are.

### Building

- **Base building:** the player builds outposts from modules: power, life
  support, storage, extraction, production, defense and quarters. Outposts
  join the economy and can have crews.
- **City building:** an outpost can grow into a settlement and a city, with
  districts, services, residents and a government that the player runs.
- What the player builds is permanent.

### Story

- **Authored quests:** the GM's main story and authored quests, from content
  packs.
- **Evolved radiant quests:** quests made from the universe's state and
  history. A shortage makes a supply run, a feud makes a mediation or a
  murder, a war makes contracts, a disappearance makes a search. Templates
  have slots that the world fills, and rules check each quest before it is
  offered (its targets exist and can be reached, and it agrees with
  relationships and canon). Each quest's outcome is a fact.
- **LLM-driven consequences:** NPCs remember what they saw and what they
  heard as rumor. They talk in dialogue made from their memory, personality
  and the world's state. The narrator judges the consequences of player
  choices that the rules do not cover, such as how a faction answers an
  insult to its leader. Rules for the narrator:
  1. **The narrator proposes, the core decides.** It answers only with
     structured proposals from a fixed set of action types. The core checks
     each one against the rules and canon; only accepted proposals become
     facts.
  2. **The game is complete without it.** Every narrator use has a fallback
     made from rules and templates.
  3. **It never stops play.** Calls are asynchronous with time limits; a late
     answer is used only if it is still valid.
  4. **Its outputs are stored as facts,** because they cannot be computed
     again. Loading a save never calls the narrator.
  5. **One interface, many providers.** The first provider is an
     OpenAI-compatible HTTP endpoint: the owner's vLLM instance on port 8000
     of the machine that runs the game. The endpoint and model are
     configuration, not code. Tests use a recorded fake.
  6. **Memory is bounded.** NPC memories come from facts, are summarized over
     time, and have a size limit.

## Mods and editors

Simulation-side only: mods and editors cover the core's data and rules.
Client-side mod tools (meshes, shaders, scenes) are out of scope.

- **Mods are content packs.** The base game, a GM's setting and a modder's mod
  use one format and one loader.
- **What a mod can add or change**, field by field: items, goods and
  production chains, species, factions and laws, NPCs and their lives,
  transport lines, quest templates, authored places and systems, generator
  parameters, and the narrator's canon and prompts.
- **Rules in mods:** a mod can add and change simulation rules through a
  sandboxed script interface: deterministic, with no access to files, the
  network or the clock, limits on time and memory per call, and a versioned
  API.
- **Pack management:** each pack declares its version and dependencies. The
  loader sets the load order and writes a conflict report naming the pack
  that set each field. A save records its packs and their versions; loading
  it with a pack missing or changed reports that and keeps the save's facts.
- **The editors**, a separate tool built on the core:
  - **Pack editor:** browse and edit every record type with validation, and
    see the merged result and which pack set each field.
  - **Generator preview:** run a generator with a seed and parameters and see
    its output (terrain, systems, settlements, species) without the game.
  - **Universe inspector:** open a save; browse entities, macro state and the
    fact log with causes; run the macro simulation forward and see what
    changes. This is the sandbox for testing mods.
  - **Graph views:** production chains, faction relations, the transport
    network, families.
  - The editors are a local web app served by a Rust binary that uses the core
    directly, so they show exactly what the game computes. A browser test in
    the gate drives them.
  - Each system's data is editable and inspectable in the milestone that adds
    the system.

## Design decisions

### State model: three layers

Every entity is built from up to three layers, each overriding the one
before:

1. **Generated:** a generator's output for a seed and generator version.
   Never saved: it is computed again when needed.
2. **Authored:** content packs written by the GM, applied in load order.
   Read-only at play time.
3. **Saved:** facts and promoted entities, stored in the save.

**Store what was decided; compute what follows.** A decision is a choice
made by the player, an NPC, the narrator or a simulation rule (see Who
changes what). Decisions and
their outcomes are stored as facts, each with its cause. Anything that
follows directly from stored facts and game time (orbits, schedules, prices
between ticks, visible consequences) is computed when needed and never
stored. The fact log is the universe's history: quests, rumors, NPC memories
and the narrator read it.

### Touch, promotion and history

- A thing is **touched** when a fact changes its state. Looking at a thing,
  or opening a container and closing it again, is not a touch.
- When a generated thing is touched, it is **promoted**: its full state is
  copied into the save. After that, generator changes cannot change it.
- What the player touched or built is permanent.
- Facts not caused by the player are **compacted** as they age: minor facts
  are merged into summaries, so that a save grows with the universe's
  history at a bounded rate.

### Who changes what

- **The player** changes individual entities: items, containers, NPCs, ships,
  buildings, and what they build.
- **NPCs, the narrator and simulation rules** change only **macro state**:
  markets, production, factions, relations, territory, laws, settlements,
  populations, the transport network, and NPCs' own lives, relationships,
  memories and goals.
- They never change individual items, or anything the player touched or
  built. A macro change reaches the player's world through what is computed
  from it (a settlement's layout, prices, who guards a site), never by
  editing an individual entity.

### Identity

- Every entity has a **path ID** from where it sits in the hierarchy, for
  example `gen:/prime/sol-7/planet-3/region-12/site-3/tavern/table-2`. The
  first segment after the layer is the realm.
- Generated IDs come from the parent's ID, the generator's name and a named
  slot. They never come from spawn order, so that a generator change cannot
  move a fact from one entity to another.
- A save records the version of every generator it depends on.

### Simulation levels

- **Live:** entities near the player, updated every frame.
- **Macro:** notable NPCs, traders, markets, factions, settlements and the
  transport network,
  updated at a fixed game-time tick across the whole realm. A wait or a jump
  runs the ticks it covers. The macro simulation must run much faster than
  game time; the research team sets the budget and a benchmark checks it.
- **Lazy:** everything else (orbits, residents' schedules, trips and life
  events, wildlife populations, production between ticks), computed directly from stored state, facts and
  elapsed time. Lazy rules must not step through time.
- Given the seed, the facts and the stored narrator outputs, the simulation
  is deterministic: replaying a fact log gives the same universe.

### Realms and settings

- A **realm** is a separate universe within one game, sharing one timeline
  and one save. It is the root of the path ID hierarchy.
- A **setting** is one game made from a set of content packs. Each setting
  has its own saves. Events in one setting never affect another.

### The core and the client

- The client sends commands and receives state and events. It never changes
  game state any other way.
- The client **hydrates** what the core reports near the player into engine
  objects, and **dehydrates** them back into the core when they leave.
- Single player only. The core runs in the client's process. The narrator is
  a separate service.
- The core binds to Godot through gdext, in a separate crate, so that the
  core itself stays engine-free.

## Milestones

The game is built in four milestones. Each one is its own teamflow run with
the goal "Build milestone N of VISION.md". The owner approves only a plan with
a `severity:high` Issue, or another that the teamflow settings do not cover, and
answers escalations; everything else runs unattended. Each milestone ends with
something the owner plays before the next one starts. Agents build only the
milestone the goal names.

1. **Foundation.** The core, the state model, path IDs, generators, content
   packs with pack management, saves, the fact log, the three simulation
   levels (the macro tick with one simple use), celestial bodies on rails,
   gravity per body, the narrator interface with its fake and the vLLM
   provider, the editors, and the Godot client with a floating origin. The
   player walks on one planet of a small system under its sky.
2. **Universe.** Generated star systems, ship flight, take-off and landing,
   jump travel, modular ships, the transport network and both flavours of
   fast travel, life systems and health, wildlife, ground and ship combat,
   and progression.
3. **Society.** NPC lives (work, education, time off, relationships, family),
   notable NPCs that act and interact, the economy and trading, factions and
   politics, settlements, base and city building, compaction of history, and
   scripted rules in mods.
4. **Story and finish.** Evolved radiant quests, NPC memory and rumor, narrator
   dialogue and consequences, the full NASApunk art direction in code, the
   interface, audio hooks, the main story's content pack, and a packaged
   build.

The research team writes the acceptance criteria of milestones 2 to 4 from
this vision at the start of their run, in the run's tracking Issue.

### Milestone 1: acceptance criteria

Each one is checked by an automated test in the gate, unless it says
otherwise.

- **A1 Deterministic generation.** The same seed and generator versions give
  a bit-identical world: a test hashes generated content and compares it with
  stored values.
- **A2 Persistence.** Drop an item in a generated building, leave, wait 30
  game days, return: the item is where it was dropped. Untouched things
  there are regenerated, not loaded from the save.
- **A3 Bounded saves.** Visiting many regions without touching anything does
  not grow the save.
- **A4 Generator drift.** A test changes a generator's version so that its
  output changes, then loads an older save: every promoted entity is intact,
  and the untouched world uses the new generator.
- **A5 Content packs and mods.** Packs load in a set order; a later pack
  changes single fields of an earlier pack's record; an authored location
  overrides generation; a missing dependency is reported; the conflict report
  names the pack that set each field; a save loaded with one of its packs
  removed reports it and keeps its facts.
- **A6 Lazy schedules.** After a wait, a resident is where its schedule puts
  it, and the core did not step through the hours in between.
- **A7 Celestial bodies.** Positions of bodies at any game time match
  Kepler's laws within a set tolerance, computed directly from time.
- **A8 Gravity.** A fall takes the time the body's gravity gives, on two
  bodies with different gravity.
- **A9 Macro tick and replay.** One macro use (a market whose stock and
  price change each tick) runs during a wait, within its budget, and a
  replay of the fact log gives the same result.
- **A10 Narrator boundary.** With the recorded fake, a proposal that breaks a
  rule is rejected and a valid one becomes a fact with its cause; with the
  narrator unreachable, the fallback runs and play does not stop. Against a
  local test server that speaks the OpenAI chat API, the HTTP provider sends a
  request and parses the answer.
- **A11 Realms.** The player goes to the second realm and back, and state in
  both persists across save and load.
- **A12 Client in CI.** A headless Godot run loads the demo, runs a scripted
  walk, take, drop, wait, save and load, and exits non-zero on any failure.
- **A13 Boundary.** The core crate has no Godot dependency (a gate check on
  the dependency graph), and the client changes game state only through the
  core's API.
- **A14 Editors.** A browser test opens the demo pack in the editors, changes
  a field, writes a valid pack file, sees the merged record and its source
  pack, previews a generator by seed, and opens a save's fact log.
- **A15 Playable.** A human can open the Godot project, walk on the planet,
  watch the sky move, use everything above, and use the editors. Checked by
  the human, not by the gate.

## Out of scope for the whole game

Multiplayer, a live GM, events between settings, clients other than Godot,
consoles, VR, and client-side mod tools.

## Open for the research team to decide

Within the decisions above, the research team decides and records each in an
ADR under `docs/adr/`: the content pack and save file formats, the gdext version (it must
support Godot 4.8, which is pinned), the noise and random number algorithms, world scale, the
macro tick length and budget, the flight model's numbers, the palette values,
the mod script language, the editors' front-end technology, and how the
client is tested headless.

## Precedence

Where another document differs from this vision, the vision governs, unless a
recorded decision on a `needs-discussion` Issue says otherwise. An agent that
finds a difference does not resolve it on its own: it files a teamflow Issue
labelled `needs-discussion`. The research team may decide that Issue on the
owner's behalf, also when it conflicts with this vision, except a
`severity:high` Issue, which the owner decides.
