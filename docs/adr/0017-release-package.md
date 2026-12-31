# The release package

Each milestone "ends with something the owner plays" (`VISION.md`), and a GM or a modder needs the
editors and the demo packs without building anything. So one command, `./scripts/release.sh`, makes
an archive of the last commit for Linux arm64, and checks a copy that it unpacks from it. Agents build
it, and the owner publishes it.

The research team made the decisions on 2026-12-22 under AGENTS.md rule 12 and ruled on the
implementer's points on 2026-12-25 (#85 and its comments). The numbers are those of #85. "Run" means
run by the implementer of #85 on 2026-12-25 and 2026-12-26 on the aarch64 development host, or by the
research team in a stand-in project where it says so. "Read" means read, not run. What the script
does is in the script; this file has what was decided and why.

## Decisions

- **D1. The archive** `palimpsest-<version>-linux-arm64.tar.gz` and a `.sha256` beside it. It has the
  game, the editors, the packs and the settings, a README, the guide, licence texts and notices (D8), the
  project's licence as `LICENSE`, `source.tar.gz` with the source of the commit
  ([ADR 0023](0023-licence.md)), and a file `BUILD` that names the commit. It has no date, because the
  commit has one. The list is in the case "the package has what it is to have and no more" of
  `scripts/test-gate-tests.sh`. It does not take the place of A15, which asks for the project in the
  editor.
- **D2. Linux arm64 only.** It is the platform of the machine that the agents work on, so they can run the
  package there. x86_64 is the owner's to ask for, and so is macOS ([ADR 0015](0015-godot-binding-and-headless-tests.md), D2).
- **D3. The version** is the file `VERSION`, `0.<milestone>.<fix>`, and `scripts/release.sh` reads it
  there. A version that was published is never built again: a fix raises the last number. The owner's tag
  is `v<version>`. The crates keep the version `0.0.0`, which is not the game's: they are not published
  (`publish` in `Cargo.toml`).
- **D4. The archive is not the same bytes each time.** Two exports of one project differed (research
  team, stand-in), so a checksum names one build. What AGENTS.md rule 4 asks holds all the same: the
  packaged core has to compute the same world. No gate step ran the core's tests in the profile and on
  the architecture that ship, so the gate has one now, `determinism and acceptance tests of the core,
  release`.
- **D5. The build** starts from a clone of the last commit, so that no uncommitted file of the worktree
  gets in. `scripts/release.sh` itself, with the few lines of text that it writes into the package, and the
  two scripts that it sources run as they are in the worktree, committed or not.
  - *A clone and not `git archive`:* the gate searches with `git grep`, which ends with 128 without a
    repository (run). The clone's `.git` names the builder, so the package is put together by name.
  - *The gate runs first, on the clone,* and the script stops if it is red.
  - *The files of the clone have to be the commit's still when the package is put together:* `BUILD` names
    that commit, and the gate, the builds and the export could each leave a file that is then packed. The
    script does not look at `target/` and `godot/.godot/`, where cargo and Godot write.
  - *The builder's paths* are taken out by the compiler (`--remap-path-prefix`), because the research
    team found the home directory in a library built without that. `CARGO_HOME` is one of them: the cut of
    the environment lets it through, and it can lie outside `HOME`. Built without its remap, the editors and
    the library held such a path 57 and 163 times, and with it 0 times (run). The search at the end looks for
    the text of `HOME`, `CARGO_HOME` and the temporary directory in the bytes of each file. It does not see
    into what is compressed, such as the scripts in the pck and `source.tar.gz`, or where a link leads, and
    it looks for no other path. The last lines of the script say so. `source.tar.gz` holds only what is
    committed.
  - *The glibc number of `packaging/README.md` is compared with that of the binaries, and not generated*
    (#345): a placeholder would leave the committed file unreadable for a person. Cases of
    `scripts/test-gate-tests.sh`, such as "a README with another glibc number".
  - *It does not run where `HOME` is a text of the engine itself,* such as `/root`: the search would
    report a leak that is none, after the whole build. So root cannot build a package with that `HOME`.
  - *An archive of the same version in `dist/` is removed before the gate,* so that a run that fails from
    there on leaves none of an older commit to be taken for the new one. A lost archive costs one more
    build, and a published version is not built again (D3). Each case of a run that fails in
    `scripts/test-gate-tests.sh` asks that none is left.
  - *The archive is checked in the temporary directory and only then moved to `dist/`,* so what the
    script puts there was checked.
  - *The exit code of an export says too little* (research team), so its log has the same judge as a
    session's. That judge stays in `scripts/godot-session.sh`, which `scripts/release.sh` sources for its
    functions: two copies could drift.
- **D6. The check** starts the game and the editors from a copy that comes out of the archive. That copy
  differs from the archive in two files: `narrator.toml` is gone, and `override.cfg` is there.
  - *The session is started by `override.cfg`,* which the game of an export reads beside itself. An export
    template ignores `--script` (research team). The script stops if the package has such a file.
  - *`godot/tests/session_package.gd` extends the session of A12 by its path* and overrides three of its
    functions. A12's `_initialize` starts a game from its constant `DEMO`, a path of the project that does
    not lead to the settings in an export: without this override the session passed in the gate and failed in
    the package (run in the review of #85). The override takes the setting of the main scene, and it also
    looks for a `narrator.toml` before the first key. `_open_the_client` takes the scene that the package has
    made already, and another setting in the gate. `_check` ends at a wrong value. A12's own file changes
    only by the owner's decision, so no part of it could be moved out to share.
    - *What follows a change of A12:* what is inside the functions that it takes over as they are, such as
      `_walk`, `_take`, `_drop` and `_save_and_load` (read). With a check inside `_drop` broken in A12's
      file, this session failed (run).
    - *What does not follow:* what A12 has in `_initialize`, which is the order of these steps, the wait and
      the checks around them. The override has a copy of it, made by hand. With a step that fails added
      there in A12's file, this session passed, and that step did not run (run). `_open_the_client` is a
      copy with changes too (read). No step of the gate compares a copy with A12's file (read).
    - *What a change of A12 needs* is the route of [verification.md](../verification.md), "Changing an
      acceptance test on main": the first PR takes this session out, because it does not load without A12's
      file (run). The second, which changes A12, does not bring it back. A third, once the second is on
      main, does, and whoever makes it compares both copies with the new file by hand. From the first until
      the third, `scripts/release.sh` has no session to start.
    - *Why a third* (#333, the owner's choice): while `main` has another test in A12's directory, CI judges
      the second with `main`'s copy of that directory, which lacks the new A12, so this session would not
      find it. `scripts/test-base-gate.sh` shows this with a stand-in gate.
    - It rests on names in A12's file that are no contract. The step `client sessions` of the gate runs it.
      With `_walk` renamed in A12's file it did not load (run).
  - *It runs in the gate too,* because a release build hides the errors of a script (research team). So in
    the package a wrong value ends it with exit code 1 (run).
  - *No consult.* The demo ships `settings/demo/narrator.toml`, which names port 8000 of the machine that
    runs the game ([ADR 0013](0013-http-narrator-provider.md), D5). Three things keep a run from it: the
    script takes the file out of the copy that it checks, the session expects no such file before its first
    key ([ADR 0016](0016-client-rendering-and-floating-origin.md), M6), and the keys that it presses are
    not that of a consult (read).
  - *What ships has the file, and what is checked has not.* The script compares the archive's `narrator.toml`
    with the commit's, takes it out of the copy, and stops if it is still there. So nothing checks the
    packaged game beside the file. No agent starts that by hand either, in a container or not: a consult
    goes to whatever answers at that port, and that can be the owner's model.
  - *The editors* have to answer with the link to the demo pack's page. The status alone does not
    tell: the page for a setting that does not load has the same one (read).
- **D7. The client looks for its data beside the program** in an export (`setting` in `godot/main.gd`):
  the core reads files and not the project. The packs follow from the setting.
- **D8. Licences.** No text may say that `licenses/` is complete, because nothing shows it ("Not verified").
  For the third-party crates that cargo lists, the texts come from their owners' own files, so that nobody
  writes that list by hand, and a crate without one stops the script. The exception is a crate under
  MPL-2.0, whose text and source addresses are there once for all: section 3.2 of that licence asks that
  whoever gets the program is told where the source is (read). It is the research team's reading and no
  legal advice.
  - *The standard library* is prebuilt, and cargo does not list what comes in with it. The toolchain has a
    notice file for it, which goes into the package and is not complete: some crates have no entry with
    their name and version, and `compiler-builtins` has none at all (run). So the licence files of these
    are in `packaging/licenses/rust-std/`, fetched once by hand and checked against the hashes of the
    research team's ruling of 2026-12-26 on #85. `SOURCES.txt` there has the list, the source of each and
    the toolchain that it was made for.
  - *What is added goes by the toolchain's directory of prebuilt libraries,* and not by what the linker
    kept, because a name that is missing in a binary does not show that no code is there. The ruling has
    the comparison as a command, in A2. It is for a person to run and read: it goes by paths that the
    toolchain happens to leave in its files, and a crate without one would pass unseen.
  - *Another toolchain in `rust-toolchain.toml`* stops `scripts/release.sh` (the case "a toolchain that
    SOURCES.txt does not name") until that comparison is made for it, and `SOURCES.txt` and the texts
    follow. The stop compares one line, so it does not show that the list is right. The gate does not make this check.
  - *The stop comes before the gate* (#345, the case "and the gate was not started for that toolchain"),
    because it needs no build. The `export` line that it needs came with it. The gate cuts its environment
    itself and sets these names again (read: `scripts/clean-env.sh`, `scripts/gate.sh`).
  - *That each entry of `SOURCES.txt` has its directory under `packaging/licenses/rust-std/`, and the other
    way round, is not checked* (#345): the file is prose for a person, made by hand for each toolchain, and
    a parser for it would be one more thing to keep.
  - `packaging/licenses/MPL-2.0.txt` is `https://www.mozilla.org/media/MPL/2.0/index.txt`, SHA-256
    `3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04`, fetched on 2026-12-26.
  - The engine's `COPYRIGHT.txt` is the one of its tag. A text made from the engine itself lacked one
    notice (research team).
  - The licence of the project's own files, and what `COPYRIGHT` says of it:
    [ADR 0023](0023-licence.md).
  - A piece whose `.json` has other `inputs` than `none` stops the script. Some such texts bring no
    licence, so that can stop it for nothing. The Issue that adds the first such piece decides
    ([docs/pieces.md](../pieces.md)).
- **D9. The installs** are in `scripts/ci-install.sh`, with no option to leave them out: a part that CI never
  ran would rot. The archive of the export templates has 1.35 GB, and the server gives a range of it, so
  only the one template is fetched. The hashes are in the script. Both the bytes of the range and what
  they unpack to are checked, so an install that fetches other bytes fails. It needs `python3`, to unpack
  the bytes of the range.
  - *`scripts/release.sh` checks the export template and the notices again,* against the hashes in
    `scripts/ci-install.sh`, which stays the only place that holds them (#345): the directory of the install
    is shared by all worktrees of the user, and until then only the install looked at a hash. This finds a
    stale, a damaged and a replaced file, and does not protect from somebody who can change the script too.
    The Godot that makes the export is not checked again. An install that has its stamp is not fetched
    again (`install_dir`), so the reason for a wrong file says to remove the stamp. Cases "an export
    template whose content differs" and "copyright notices of Godot whose content differs".
  - Godot finds the template through a link in a data directory that the script makes. So
    `godot/export_presets.cfg` names no path of a user.
  - The preset exports all resources under `godot/`, the scripts of the sessions too, so the check adds
    nothing to the copy but `override.cfg`.
- **D10. No gate step makes a package.** It would add a build, an export and a session to every PR. If a
  later change breaks the package, the next milestone's package Issue is to find it: an agent and not
  the owner. What each PR does run: the installs, the session, the step of D4, and the cases for
  `scripts/release.sh` in `scripts/test-gate-tests.sh`, with stand-ins for the gate, cargo, rustc,
  Godot, the game, the editors and curl, and for the pins of `scripts/ci-install.sh`.
- **D11. The owner publishes.** No archive is committed, because it would stay in the history. Agents
  create no tag and no release, and push neither. Neither starts a run of CI: `.forgejo/workflows/gate.yml`
  names pull requests, a push to `main` and a start by hand (read).

  The package for the owner is built after the merge, by the host's normal user, in a clean clone whose
  `HEAD` is the merge commit and `origin/main`: `scripts/ci-install.sh`, then `scripts/release.sh`. A clone
  and not a worktree, because a worktree in a scratch directory leaves an entry in the repository when the
  directory is cleared, and no agent may remove that. The owner gets the last lines of the script as it
  printed them: the paths, the size, the SHA-256, the version, the commit, the tag's name, and what was
  checked, searched and not. The agent adds what the script cannot know: that the commit is the PR's merge
  commit, that the directory can be cleared, and that a package built again has another SHA-256.

  The owner then, on Forgejo (read in its source at `v15.0.14`, not clicked through):
  1. checks the file with `sha256sum -c`, unpacks it and plays it;
  2. opens the commit that the script named, and creates the tag `v<version>` from its menu;
  3. makes a release on that tag, and attaches the archive and the `.sha256`;
  4. for a download on GitHub, waits until the mirror has the tag, and makes a release there by hand: the
     mirror carries no release;
  5. if wanted, marks the release as a pre-release, and protects the tags `v*` in the repository's settings.
- **D12. Later milestones.** The script names no milestone. The research team of each run files its package
  as the last Issue: raise `VERSION` to `0.<n>.0`, bring `packaging/README.md` and the session up to that
  milestone's demo, run the script, and mend what broke.
- **D13. Severity** medium, for the reasons in #85.

## Not pinned

No case in `scripts/test-gate-tests.sh` holds these rules of `scripts/release.sh`. Each was taken out
on 2026-12-26, or for #345 on 2026-12-29, alone or together with those like it, and the cases stayed
green. The list has what was tried. It is not shown to be whole.

- **The start:** that it takes no argument; the exit code 2 when the environment cannot be cut;
  `set -euo pipefail`; the temporary directory without a symlink in its path; that the clone is at the
  commit; the form of `VERSION`; that the stops for `HOME` and for a piece come before the gate, and that
  the gate runs before the builds and the export.
- **The toolchain that `SOURCES.txt` names:** that the line is looked for as a text and not as a pattern,
  and in the clone.
- **The engine's files:** that the hashes are those of the clone's `ci-install.sh`.
- **The glibc number:** that the README is read in the clone; that it is compared before the archive is made.
- **What cargo and Godot are told:** `--locked`, no network, no toolchain that installs itself, cargo's
  place in `PATH`, the target, the packages, the paths that the compiler takes out; the debug library, the
  extension's path and the link to the template before the export; that the export is a release of the
  preset.
- **The export's files:** that the program or the pck is missing, and that any of the three is empty.
- **The clone:** `--untracked-files=all`, which is there for a builder whose git shows no untracked file.
- **What is in the files.** The case for the contents knows names. Only the commit in `BUILD`, the address
  of an MPL crate, the commit and the file names of `source.tar.gz` and the presence of `narrator.toml`
  are read. So nothing holds the other lines of `BUILD`, the text around the addresses, or that a licence
  file has the right text.
- **The list of crates:** which crates `cargo tree` is asked for, and what is taken out of its answer; the
  stops for no crate at all and for a crate without a directory; the names of a licence file other than
  `LICENSE`, and that only files in the crate's top directory count.
- **The search for the builder's paths:** that one which could not run counts as a failure; where
  `CARGO_HOME` is if it is not set.
- **The checked copy:** that it comes out of the archive; that its `narrator.toml` is compared by content.
- **The packaged session:** its fixed frame rate, that its output is not held back, and that it starts from
  another directory.
- **The editors:** their own `HOME`, setting and port; the stops for no address and for no answer; the
  status of the answer; how long the script waits; that it stops them.
- **The end:** that `dist/` is made; a move that fails; the text of the hand-over.

Seen red by hand on the real project, with a stand-in for the gate: the library, the packs or the pck
gone from the unpacked copy, a wrong value in the session, a script of the main scene that does not
parse, a crate without its licence file, and the client before D7.

## Not verified

- Whether `licenses/` is complete. By the research team's ruling of 2026-12-26 on #85 (G1), no file there
  covers the start files that the builder's linker adds, code that the Rust tree took from elsewhere other
  than `compiler-builtins`, or origins that comments in the crate `object` name and its licence files do
  not. That Godot's `COPYRIGHT.txt` is complete for its program rests on Godot's documentation.
- That a file named like a licence holds the right text, and what any of these licences asks beyond its text.
- That the prebuilt standard library was built from the published crates whose files are in `rust-std/`, and
  whether code of its `memchr` is in the binaries.
- The package in a window on a real display and with a graphics card.
- The packaged game beside `narrator.toml`, and a consult in it.
- The package on another machine, and on a system older than Debian 12.
- The owner's steps of D11.
