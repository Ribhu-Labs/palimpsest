# The editors: pages from a Rust server, and a browser test with a pinned Chrome

`VISION.md` makes the editors a local web app served by a Rust binary on the core, has
a browser test in the gate drive them, and leaves the front-end technology open. We make
the HTML on the server, with no JavaScript toolchain, and test with a real browser that
`scripts/ci-install.sh` installs. Every request must name the address that the server
printed. One that is not a GET must also come from a page of the editors; a GET is not
checked for that.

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
  - It refuses what it does not understand: 431 for a request line and headers of more
    than 64 KiB, and 400 for what is not a request of HTTP/1.1 or 1.0. #36 (R8) has the
    whole list.
  - It takes no memory by the length that a request declares. No page reads a body yet:
    the server throws away up to 64 MiB of what follows a request, so that the client gets
    its answer, and then cuts the connection.
  - It waits at most 10 s for a client, for each read and each write, and then ends the
    connection. Implementer: a client that stalls before the end of its headers gets no
    answer, because a browser can open a connection before it has a request to send.
  - A connection that cannot be accepted, or a thread that cannot be started, does not end
    the program. Implementer: it waits 50 ms and tries again.
  - There is no cap of our own on open connections: the bound is the number of files that
    the process may open, and a lower one would only be easier to fill. A stalled
    connection gives its place back. With 24 open files allowed and 60 connections that
    sent nothing and stayed open, the next page came after 31 s (seen).
  - There is no clock on the whole life of a connection. A client that keeps sending a
    little is bounded in bytes, not in time. It gains nothing over one that connects
    again.
  - Implementer: each connection has a thread of its own, so a client that stops halfway
    holds up only itself.
  - Implementer: each page is made from the setting's files as they are at that moment.
    An author who corrects a file loads the page again.
- **D3. Safety.** Any web page can make the user's browser send requests to this server,
  and the editors will write files. So:
  - a request must have exactly one `Host` header, with the host and port that the server
    printed, or it gets 403. `localhost` is refused too;
  - a POST must have exactly one `Origin` header, with that same address, or it gets 403.
    Implementer: so must every other method but GET;
  - a body is at most 1 MiB, or the request gets 413. Implementer: so does one that has a
    `Transfer-Encoding` and so gives no length. 1 MiB is as much text as a pack can have
    (ADR 0004, D2). This holds for every method, by the length that the request declares.
    A `Content-Length` that has anything but digits, or that is there twice, gets 400:
    what follows such a request could be read in two ways;
  - nothing is written on a GET. The editors write no file at all yet, and a POST that
    passes these checks gets 405;
  - all text that comes from a pack is escaped in the HTML.

  A form post of the pinned Chrome passed from a page of the editors, and got 403 from
  another server's page and from a `data:` page (seen). Form posts of real Firefox passed
  the same checks of `Host` and `Origin` in the research team's trial (run).
- **D4. Command line.** `palimpsest-editors --setting <setting.toml> [--port <n>]`.
  Implementer: without `--port` it is 0, which takes a free one.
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
- **D8. System libraries.** As root on Debian 12, the script installs `unzip` and the 17
  libraries that the browser needs with apt, from a snapshot with a fixed date. A version
  pinned on the live mirror broke within a week (run). Anywhere else it installs no system
  package. In every case it then runs `ldd` on the browser and the driver, and stops with
  the names of the libraries that are missing. A user without root in a fresh
  `node:24-bookworm` container got 13 names (seen).
- **D9. Flags and cleaning up.** The browser runs with `--headless`, `--no-sandbox` and
  `--disable-dev-shm-usage`, because CI runs as root in a container with 64 MB of
  `/dev/shm`. As root in that container it did not start without `--no-sandbox`; the one
  test there is passed without `--disable-dev-shm-usage` too (seen). The driver picks its
  own port and prints it. The test gives it a directory of its own for temporary files and
  removes it. A drop guard ends the session, then the driver, also when the test fails.
  Killing only the driver left the browser running (seen).
- **D10. Severity** medium, for the reasons in #36.

## What the pages show

- `/` has the setting's packs in load order, each with its version and dependencies.
- `/pack?id=<pack>` has the records of a pack by type.
- `/record?type=<type>&id=<id>` has each field of the merged record: its value as TOML
  writes it, the pack that set it, and the packs that this one overrode, in load order.
  This is the core's conflict report (ADR 0004, D8).
- Implementer: if the setting does not load, each of these shows the loader's report
  instead, with status 200: the report is what the author came for.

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

- The gate runs the browser test twice: in the step `tests`, which runs the whole
  workspace, and in a step of its own, which fails when the target no longer builds or
  exists. Both need the browser, on a developer's machine too.
- The HTTP server is ours to maintain. It has no keep-alive, no `Transfer-Encoding` and no
  TLS. #37 adds the first form, and with it the reading of a body, within the limit of D3.
- The pinned builds are for arm64, like the CI runner. On x86_64 there is no browser test.

## Not verified

- The image behind the CI runner's label, as in ADR 0002. If it is not Debian 12, or the
  script does not run as root, the check of D8 names what is missing.
- That a limit of 10 s never cuts off a real browser on a loaded machine. The browser test
  runs against it; nothing else was tried.
- The limit on a write. It is set together with the one on a read, but no page is long
  enough to make a write wait.
