# The licence

Without a licence others have no permission to copy, change or pass on the project, and
`VISION.md` wants them to build on it (#398). The owner decided, on 2026-12-30, in these words:

> Add a licence: AGPLv3

> Version 3 or later. A mod that modifies nothing of this base game is free of the license. At this
> moment, all elements of this repo is AGPLv3+.

The compatibility below is a reading of the research team (#398) and of the implementer, and is not
legal advice.

## Decisions

- **D1. `AGPL-3.0-or-later`.** `Cargo.toml` states it once, in `[workspace.package]`, and each crate takes
  it from there. [`LICENSE`](../../LICENSE) is `https://www.gnu.org/licenses/agpl-3.0.txt`, fetched on
  2026-12-30 and unchanged, SHA-256
  `0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0`.
- **D2. Everything in the repository is under it,** the demo packs, the pieces, `art/` and `golden/`
  too. The licence texts, among them those in `packaging/licenses/`, are not the project's own.
- **D3. A mod that modifies nothing of the base game is free of it,** by the owner's words. Whether a mod
  that copies nothing from this repository, but replaces a record of the base game when it is loaded, is
  free of it is not decided (a comment of 2026-12-30 on #398).
- **D4. The release package has the licence and the source,** `LICENSE` and `source.tar.gz`. Sections 4
  and 6 ask whoever passes the program on for both. The source is in the package because that takes one
  command and 874,350 bytes (run, for commit 86c0280), needs no address (no public one of this repository
  was found in its files), and stays with a copy that is handed on. Section 6(d) also allows the source to
  be offered at the place of the download instead, which serves only while that place is up. It lets
  source lie on a third party's server if clear directions beside the program say where, so `COPYRIGHT`
  points to crates.io for the crates.
  `scripts/release.sh` makes the package. Its cases are in `scripts/test-gate-tests.sh`, among them "the
  package has what it is to have and no more", "source.tar.gz is the source of the commit that BUILD
  names" and "a commit with no LICENSE".
- **D5. The editors need no change.** Section 13 binds somebody who modifies the program and whose users
  interact with it remotely over a network. The editors listen on 127.0.0.1
  (`crates/editors/src/main.rs`), so as they are they have no remote user.
- **D6. `v0.1.0` was tagged before this,** and the package of that commit names no licence (read: its
  `packaging/COPYRIGHT`).

## Compatibility with "version 3 or later"

- **The crates** that `cargo tree` lists for the library and the editors, with the arguments of
  `scripts/release.sh` (run on 2026-12-30), are under MIT, Apache-2.0 or a choice of the two, under
  Unlicense or MIT, or under MPL-2.0.
  - *MPL-2.0*, the `godot` crates: section 1.12 names the AGPL 3.0 "or any later versions" as a Secondary
    License, and section 3.3 lets somebody who combines these crates with a work under that license pass
    them on under it too. No file of these four crates has the notice "Incompatible With Secondary
    Licenses" (searched). Their files stay under the MPL too, and
    `licenses/MPL-SOURCES.txt` in the package says where they are.
  - *Apache-2.0:* section 4 allows other terms for a derivative work as a whole if its own conditions
    are kept. The FSF's license list calls it compatible with version 3 (research; not read again),
    and a recipient of "or later" can take version 3.
  - *MIT and Unlicense:* the FSF's list calls them compatible with the GPL (research; not read again).
- **The Rust standard library:** by the toolchain's `COPYRIGHT-library.html`, almost all its crates are
  under MIT or Apache-2.0, or a choice that has one of them. The one under MPL-2.0 alone is
  `fortanix-sgx-abi`, which by its name is for another platform.
- **Godot 4.8** is under MIT (Expat), with parts under the licences in its `COPYRIGHT.txt`. Research
  went through the names there and found nothing against version 3. `glslang` names GPL 3 or later, with
  an exception, for a Bison parser.
- **The project's own files:** the one piece has no inputs (`packs/demo/pieces/container.json`).
  `scripts/gate.sh`, `.github/pull_request_template.md` and `.forgejo/workflows/gate.yml` began as
  templates of the plugin teamflow, which is under Apache-2.0 and names the owner as its author.

## Not verified

- A real package with these two files: `scripts/release.sh` ran with stand-ins only.
- Whether the package gives all that section 6 asks, such as what counts as Corresponding Source beside
  this repository and the crates.
- Whether there is copyright in files that a language model wrote. The licence holds as far as there is.
- Whether `licenses/` is complete ([ADR 0017](0017-release-package.md), D8).
