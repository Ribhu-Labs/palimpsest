# Protect the workflow files on the server, and keep installs out of them

A PR's CI runs the PR's own copy of `.forgejo/workflows/gate.yml`, so a PR can
remove the base gate from its own run and still report green (#13). We protect
the workflow files with Forgejo's protected file patterns on `main`, which only
the owner can set, and we move CI's installs into `scripts/ci-install.sh`, so
that the workflow does not have to change when the gate grows.

The research team decided this on 2026-12-22, under the owner's instruction
for that session to send it every `needs-discussion` Issue. The owner did not
decide it in person.

## Considered options

- **Protected file patterns (chosen).** The pattern is
  `.forgejo/**;.gitea/**;.github/workflows/**`. All three directories are in
  it because Forgejo runs the first one that exists. It is the only option
  that does not rest on a commit status.
- **The base gate in a `pull_request_target` workflow (rejected).** That event
  runs the base branch's copy of the workflow, but:
  - its result is a commit status, and any login or same-repository job with
    write access can post any status on any commit. `permissions:` does not
    limit the job's token on this version;
  - it reports a new status context, so it needs a server change too;
  - a stacked PR would be judged by its own base branch's copy;
  - the base gate runs the PR's code, which the Forgejo docs advise against
    under that event;
  - it can be tried only once it is on `main`.
- **`CODEOWNERS` (rejected).** On Forgejo 15 it only requests reviews. Nothing
  inside the repository can restrict a path.

## Consequences

- A PR that adds a toolchain edits `scripts/ci-install.sh`, not the workflow.
- Every change to a workflow file needs the owner: a yes in the Issue, and the
  pattern cleared for the merge and set again after it. The route is in
  [verification.md](../verification.md#keep-the-checks-honest).
- The setting is the owner's to make, after `scripts/ci-install.sh` is on
  `main`. This ADR does not confirm that it is set. Until it is, only review
  and rule 11 stop a workflow change.
- Statuses can still be forged, `teamflow/code-review` included. No option
  here stops that.

## Not verified

The server's behaviour was read in the Forgejo source (tag `v15.0.14`) and the
v15 docs, not run on this server: that it refuses the merge, how it matches
the pattern, and what a job's token can write. Agents cannot read the
protection rule on `main`, so whether one exists, and with which values, is
not known.
