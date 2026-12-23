# The editors: pages from a Rust server, and a browser test with a pinned Chrome

`VISION.md` makes the editors a local web app served by a Rust binary on the core, has
a browser test in the gate drive them, and leaves the front-end technology open. We make
the HTML on the server, with no JavaScript toolchain, accept requests only from the
editors' own pages, and test with a real browser that `scripts/ci-install.sh` installs.

The research team made decisions D1 to D10 on 2026-12-22 under AGENTS.md rule 12 (#36).
The points marked "implementer" were left open there and settled while building it. "Run"
and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md); "seen" is what the
implementer ran.

## Decisions

- **D1. Front end.** The server makes the HTML: links and forms, with JavaScript written
  by hand only where a page cannot do without it. Assets are compiled in with
  `include_str!`. No Node, bundler or WebAssembly, so CI needs no further toolchain, and
  every state has a URL. No page has JavaScript yet.
- **D2. Server.** `tiny_http` and `form_urlencoded`, bound to `127.0.0.1`. The first line
  that the program prints is its URL. `tiny_http` is barely maintained (its last release
  is from 2022; read). We accept that for a tool with one user on the loopback address.
  The fallback is `axum`.
  - Implementer: each request is answered in a thread of its own. `tiny_http` reads what
    is left of a request's body before it lets go of the request. With one thread for
    all, a client that sent half a body held up every other one (seen).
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
    (ADR 0004, D2);
  - nothing is written on a GET. The editors write no file at all yet, and a POST that
    passes these checks gets 405;
  - all text that comes from a pack is escaped in the HTML.

  Form posts of real Chrome and Firefox passed the checks of `Host` and `Origin` (run).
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

- `/` has the setting's packs in load order, with the version and the dependencies of each.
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

## Consequences

- The gate runs the browser test twice: in the step `tests`, which runs the whole
  workspace, and in a step of its own, which fails when the target no longer builds or
  exists. Both need the browser, on a developer's machine too.
- **A request that says its body is too large for memory ends the program.** `tiny_http`
  reserves the length that the request gives when it lets go of it, also after a refusal.
  On a machine with 121 GB of memory a `Content-Length` of 10^15 bytes aborted the editors,
  and one of 10^11 did not (seen). A browser gives the length of the body that it has, so
  this takes a program on the user's machine, not a web page. The editors hold no unsaved
  state that it could destroy. The way out is the fallback of D2.
- The pinned builds are for arm64, like the CI runner. On x86_64 there is no browser test.

## Not verified

- The image behind the CI runner's label, as in ADR 0002. If it is not Debian 12, or the
  script does not run as root, the check of D8 names what is missing.
