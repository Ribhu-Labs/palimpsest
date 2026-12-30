# The narrator interface, its validator, and the fallback

`VISION.md` wants a narrator that proposes while the core decides, and a game that is complete
without it. A10 asks for the proof: a proposal that breaks a rule is rejected, a valid one becomes
a fact, and play goes on when nobody answers. So the core has one interface to a language model,
which never waits, one type of proposal, one validator, and a rule that takes over when no valid
answer comes in time.

The research team made decisions D1 to D9 on 2026-12-22 under AGENTS.md rule 12 (#33), decided on
2026-12-23 where the cause and the lines of a save are recorded, and settled the details against
the market of #32 on 2026-12-24, in comments there. The one on the acceptance test changed D8 and
gave the rule for later uses, and one of 2026-12-25 made rule 4 of D3 stricter. The points marked
"implementer" were left open there and settled while building it. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

The words "consult", "outcome", "demand shift" and "transcript" are in
[CONTEXT.md](../../CONTEXT.md). Here a demand shift is just "shift". The code is in
`crates/core/src/narrator.rs`, and what a game does with it in `command.rs` beside it.

## The interface

- **D1. One trait, `Provider`,** with two calls that must not wait: `submit` takes a request, and
  `poll` gives a finished answer once, or nothing yet. A provider waits somewhere else and has a
  time limit of its own. It bounds the size of an answer too, because the core parses one whole, in
  the frame (the doc comment of `Provider`; [ADR 0013](0013-http-narrator-provider.md), D4, has the
  limit of the first provider and its test). In the core the narrator starts no thread, opens no
  socket and uses no network. The core starts a thread only to parse a pack or a setting's file
  ([ADR 0004](0004-content-pack-format.md), D2). A game has at most one provider, which the caller
  sets with `Core::set_provider`. A new game and a loaded one have none.
- **`Core::pump` asks for the answer.** The caller calls it in each frame. It polls once and gives
  events, as `Core::step` does. Without an answer it changes nothing and commits nothing. Only
  `pump` polls, and only a consult submits.
- **D7. The request** has the number of the consult's fact, the system text, the prompt and the JSON
  schema of the answer. The texts are pack content: a record of the type `narrator_prompt`
  ([ADR 0004](0004-content-pack-format.md)). A setting can have one for this use, with the ID
  `market-news`, and the loader refuses another ID. A setting without one loads. Implementer:
  - The request template can have `{market}`, `{good}`, `{stock}` and `{price}`. The templates of
    the fallback, `fallback_more`, `fallback_less` and `fallback_same`, can have `{good}` and
    `{percent}`, which has no sign. Anything else in braces stays as it is.
  - All five fields are required after the merge. The loader refuses a template of the fallback that
    could make a text that a shift cannot have, with a good of the longest name.
  - The schema names the one market with `enum`, and has the limits of D3 for the percentage and the
    length of the text.
- **An answer has the number of its consult.** `pump` drops one for another consult: the answer to a
  consult that ran out can still arrive during the next one. Implementer: only the provider that was
  asked can answer. So a consult that is open when `set_provider` is called takes the fallback at its
  deadline.

## A consult

- **D2. The player asks for news at a market,** with `Command::ConsultNarrator`. That is a fact of
  the player, and the command returns at once. It is refused, and adds no fact of its own, with
  `Aboard`, `NoSuchMarket`, `NoPrompt` (no pack has the texts), `NotAtMarket`, `ConsultOpen`,
  `EndOfTime`, or `Lookup` (what is at the player's place cannot be told, as for a drop). Implementer:
  - The player is at the market if they are at its site, or in a building of it, as for a drop
    ([ADR 0006](0006-save-format.md), D1).
  - At the largest `u64` of time it is refused with `EndOfTime`: its deadline would not come after
    it.
- **One consult is open at a time,** from its fact to its outcome.
- **D5. The deadline** is 10 game minutes after the consult (36,000 time units, `ANSWER_TIME`), or
  the largest `u64` if that is earlier. In live play that is 25 s: long enough for a local model, and
  short enough that the player sees an outcome. It is a first value. The core reads no wall clock.
- **When the outcome comes, and with which time:**

  | What happens | Who makes the fact | Its time |
  | :--- | :--- | :--- |
  | no provider, or `submit` fails | the consult, right behind its own fact | the clock |
  | `pump` finds an answer or an error before the deadline | `pump`, after a commit of the live steps | the clock |
  | the clock reaches the deadline | a wait, also that of a sleep or a take-off, or a step: always the fallback | the deadline |

  - A step that reaches the deadline commits first, as one that reaches a whole hour does
    ([ADR 0010](0010-macro-tick-and-market.md), P3). So the fact can be up to 23 units older than
    the `Moved` before it.
  - Inside one `Wait` the ticks and the deadline run in the order of time, and a tick after the
    outcome uses the new shift. At the same time the tick comes first.
- **An outcome is an event of the command, the step or the `pump` that makes it:** `DemandShifted`,
  with the shift, its text, and who it came from. For the fallback that has the reason. No fact has
  the reason, or a proposal that was rejected: whether the editors should show those is open.
  Implementer: the event comes before `TimePassed` or `Landed` of the same call.

## The proposal and the validator

- **D3. There is one type of proposal,** `ShiftDemand { market, percent, text }`: what the market
  uses in each tick changes by a percentage, and the player reads the text. The set is fixed in
  code, and a pack can change the texts only. An answer is rejected
  1. if it is not one JSON object with those three fields, of their types, and no other;
  2. if it is about another market than the one asked about;
  3. if `percent` is not from -20 to 20;
  4. if the text is empty, has more than 280 characters, has no letter or digit
     (`char::is_alphanumeric`), or has a character that breaks the line, turns its direction or is
     there unseen: a control character (Unicode's category Cc), U+061C, U+200B, U+200E, U+200F,
     U+2028 to U+202E, U+2060 to U+206F, U+FEFF, or U+E0000 to U+E007F;
  5. if the log has a shift of the narrator for that market on the same standard day, counted from
     time 0. Shifts of the fallback do not count.

  But for the control characters, the characters that no text may have are a list of numbers and no
  Unicode category: the standard library has no test for the category of U+202E. The list does not
  change with the toolchain. What counts as a letter or a digit can: `char::is_alphanumeric` follows
  the Unicode version of the standard library (`char::UNICODE_VERSION`), and a load asks the whole
  rule again. So a new toolchain with another Unicode version needs a look at this rule. U+200C and
  U+200D are not in the list, because Persian, several scripts of India and many emoji need them. The
  rule does not promise that a text looks like something, or that nothing in it is unseen: U+3164 is
  a letter and is blank, and U+00AD is taken between two letters (run). A text that breaks the rule is
  rejected whole and never cleaned: what the log has is what the narrator said.

  Implementer: rule 1 also refuses a JSON list of the three values, which `serde` takes for a struct.
  The request asks for an object.
- **No fact of the narrator without the validator.** It takes a proposal and gives an
  `AcceptedShift`, whose field is private to `narrator.rs` and which cannot be read from a text. The
  fact holds one. A game, a replay and a load use the same validator, which asks the open consult, the
  time, and when the narrator last changed the market. All three follow from the log. Two
  documentation tests of `AcceptedShift` do not compile, and the gate runs them. They show that it
  does not compile, and not why: the pinned toolchain does not compare the error code that they name
  (run).
- **D4. The narrator is the third cause,** `Cause::Narrator`, beside the player and a rule by its name
  ([ADR 0005](0005-core-api-facts-and-state.md), D4). The accepted shift and its text are stored,
  because nobody can work them out again. As for a tick, the cause follows from the kind of the
  fact: `MacroFact::NarratorShift` has this one, and `MacroFact::FallbackShift` has the rule
  `narrator-fallback`.
- **The shift is state of its own,** a percentage for a market. The last one holds and takes the
  place of the one before: they do not add up. The formula with it is in
  [ADR 0010](0010-macro-tick-and-market.md), P7. `Core::market` does not give it: the event and the
  fact have it, and the next ticks work with it. If no pack has the market any more, the shift stays in
  the save and no tick uses it.

## The fallback

- **The rule `narrator-fallback`** makes a shift from -10 to 10, drawn from the child seed of the
  game's seed, the market, the name of the rule and the number of the consult's fact. The text is
  that of the template for more, less or the same. So a player who asks again gets another draw, also
  after a rejection under rule 5 of D3. Nothing in milestone 1 is gained by that.
- Nothing of a proposal that was rejected is in it.
- Implementer: if the packs changed while a consult was open in a save, so that no pack has the market
  or the texts, the text is "No news.".

## Save, load and replay

- **D6. A save has nothing of an open request.** It has the fact of the consult, and that says all: a
  consult without an outcome in the log is open. A load calls no provider, and no provider that is
  set later is asked about it, so it takes the fallback at its deadline. The new lines, and what a
  load checks, are in [ADR 0006](0006-save-format.md), "The narrator's facts and the shift".
- **A replay takes no provider.** That an outcome came before the deadline, and what the narrator
  said, is taken from the log, and the validator checks it again. A shift of the fallback is worked
  out again and compared, and an outcome at the deadline is made as a tick is.
- Implementer: the state hash covers the shifts and not an open consult, which follows from the log
  alone. So two games with one hash can go on differently, if one of them has a consult open.

## The recorded fake

- **D8. `FakeProvider` plays a transcript,** a JSON list. Each part has the `reply`, which is
  `{"answer": "..."}`, `{"error": "..."}` or `"never"`, and can have the `request` that it expects,
  whole. It refuses another request than that, and one after the last part. A part without a request
  takes any (the ruling on the acceptance test, which replaced "the request it expects" of the
  Issue): it is for a test of what becomes of an answer, and claims no recording. The fake counts its
  calls. Transcripts are fixtures beside the tests that play them, and no golden data.
- **D9. Severity** medium, for the reasons in #33.

## What A10 relies on

The test `crates/core/tests/acceptance/a10_narrator_boundary.rs` is the owner's from the merge on. It
proves the first two sentences of A10. The third, the HTTP provider against a local test server, has
a test of its own ([ADR 0013](0013-http-narrator-provider.md)). The test here does not play in the
demo, because the demo grows. It needs all of this, and goes red without it:

- **the world** of the sample save, `crates/core/tests/fixtures/saves/v1-narrator/setting.toml`: its
  player; the pack `news` with the file `records/news.toml`, which has a `gm` for the body, the
  prompt record and a market with 150 made and 100 used in a tick, so that one percent is one unit;
  and an item, the lamp, at the site of the market. The test adds a second market at that site to the
  text of the file, so it needs `Setting::load_with_text` and the fields of a market in ADR 0004;
- **one recorded request,** `crates/core/tests/fixtures/narrator/market-news.json`, which is compared
  whole. It may be recorded again when the request changes, but keeps its answer: 20 percent, and that
  text. It is of the first consult after one fact, a teleport, with the stock and the price of the
  start;
- **commands and queries:** `Teleport`, `Wait`, `Take`, `Drop` and `ConsultNarrator { market }`;
  `step`, `pump`, `set_provider`, `save`, `load`, `state_hash`, `facts`, `time`, `player`, `entity`,
  `ground`, `market` and `macro_ticks`; and what other acceptance tests use too, such as
  `Core::new_game` and `Core::command`;
- **events:** `NarratorConsulted { market }` comes first from a consult. An outcome is
  `DemandShifted { shift, source }`. Both have these fields only. In this world `pump` gives nothing
  else, and a consult whose request was taken only the first;
- **types:** `ShiftDemand { market, percent, text }`, with these fields only, also as the JSON of an
  answer; `ShiftSource::{Narrator, Fallback}`; `NoAnswer::{NoProvider, Failed, Rejected, Late}`, with
  the provider's own text in `Failed`; `Rejection::{NoProposal, OtherMarket, Percent, Text, SameDay}`,
  with the market in `OtherMarket` and the number in `Percent`; `MacroFact::{NarratorShift,
  FallbackShift}`; `AcceptedShift::shift`; `Cause::Narrator`, and the rule `narrator-fallback`;
- **the fake:** `FakeProvider::from_transcript` and `calls`, `Calls::submits` and `polls`, the three
  replies, a part without a request, and that an empty transcript refuses a request;
- **rules:**
  - -20 to 20 percent; 1 to 280 characters, and of what else rule 4 of D3 refuses a line end, U+202E
    and a text without a letter or a digit; one shift of the narrator for a market in a standard day,
    where a fallback does not count;
  - the fallback is from -10 to 10, has a text, and in one setting follows only from the seed, the
    market and the number of the consult's fact;
  - `ANSWER_TIME` is at least 5,042 time units, which are 1.4 game minutes: behind a consult the test
    takes 60 steps and waits for a minute and one unit more, and then no outcome may be there. With
    5,042 it is green, and with 5,041 red (run). It is also at most the 30 standard days of one wait
    (read);
  - an outcome at the deadline has the time of the deadline, and an answer after it changes nothing;
  - only `pump` polls, once in a call when nothing is there. Only a consult submits;
  - a shift holds until the next one, and the outcome of a consult is the last shift in the log;
  - the formula of the stock in [ADR 0010](0010-macro-tick-and-market.md), P7, with the shift, and a
    tick at every whole hour.

Not looked at: the words of the fallback, a consult that the core refuses, and the save and the
replay of an accepted proposal. The tests `narrator.rs` and `saves.rs` beside the directory have
those.

## Considered options

- **A call that waits, on a thread of the core (rejected).** Rule 9 forbids a narrator call on the
  frame path, and #33 forbids a thread for the narrator in the core.
- **The shift as a field of the stored market (rejected).** That changes a line of a save, and so is a
  new format ([ADR 0006](0006-save-format.md), D7).
- **A new door into the state for the narrator (rejected).** `State::tick` takes the cause from the
  kind, and the kind of the narrator can hold only what the validator took.
- **An answer to whichever consult is open (rejected).** The late answer to one would then be the
  answer to the next.

## Consequences

- **A new use of the narrator gets its own command, type of proposal, kind of fact and event beside
  these.** It adds no tag and no field to them, because the acceptance test compares them whole. It
  also needs a rule of its own for the fallback (AGENTS.md, rule 9).
- **Another `ANSWER_TIME`, or a stricter limit on the percentage or the text, can refuse an older
  save:** a load works out the deadline again and asks the validator again. So can a narrower range of
  the fallback. `golden/saves/v1-narrator.jsonl` did not load with an `ANSWER_TIME` one second shorter
  or longer, with 19 percent for the narrator, or with 9 for the fallback (run). Such a change needs a
  migration (AGENTS.md, rule 7), as another length of a tick does. So does a longer list in rule 4
  of D3, for example with U+00AD (#232, D2).
- Another template, or another draw within the same range, refuses no save: a load does not work out
  the percentage or the text of a fallback again. It can break the replay of an older log that has one
  (run).
- An answer can be any text, and so can the message of a provider. `Display` of `NoAnswer` and
  `Rejection` cuts them and escapes what D3, rule 4, refuses (#253;
  `a_reason_cannot_turn_break_or_hide_its_line` in `crates/core/tests/narrator.rs`). U+200C and
  U+200D are not in that rule and are not escaped. The fields can hold any character, so a
  client that shows a field takes care of it itself. The text of an accepted shift is short, stays
  on one line and keeps to D3, rule 4, but it can have the markup of a client, so a client shows it
  as plain text.

## Not verified

- Any real model or server: nothing here has met one.
- Whether 10 game minutes are enough for a local model, and whether a player notices a shift.
