# The editors: pages from a Rust server, and a browser test with a pinned Chrome

`VISION.md` makes the editors a local web app served by a Rust binary on the core, has
a browser test in the gate drive them, and leaves the front-end technology open. We make
the HTML on the server, with no JavaScript toolchain, and test with a real browser that
`scripts/ci-install.sh` installs. Every request must name the address that the server
printed. One that is not a GET must also name a page of the editors as its origin; a GET
is not checked for that.

The research team made decisions D1 to D10 on 2026-12-22 under AGENTS.md rule 12 (#36),
and replaced D2 on 2026-12-23, in the comment on #36 that adds R7 to R12. The points
marked "implementer" were left open there and settled while building it. "Run" and "read"
mean what they mean in [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md);
"seen" is what the implementer ran.

## Decisions

- **D1. Front end.** The server makes the HTML: links and forms, with JavaScript written
  by hand only where a page cannot do without it. Assets are compiled in with
  `include_str!`. No Node, bundler or WebAssembly, so CI needs no further toolchain, and
  every state has a URL. No page has JavaScript yet.
- **D2. Server.** `form_urlencoded` and an HTTP server of our own on the standard library,
  `crates/editors/src/http.rs`, bound to `127.0.0.1`. The first line that the program
  prints is its URL. It replaces `tiny_http`, through which a web page could end the
  editors (see Considered options).
  - The server answers one request on each connection and then closes it. It never reads
    what follows a request as another one.
  - It refuses what it does not understand (#36, R8). `tests/http.rs` tries each row:

    | Request | Status |
    | :--- | :--- |
    | More than 64 KiB of request line and headers, with the empty line that ends them | 431 |
    | A first line that is not a method, a target and a version with one space between them | 400 |
    | A version other than `HTTP/1.1` and `HTTP/1.0` | 400 |
    | A method or target that is empty or has a byte outside visible ASCII (0x21 to 0x7E) | 400 |
    | A header line without a colon, or with a name that is empty or has such a byte. So also a space before the colon, and a folded line | 400 |
    | A control character other than tab in the value of a header | 400 |
    | Headers that are not UTF-8, or that end before the empty line | 400 |
    | A `Content-Length` that is not digits only, or that is there twice, also with the same value | 400 |
    | A `Content-Length` of more than 1 MiB, also one too large for 64 bits | 413 |
    | Any `Transfer-Encoding` | 413 |

    The names of headers are compared without case. #36 does not fix which rule answers
    where two refuse one request.
  - It takes no memory by the length that a request declares. Only a post to
    `/edit` has its body read (see Changing a field, R6). Of everything else that follows
    the headers the server throws away up to 64 MiB, so that the client gets its answer, and
    then cuts the connection. A client that went on sending was cut off after 67 MiB, with
    what the sockets held (seen).
  - It waits at most 10 s for a client, for each read and each write. Implementer: a client
    that stalls before the end of its headers gets no answer, because it has not asked for
    anything yet, and the connection ends. One that stalls in the body of a post to `/edit`
    gets a 400. After an answer the server waits for the client to close, up to another 10 s
    if nothing more comes, and then ends the connection. For such a post the answer came
    after 10 s and the end after 20 s (seen by the implementer of #123).
  - A connection that cannot be accepted, or a thread that cannot be started, does not end
    the program. Implementer: in both cases the server waits 50 ms and goes on. A
    connection that was not accepted keeps its place and is accepted later. One that got
    no thread is closed without an answer, and is not tried again (seen, for both).
  - There is no cap of our own on open connections: the bound is the number of files that
    the process may open, and a lower one would only be easier to fill (#36). A stalled
    connection gives its place back. With 24 open files allowed and 60 connections that
    sent nothing and stayed open, the next page came after 31 s (seen). With 18 or 19 of
    them there was a file left for the next connection but not for the setting, so its
    page said that the setting does not load: "Too many open files" (seen).
  - There is no clock on the whole life of a connection. A client that keeps sending a
    little is bounded in bytes, not in time: one that sent a byte every 3 s had its answer
    after 42 s (seen). It gains nothing over one that connects again (#36).
  - Implementer: each connection has a thread of its own, so a client that stops halfway
    holds up only itself.
  - Implementer: each page is made from the setting's files as they are at that moment.
    An author who corrects a file loads the page again.
- **D3. Safety.** Any web page can make the user's browser send requests to this server,
  and the editors write files. So:
  - a request must have exactly one `Host` header, with the host and port that the server
    printed, or it gets 403. `localhost` is refused too. Implementer: on port 80 the
    printed address has no port, because a browser leaves out the default port in `Host`
    and `Origin`;
  - a POST must have exactly one `Origin` header, with that same address, or it gets 403.
    Implementer: so must every other method but GET;
  - a body is at most 1 MiB, by the length that the request declares, or the request gets
    413. So does one with a `Transfer-Encoding`, which gives no length. A length that can
    be read in two ways gets 400. This holds for every method (#36, R8). Implementer: the
    limit is 1 MiB because a pack has at most that much text (ADR 0004, D2);
  - nothing is written on a GET. Only a POST to `/edit` that passes these checks writes a
    file (see Changing a field), and a POST to another page gets 405;
  - all text that comes from a pack, a save or a request is escaped in the HTML.

  A form post of the pinned Chrome passed from a page of the editors, and got 403 from
  another server's page and from a `data:` page. It got 403 too for a page that it opened
  here under another host name. As root in a container, the editors on port 80 gave it
  their page and passed its form (all seen). Form posts of real Firefox passed the same
  checks of `Host` and `Origin` in the research team's trial, before this server (run).
- **D4. Command line.**
  `palimpsest-editors --setting <setting.toml> [--saves <directory>] [--port <n>]`.
  Implementer: without `--port` it is 0, which takes a free one. `--saves` came with #38 (see
  Previews and saves).
- **D5. Browser test.** A cargo test target, `crates/editors/tests/browser.rs`, starts the
  server's binary and `chromedriver`, and speaks the WebDriver protocol to it with `ureq`
  through a small helper in `tests/support/`. Acceptance tests must live in a cargo test
  target. `fantoccini` would add 88 crates, one of them under MPL-2.0 (run). A test that
  only parses HTML is not a browser test.
- **D6. No sleeps.** The session's implicit wait is 10 s, and "the text is this" is a find
  by XPath. An element that is missing fails the test after 10 s with its XPath in the
  message (seen). So no test may use a find to show that something is absent.
- **D7. Pinned browser.** Chrome for Testing 159.0.8154.112, the headless shell and
  `chromedriver`, in the official builds for arm64 Linux. The publisher gives no hash.
  `scripts/ci-install.sh` has the SHA-256 that the research team computed after its
  download, so the pin trusts that first download. They go to
  `$HOME/.cache/palimpsest/chrome`, without a version in the path, under the same lock and
  by the same swap as the x86_64 files (ADR 0002, D9). If they are missing, the test fails
  and says to run the script. It never skips.
- **D8. System libraries.** As root on Debian 12, the script installs `unzip` and 17
  packages with libraries for the browser with apt, from a snapshot with a fixed date,
  which fixes their versions. We hold no SHA-256 for them and rely on apt, which refused
  that snapshot when it did not have Debian's keys (seen). A version pinned on the live
  mirror broke within a week (run). Anywhere else it installs no system
  package. In every case it then runs `ldd` on the browser and the driver, and stops with
  the names of the libraries that are missing. A user without root in a fresh
  `node:24-bookworm` container got 13 names (seen).
- **D9. Flags, the driver's port and cleaning up.** The browser runs with `--headless`,
  `--no-sandbox` and `--disable-dev-shm-usage`, because CI is assumed to run as root in a
  container of `node:24-bookworm`, with 64 MB of `/dev/shm`. In such a container it did not
  start without `--no-sandbox`; the one test there is passed without
  `--disable-dev-shm-usage` too (seen). It also runs with
  `--enable-features=NetworkServiceInProcess2` (below).
  - **The port.** The test chooses it. With `--port=0` the driver takes a port that is free
    on `::1`, and ends if that number is taken on `127.0.0.1` (seen: 61 of 3000 runs failed,
    60 at a time). So the test takes a free port on `127.0.0.1`, makes one connection to it,
    closes the accepting side first, and starts the driver with `--port=<that number>`.
  - This rests on Linux. For 60 s (read) it gives that number on `127.0.0.1` to no program
    that asks for any free port, but still to one that asks for it by number, as the driver
    does. With 300 such ports, 20,000 requests for a free port and 20,000 new connections
    got none of them, and each could be had by its number (seen, within seconds).
  - **The gap.** Nothing holds the number on `::1`. If another program listens on it there,
    the driver ends and the test fails: it shows the driver's `bind() failed: Address
    already in use` and then `chromedriver starts` (seen, with a program that took the
    number on purpose). It does not pass wrongly. No run failed in this way in 9000.
  - **Cleaning up.** The test gives the driver a directory of its own for temporary files
    and removes it. A drop guard ends the session, then the driver, also when the test
    fails. Killing only the driver left the browser running (seen).
  - **The switch.** Chrome's network code runs in a process of its own, which writes its
    cache as the browser ends. The driver waits only for the end of the main process, so
    that process could make the removed directory again. The switch runs the network code in
    the main process. In a trial that slowed that process down, 10 of 10 runs left a
    directory without the switch and 0 of 10 with it (seen). Chrome's `--utility-cmd-prefix`
    started it under `strace`, with 60 ms more for each `epoll_pwait`.
  - A change of the pinned browser (D7) repeats that trial. A browser that no longer knows
    the name is said to ignore it without a word (#36; not tried), and then only the trial
    shows that the switch has no effect.
  - **The IPv6 probe.** In the research team's traces (#262) the tests that start the browser
    made connects to `[2001:4860:4860::8888]:443`. All were on UDP sockets and ended in
    `ENETUNREACH`, and the traces have no send on a UDP socket. The team read in
    `net/dns/host_resolver_manager.cc` of the pinned version that this is the browser's IPv6
    probe: it connects a UDP socket, reads the local address and writes nothing. `chromedriver`
    probes too. So the team decided that such a connect is not the gate reaching the network
    (AGENTS.md, rule 9). Not verified: a host with working IPv6, where that nothing is sent rests
    on the source and on how a UDP connect works. A change of the pinned browser (D7) looks at
    this again.
- **D10. Severity** medium, for the reasons in #36.

## What the pages show

- `/` has the setting's packs in load order, each with its version and dependencies.
- `/pack?id=<pack>` has the records of a pack by type.
- `/record?type=<type>&id=<id>` has each field of the merged record: its value as TOML
  writes it, the pack that set it, and the packs that this one overrode, in load order.
  This is the core's conflict report (ADR 0004, D8).
- `/edit?pack=<pack>&type=<type>&id=<id>` has the form of Changing a field.
- `/preview` has the generators, and `/preview?generator=<name>` the form of one. With a `seed`
  in the address, the page has the output too.
- `/saves` has the names of the files in the directory of the saves.
- `/save?name=<name>` has all of one save: header, load report, macro state, stored entities and
  fact log.
- `/forward?save=<name>&ticks=<n>` has what a run forward changes in that save and adds to it.
- Implementer: if the setting does not load, each of these shows the loader's report
  instead, with status 200: the report is what the author came for. A post gets 422.

## Changing a field (#37, 2026-12-23)

The research team made D1 to D6, R6 and R7 of #37 on 2026-12-22 and 2026-12-23 under
AGENTS.md rule 12, in that Issue and its comments. The D-numbers in this section are those
of #37, unless it says otherwise. The team accepted the choices marked "implementer",
some of them as D7, D8, D10 and D11. D2 and D3 of this ADR were corrected with this section.
"Save" in this section means to write a pack's file, and not a save as
[CONTEXT.md](../../CONTEXT.md) defines it.

- **D1. Writing uses `toml_edit`,** in the editors only. It keeps comments and the way a
  number is written, which `toml` does not (run).
  - Implementer: by itself it does not keep every file. It writes each line end as LF, adds
    one after the last line, drops a byte order mark, and puts dotted keys of one table next
    to each other (seen). So the editors give the text its own line ends, last line and byte
    order mark back. Then they compare it with the text that they read. A save may change:
    - for a new value of a field that is there: that value;
    - for a field that is new or is taken out: whole lines that hold only that field, and a
      comment on them if it is taken out. In braces on one line: the field, with the spaces
      and the comma beside it.

    With any other difference the save gets 409 and writes nothing. One is allowed: a last
    line without a line end gets one if a new field follows it.
  - So a new value and a new field are refused if the rest of the file has both kinds of line
    ends, if another key stands between two dotted keys of one table, or if these write the
    name of the table or the dot in different ways (seen). These are examples: the
    comparison does not depend on a list.
  - In braces over several lines a value can change, also with comments around it. A field
    can be taken out if it has a line and a comma of its own, and no comment or empty line
    beside or right before it. With the commas at the ends of the lines, these were refused
    (seen): a field with a comment beside it or right before it, one with an empty line
    before it, and the last one if it has no comma. So was every new field (seen).
  - Implementer: for `toml_edit` the comments above a field are a part of it. So a field that
    is not in braces is taken out without it: its lines are cut from the text, and the
    comments above stay. But a browser posts every field, and sets those that keep a value
    again. With both kinds of line ends, or keys that stand apart, that is refused (seen).
- **D2. Validation first.** The text of the whole file goes to the core's
  `Setting::load_with_text`, and is written only if the setting loads with it. If not, the
  answer is the form with what was typed, below the core's report. The editors judge no
  value. Implementer: what is typed must be one TOML value, or `toml_edit` cannot put it in,
  and then its message is shown in place of the report. So a value cannot bring a second
  field or record with it, and not a comment after it either. The core is asked only once
  every value is TOML. So a 422 has a reason for each value that is not TOML, or else the
  core's report. A value that is TOML and that the core refuses is named only after those
  that are not TOML are put right (seen by the implementer of #123).
- **D3. Where a write may go.** A request names a pack by its `id` and a record by its type
  and `id`. These are only compared with what the loader found, and anything else is 404.
  The path is the core's: the pack's directory and the record's file in it. Its parent is
  canonicalized and must be in the canonicalized directory of the pack.
- **D4. One form for each record in each pack that has it:**
  `/edit?pack=<pack>&type=<type>&id=<id>`, with a link from the record's page. It has every
  field of the type but the `id`, or for a `generator_params` record the parameters of its
  generator (read), with the value as the author wrote it. A field that is left empty is
  taken out of the pack. No record and no pack is made here.
  - Implementer: after a save the answer is 303 to the merged record, so loading that page
    again saves nothing twice.
  - Implementer: a field that a post does not have keeps its value. A browser sends all.
- **D5. Severity** medium, for the reasons in #37.
- **D6. The temporary file** of `records/<file>` is `records/<file>.tmp`. The loader takes
  only names that end in `.toml`, so one that a crash leaves behind harms no load. It is
  always a new file. If something has that name, also a link, the save gets 409 with the
  name, and that thing is neither written nor removed. A save that fails after it made the
  file then removes it (read). A unit test in `edit.rs` shows that only for a record file
  that has changed. The editors do not look for leftovers.
  - Implementer: with the file made, the save reads the record file once more, and gets 409
    if it is no longer the text that the change was made in. Without this, a save that began
    before another one ended could undo it. Of 20 saves, four at a time, each was either
    written or refused (seen).
  - Two things this does not cover (read). A program that is not the editors, such as a text
    editor, that writes the record file between that comparison and the rename loses what it
    wrote. And the core checks the setting before the `.tmp` is made, so two saves of two
    different files at the same time can each pass and together leave a setting that does
    not load: nothing is lost, and the next page shows the loader's report.
  - Implementer: the `.tmp` file is made with a mode no wider than 0600 (0600 less the umask),
    so that only its owner can open it. It gets the permissions of the old file, which can be
    wider, before the text is written, and is on disk before it takes its place (read). A
    file that is read-only is replaced too (seen).
  - Making a file with a mode uses `std::os::unix`: see the point on Linux under Consequences.
- **R6. Reading a body.** Only a post to `/edit` has its body read, and only after the
  checks of D3 of this ADR. The body is what `Content-Length` says, whatever follows it.
- **R7. No frames.** Every answer has `Content-Security-Policy: frame-ancestors 'none'`. The
  `Origin` check shows that a post came from a page of the editors, but not that the user
  saw that page outside a frame of another site. The pinned Chrome left such a frame empty,
  and showed the page in it without the header (seen).

What a request to `/edit` that is not a GET can get. `tests/http.rs` tries each row, but for
a file that has changed since it was read, and a read that is refused: unit tests in `edit.rs`
and in `pages.rs` try these. It tries the first two rows with a GET, which the server reads in
the same way (read).

| Request | Status |
| :--- | :--- |
| More than 64 KiB of request line and headers (D2 of this ADR) | 431 |
| Not a request that the server can read (D2 of this ADR) | 400 |
| Refused by the checks of D3 of this ADR | 400, 403 or 413 |
| Another method than GET and POST, with the right `Origin` | 405 |
| No `Content-Length` | 411 |
| A body that ends before its length, or then sends nothing for 10 s | 400 |
| A pack that the setting does not have, or a record that the pack does not have | 404 |
| A field that the record does not have, or the same field twice | 400 |
| A setting that does not load, before the change or with it | 422 |
| A field that is not one TOML value | 422 |
| A `.tmp` in the way, a file that has changed since it was read, or a file that would change elsewhere (D1) | 409 |
| A file system that refuses the read or the write | 500 |
| A valid change | 303 |

A GET of `/edit` gets 404 for a pack or a record that is not there, and 500 if the record's file
cannot be read. A setting that does not load has its mistakes on every page, with a 200.

**The property test** of D1, `a_save_changes_only_the_field_or_nothing` in `tests/http.rs`,
does not use `proptest`. That is an exception to item 2 of "Which test proves what" in
[docs/verification.md](../verification.md) and to ADR 0002, D11. #37 allowed no new crate but
`toml_edit`, so the test makes its files with a small generator of its own. It draws 1,000
cases from the seed 37, and passes over those that have nothing to change. What it lacks
(read): it does not shrink a case that fails, it saves no regression file, and the gate's
`PROPTEST_CASES` and `PROPTEST_RNG_SEED` do not reach it. The research team kept it so (#123,
D2), because `proptest` would mean writing about 230 lines again.

**Limits on a hostile post.** A body has at most 1 MiB, and memory for it is taken as it
arrives. There is no other limit of our own:

- A form has at most the fields of its record, because every other name and every repeated
  one is refused.
- The text of a value has no limit but that of the body, and the core's of 1 MiB for the text of a
  pack. The loader bounds some values ([ADR 0004](0004-content-pack-format.md): D13, "The first
  record types" and, for what a generator refuses, "What the implementer added").
- `toml_edit` refuses values nested more than 80 deep, and keys of more than 80 parts. The
  two together still allow thousands of tables in each other, and with the 2 MiB of a normal
  thread such a value of 13 KB ended the editors (seen). So the thread of a connection has a
  stack of 128 MiB, as the core's has. In a debug build the deepest value passed with 3 MiB
  too, and not with 2 (seen). The 128 MiB are address space, not memory.
- `toml_edit` and the core take many bytes for a byte of text. The worst post of 1 MB that
  we tried took 981 MB and 3.6 s in a debug build (seen). Only a page of the editors, or a
  program on this machine, can send one.

**Left open.** Two tabs with the same form (#37, Open question 1). A form that is opened,
and saved after another save, sets the old value of every field that it has again (seen).

## Previews and saves (#38, 2026-12-24)

The research team made D1 to D6 of #38 on 2026-12-22 under AGENTS.md rule 12, and changed them in
its comments up to 2026-12-24. The D-numbers in this section are those of #38, unless it says
otherwise. "Save" is again the word of [CONTEXT.md](../../CONTEXT.md). For what milestone 2
adds to a save, the research team decided in #273 (AGENTS.md rule 12): the page of a save and a
run forward read their lines from `Core::save`, as D2, D3 and D4 below now say. State that is
computed when asked for, such as a condition or a wildlife count, needs a public query of the core
and a later Issue: there is no general interface for it. In milestone 2 the editors change records
and create none.

- **Both forms are GETs.** They write nothing, and the server keeps nothing between two
  requests. So each result has a URL, and no body is read. The fields travel in the request
  line, within the 64 KiB of D2 of this ADR. Any web page can make the browser send such a
  request, so the work for each is bounded.
- **D1. Preview.** The form has the seed, the parent and the parameters of one generator of
  `GeneratorSet::standard()`, and for `terrain` also the `region` that the map shows. It starts
  with the parameters of the setting, but that of `region` on a generated body with the chances
  that the game uses there ([ADR 0019](0019-generated-systems.md), D15). The page has the hash of
  the output, and then the entities by slot in a table, or for `terrain` a map of the heights of
  one region. Seeds and hashes are text on the page.
  - **The parent is in the layer in which the game has it.** For `terrain`, `port` and `line`
    that is a body of a pack in the layer `auth`, or a generated one in the layer `gen`
    ([ADR 0019](0019-generated-systems.md), D15, which also has the parent of `system`). For
    `region`, `site` and `resident` it is in the layer `gen`: the game makes the sites of a region
    from its ID in that layer, and generates nothing in a site that a pack made. The seed of a
    generator comes from the whole ID, so in the other layer the page would show what is nowhere
    in the game. Such a parent gets a 422 (PR #211, round 1), and so does one for `site` or
    `resident` that is not directly in a region of a body of a pack or a generated one (#216,
    #290).
    Not checked: that the region has a site with that ID, and that a site is of the kind in the
    form. Both pages say so.
  - Implementer: beside each number the form states the range that the generator takes. The
    generator refuses what is outside it. The upper limits that are fixed numbers are public
    constants of `crates/core/src/generators.rs`, so that the form and the generators share them
    (#214). `the_form_states_the_ranges_that_the_core_takes` in `tests/http.rs` tries each limit.
  - Implementer: the map is an SVG in the page, of 64 by 64 heights that the core gives. Lighter
    is higher, from the lowest height of the map to the highest. So two maps cannot be compared
    by their greys, and the page gives both heights in metres.
  - Implementer: the form starts at the first body of a pack with regions, by ID, and at the region
    and the site of it that come first, whether or not the game has a site there. If no body of a
    pack has regions, the parent is empty.
  - Implementer: the kinds of items for `site` are those of the setting that protect against
    nothing and are no weapon ([ADR 0022](0022-life-wildlife-and-combat.md), E7 and C2) and are
    not in the form.
    `resident` needs the buildings of its site. The preview takes them from `Setting::buildings`
    for a settlement, as the game does (#214;
    `a_preview_of_residents_has_the_homes_and_works_of_the_game` in `tests/http.rs`), and the
    page says so: nobody types them, and without the sentence a reader would take them for input.
  - Implementer (#295): `line` needs the ports of its body. The preview takes them from
    `Setting::line_ports`, as the game has them, so a request runs what a game runs for the ports
    of one body, at most 31 (`what_is_typed_into_the_form_reaches_the_generator` and
    `a_preview_shows_what_the_core_makes_of_the_values_of_the_setting` in `tests/http.rs`).
  - Implementer: what a pack puts in the place of something generated is not shown, and the page
    says so. A preview is what the generator makes, and not the world of the game.
  - Implementer: an input that the form or the generator does not take gets a 422 with the reason
    and with what was typed, as a refused edit does, and no output.
  - The longest one that we tried, a terrain with the 32 octaves that the core allows, took 0.3 s
    in a debug build (seen).
- **D2, D4. The page of a save.** `Core::load` decides whether a file is a save of this setting,
  and gives the load report. Only the header then comes from the file. The entity and fact lines are
  those of `Core::save` of the loaded game (`load` in `crates/editors/src/inspector.rs`), so a new
  save format needs no change here for these lines (#273). They are read as plain JSON with no list
  of the kinds, so a new kind of fact or entity shows without a change here. The names of the lines
  and of their parts are those of the format that the core writes, and a line with another name is
  left out without a word, so a PR that changes these names also changes `inspector.rs`. With the
  pack of its market, site and item taken out, a loaded game wrote the same entity and fact lines as
  its file (`a_save_loaded_without_a_pack_shows_every_line_of_its_file` in `tests/inspector.rs`), so
  the page has no list of lost lines. If the core cannot write the loaded game, the page says why
  instead; no test reaches that. The page writes the values anew: the fields
  of an object are in the order of their names, and a name with one value to it reads
  `rule: market`. The macro state is `Core::market` for each `market` record of the setting. A
  demand shift is macro state too. `Core::market` does not give it
  ([ADR 0011](0011-narrator-interface.md), D4), so it is not in that table: its line, of the kind
  `demand`, is under "Stored entities", and so is that of a suspended line, of the kind `line`
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D42). An error of the load is shown with
  its `Display`.
  - Implementer: each save has one page with all its parts. They come from one load, and a reader
    who looks for the cause of a change needs several of them together.
  - The whole fact log is shown. Paging can wait until a save is large enough to need it (#38).
  - Implementer: a save that does not load gets status 200 with the reason, as a setting that
    does not load does: the reason is what the user came for.
  - Implementer: the load report shows at most 200 characters of a name of a generator or a pack,
    with control characters written out. The core bounds the names in its errors, and not those in
    the report. The header is shown whole.
- **A name from a request is never a part of a path** (#118). It is compared with the names of the
  files in the directory, and any other name gets 404. Implementer: links, pipes, directories and
  names that are not UTF-8 are left out of the list, so they get 404 too. A link could lead out of
  the directory, and reading a pipe could take for ever. A name that is not UTF-8 cannot be
  compared with the text of a request. Not covered (read): a program on this machine that puts a
  link in the place of a file after the list is made.
  - Implementer: a file is read up to the longest save of the core and one byte more. Without
    `--saves`, the page of the saves says how to give a directory. A directory or a file that
    cannot be read gets 500 with the error.
- **D3. Run forward.** One `Wait` of so many whole hours in a copy in memory, so exactly one macro
  tick for each hour. The page has the facts that it added, each market before and after, and each
  entity line that differs, of any kind (#273;
  `a_run_forward_shows_each_entity_line_that_changed` in `tests/inspector.rs`). The table of the
  markets stays, because it also has a market that no tick has changed and so has no line. If the
  save has an open consult, its deadline is at most 10 game minutes after the time of the save, and a
  loaded game has no provider. So if the run is not refused, the outcome of the rule
  `narrator-fallback` is among the facts added ([ADR 0011](0011-narrator-interface.md), D5 and D6).
  The table of the markets has no column for the demand shift: it is in that fact and in its entity
  line, and the ticks after it work out with it what the market uses. The file of the save is only
  read.
  - The most is `MOST_WAIT` of the core in hours, now 720, and the page states it. There is no
    second number in the editors. The number is compared before it is multiplied. 0, a larger
    number and what is no number get a 422 with a message, and nothing runs. 720 ticks from a save
    with 8 facts took 0.04 s in a debug build (seen).
  - The facts added are those from the first place where the two logs differ. A save can end with a
    wait; then the new one makes that fact longer, and the page says so.
  - A market can be at rest, and then no tick makes a fact. If no fact added has a rule as its
    cause, the page says that no rule changed anything.
- **D5. No graph views.** Production chains, factions, the transport network and families have
  nothing to show in milestone 1. Each comes with its system.
- **D6. Severity** medium, for the reasons in #38.

What a GET of these pages can get, besides the refusals of D2 and D3 of this ADR:

| Request | Status |
| :--- | :--- |
| A generator that the core does not have, or for a save or a run forward no name or one that is not in the list of the saves | 404 |
| A preview or a run forward with an input that is not taken | 422 |
| A directory or a file of the saves that cannot be read | 500 |
| All else, also a save that does not load | 200 |

### What A14 relies on

The A14 test, `crates/editors/tests/acceptance/a14_editors.rs`, changes only by the owner's
decision once it is on `main`. This is what it needs. A change of any of it can turn the test red.

- **The demo.** `settings/demo/setting.toml` and `packs/`, copied together, load from the copy.
  The pack `demo` has the `realm` record `auth:/corrowan` with the field `name`, which no other pack
  sets. Some pack overrides a field of another. Some body has regions. A new game with seed 7
  starts, and in a wait of two hours some rule makes a fact.
- **The command line.** `--setting <file>`, and `--saves <directory>`, whose files are listed by
  name.
- **Links,** by their whole text, with no other link of that text before them on the page: a pack's
  ID on `/`, a record's ID on the page of its pack, `Edit in <pack>`, `Generators`, `terrain`,
  `Saves`, and the file name of a save. `Generators` and `Saves` are on each page that the test
  leaves by them.
- **Forms.** An element with the name `name` that takes TOML, and the button `Save`, which leads to
  the merged record. Inputs `seed` and `parent`, and the button `Run`. Every other field of that
  form starts with the setting's value.
- **The merged record.** A row for each field: its name in the `th`, then the value as TOML writes
  it, then the pack that set it.
- **The preview.** In `main`, an element whose whole text is `Content::hash`, and the picture with
  the role `img`.
- **The fact log.** Every fact is on the page to which the link of the save leads. Each row has the
  seq alone in the `th`, then a cell with the time as a word of its own, and cells that contain the
  cause (`player`, or the rule's own name) and the kind (`waited` and `markets`). New columns go at
  the end.
- **A save made before a pack changed** still opens and shows its log.
- **The core's API** that the test calls, with `Params::Terrain` made of exactly `body` and
  `params`.
- **The helpers.** Paths, names and calls of `browser.rs`, `directory.rs` and `editors.rs` in
  `tests/support/`. What is inside them can change.

It does not rest on the format of a save, a count of records or facts, the numbers of the market,
the name of a rule, other rules, the order of the log, other pages, or columns after those named.

## Considered options

- **A front end in JavaScript or WebAssembly (rejected).** It adds a toolchain to CI, and
  every step of A14 is the load of a page or the post of a form.
- **`fantoccini` (rejected).** See D5.
- **`tiny_http` (chosen on 2026-12-22, rejected on 2026-12-23).** When it lets go of a
  request whose body has not been read, it allocates the length that the request declared
  (read), also after a refusal. A web page can post a blob made of many references to a
  small one, so the browser declares a length that it does not hold in memory. On a
  machine with 121 GB of memory a page of another origin ended the editors in this way
  with 256 GiB by `fetch` and with 1 TiB by a form. The form did it from a page marked as
  one from a public address too; there Chrome blocked the `fetch`. With the server of D2
  none of them ended the editors (seen).
  - Not letting go of such a request leaks its connection and a thread. With 1024 open
    files allowed, about 510 of them ended the editors (seen), because `tiny_http` stops
    for good when it cannot accept a connection.
  - A patched copy is a fork that this project would maintain.
- **`axum` (rejected on 2026-12-23).** It was the fallback. It puts an async runtime and
  its crates into a tool for one user (read). The checks that keep web pages out are ours
  with any library, and with one request on each connection little of HTTP is left for one
  to do. If the server of D2 is not enough one day, that is a new decision.
- **Another small server crate (not looked for).** A small crate with few maintainers is
  what failed here.

## Consequences

- The gate runs the browser test and the A14 test twice each: in the step `tests`, which runs
  the whole workspace, and in a step of its own, which fails when the target no longer builds or
  exists. All need the browser, on a developer's machine too.
- The HTTP server is ours to maintain. It has no keep-alive, no `Transfer-Encoding` and no
  TLS. #37 adds the first form, and with it the reading of a body, within the limit of D3.
- The pinned builds are for arm64, like the CI runner. On x86_64 there is no browser test.
- The gate and CI build and check the editors on aarch64 Linux only (#122), and the package of
  record is Linux arm64 (#85). `VISION.md` names no platform. On a Mac we mean them for development
  (decided in #216). CI does not check macOS ([docs/mac.md](../mac.md)). The first code outside the
  tests that rests on a Unix system makes the `.tmp` file with a mode, through `std::os::unix`. No
  `cfg` for another system is there.

## Not verified

- The image behind the CI runner's label, as in ADR 0002. If it is not Debian 12, or the
  script does not run as root, the check of D8 names what is missing.
- That a limit of 10 s never cuts off a real browser on a loaded machine. The browser test
  runs against it; nothing else was tried.
- That the limit on a write ends a wait after 10 s. It is set together with the one on a
  read. A refused form can be a page of 12.6 MB, for a post of 1 MiB. Of one of 10 MB, a
  client that read nothing for 45 s got only the first 4.2 MB (seen). No test covers it.
- The forms of `/edit`, `/preview` and `/forward`, and the header of R7, in real Firefox.
- What the page of a save near the core's limit of 256 MiB takes in general. The page and the lines
  are in memory at the same time as the game. One valid save of 253.8 MiB took 47 s and about
  1.45 GiB of memory, with about 2.2 GiB of address space, in a debug build (seen, #217). Another mix
  of lines, and several such requests at once, were not tried. This was before the pages read their
  lines from `Core::save` (#273), for which `load` holds that copy beside the file; not measured
  since.
- A crash or a power cut while a pack's file is written.
- That the `.tmp` file is removed when writing it fails, for example on a full disk.
