# Play milestone 1

A guide for the person who checks A15 of [VISION.md](../VISION.md): "A human can open the Godot
project, walk on the planet, watch the sky move, use everything above, and use the editors." The
gate cannot check that. It takes the steps in order, then the [checklist](#checklist).

This guide has no command of its own. Each step names the section that has it. The keys and the
buttons of a game controller are in [README.md, "Open the client"](../README.md#open-the-client),
and here only the keys are named. On a Mac, [mac.md](mac.md) takes the place of the first two steps.

The words are those of [CONTEXT.md](../CONTEXT.md). The panel in the upper left of the window is the
overlay. A line of it that has nothing to say is not there. If its last lines are below the window, make
the window larger.

## Steps

1. **Set up.** [README.md, "Set up and check"](../README.md#set-up-and-check), step 1.
2. **Open the client.** [README.md, "Open the client"](../README.md#open-the-client): first the
   runner, whose last line is `SESSION-OK`, then the client. You stand at Gantry Nine Depot on the
   planet Tannerow. The overlay has the time, the body, the gravity and your position.
3. **Walk and look.** W, A, S and D, and the arrow keys. `Position` changes. Space jumps.
4. **Watch the sky.** Press T ten times: each press is one game hour. The light and the discs in
   the sky move, and it is night. Press T 16 times more, and it is day again, also on Pellerby,
   where step 8 goes. Without a key the clock runs too, 24 game seconds in one of yours. So night can
   fall while you read: then press T until it is light. A night on Tannerow is about 14 presses long.
5. **Take and drop.** The line `In reach` names an item. If it is not there, walk back to the start,
   or press M and choose Gantry Nine Depot. E takes the item, and `Carried` has the number of items
   that you carry and the first kinds. Q puts the first one down where you stand: hold the down arrow
   key, and you see it at your feet.
6. **The market.** The line `Market` has the good, the stock and the price of a market near. Press
   T: the stock changes at each whole game hour, and the price can.
7. **Ask for news.** Press N. The line `News` has the market, who it came from and the text. "From
   the narrator" means a language model, "from the fallback" a text of the pack.
   - If no model answers, the fallback does. **That is right and no fault.** On a Mac nothing
     listens at the address unless you run a model there. The address is in
     `settings/demo/narrator.toml`.
   - While a model thinks, the line says "no answer yet", and you can walk on.
   - The narrator changes a market at most once in a standard day. After that the fallback answers.
   - A line `Narrator` means a mistake in `settings/demo/narrator.toml`, or that it could not be read.
     For a mistake in the text it says in which line of the file. A long message is cut. What each
     field takes is in [ADR 0013](adr/0013-http-narrator-provider.md), D5 and D6. The game goes on
     with the fallback.
8. **Travel to the moon.** Press M. The up and down arrow keys move the mark, and Enter or Space goes
   to the marked place: choose Pellerby. `Gravity` is 1.49 and no longer 6.38 m/s². Jump: it goes
   higher and takes longer than on the planet. You walk more slowly than there
   ([ADR 0008](adr/0008-live-level-and-gravity.md), D5). It is day there while `Time`
   is between `0 d 16:00:00` and `4 d 04:00:00`. If it is dark, do not wait: go by the line `Gravity`.
9. **Go through the anomaly.** Press M and choose The Margin. The line `Anomaly` names it. Press U:
   you are on Stennick, in the second realm. No star and no other body is in its sky, so it is dark.
   That is right. U takes you back.
10. **See residents.** Nothing generated is at Gantry Nine Depot, so nobody lives there. The nearest
    settlement to The Margin is about 390 m east and 600 m south of it, and nothing shows it before
    you are within 200 m. Go to The Margin. If it is night, press T until it is light. Press F5
    and then F9: after a load you face north, as at the start. Hold D for 98 seconds and then S for
    150. Look around with the left and right arrow keys: the residents are figures with an orange
    band. Press T a few times, and they are somewhere else.
11. **Save and load.** Drop something, press F5, walk away, press T, and press F9. You are where you
    saved, at that time, and the item lies where you dropped it. Do it on Stennick too. If the line
    `Loaded` comes, a pack or a generator has changed since the save, or something that the save
    needs is missing.
12. **The editors on the demo.** [README.md, "Run the editors"](../README.md#run-the-editors), on a
    copy of the packs as it says there. Open `demo-addon`, and there its site, whose ID ends in
    `r2-1100-960/site-0`. Choose "Edit in demo-addon", change `name` to `"Gantry Ten Depot"`, with the
    quotes, and save. The record shows the new name, set by `demo-addon`. Then open "Generators" and
    preview one with two seeds.
13. **The editors on your save.** The last command of the same section, after step 11. On a Mac it is
    the one in [mac.md](mac.md#the-editors-on-your-save), which was not run on a Mac. "Saves" lists
    `demo.jsonl`. Its page has the facts of your game, each with its cause.

## From the release package

The [release package](adr/0017-release-package.md) is the way to play without building. It does not
take the place of the steps above for A15, which asks for the project in Godot.

- In place of steps 1 and 2: unpack it, and start the game as the `README.md` in it says, which has the
  keys too. You then stand where step 2 says. Go on with step 3.
- In steps 12 and 13 the editors start with the commands of that `README.md`. For the copy that step 12
  asks for, copy `packs` and `settings` together, and name the setting in the copy.
- The save is the same file as that of the client that Godot opens, so the two write over each other's.

## Checklist

What you can see yourself. The tests of the gate check each of these more closely, but for A15.

- [ ] **A1 Deterministic generation.** In the editors, the same generator with the same seed gives
  the same preview each time, and another seed gives another.
- [ ] **A2 Persistence.** An item that you dropped still lies there when you come back after many
  presses of T.
- [ ] **A3 Bounded saves.** Save, and look at the facts of the save in the editors (step 13). Travel
  and walk through places without touching anything, save again, and reload the page: the client has
  one save, and the second takes the place of the first. It has a few facts more, of your moves and
  waits and of the market, and none of the places that you saw.
- [ ] **A4 Generator drift.** Not to be seen in play: no generator changes while you play. The line
  `Loaded` would say that a load found differences.
- [ ] **A5 Content packs and mods.** In the editors, the site of the start is named by `demo-addon`,
  and its other fields come from `demo`. The page of the record has the pack of each field.
- [ ] **A6 Lazy schedules.** Residents of a generated settlement are at other places after some
  presses of T, and the game does not stop to work it out.
- [ ] **A7 Celestial bodies.** The light and the discs move over the sky as you wait, and day
  follows night.
- [ ] **A8 Gravity.** A jump goes higher and a fall takes longer on Pellerby than on Tannerow.
- [ ] **A9 Macro tick and replay.** Stock and price in the line `Market` change as you wait. The
  market can come to rest, and that is no fault: its stock is gone after 56 standard days, and a
  shift from the narrator can make consumption equal to production, and then the stock stands still.
- [ ] **A10 Narrator boundary.** N gives news with or without a model, and you can walk on
  meanwhile.
- [ ] **A11 Realms.** You go to Stennick and back, and a save made there loads there.
- [ ] **A12 Client in CI.** Not to be seen in play. The gate plays its session: the row `acceptance
  session of the client` in the table that `./scripts/gate.sh` ends with, and CI's status of `main`
  on the forge. The runner of step 2 plays another session. A Mac cannot run the gate, so there it is
  the status alone.
- [ ] **A13 Boundary.** Not to be seen in play. The gate checks it.
- [ ] **A14 Editors.** You changed a field, saw the merged record and its pack, previewed a
  generator, and opened the facts of your save.
- [ ] **A15 Playable.** You opened the project, walked on the planet, saw the sky move, used
  everything above, and used the editors.
