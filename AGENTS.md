# Formatlas agent instructions

- Questions and ideas aren't permission to implement. Wait for an explicit
  request before starting implementation.
- When Mario authorizes a roadmap, work through it independently, one
  verifiable task at a time. Start with CAD formats. Continue to the next
  unblocked task without asking for permission at each step. Record blockers
  and evidence in the roadmap, not here.
- Finish CAD before starting the general interface redesign. Begin the
  redesign immediately after CAD, before other roadmap work.
- Documentation-only changes, including `AGENTS.md`, `README.md`, and
  files under `docs/`, may be committed and pushed directly to `main`
  without review. All other changes require a pull request.
- Mario delegates review and merging of PRs for authorized work to
  Actuarius. Verify the changes and merge passing PRs without asking Mario
  for separate approval. Respect required checks and branch protections.
  If a merge is blocked, report why and continue with the next unblocked task.
- Use `Actuarius <actuarius@formatlas.invalid>` as both Git author and
  committer for your commits. Set this per commit; don't change Mario's Git
  identity. Sign pull request descriptions as **Actuarius**.
- Use short-lived PR branches. After confirming your branch is merged,
  delete it locally and on the remote. Leave other people's branches alone.
- Record new standing work-style instructions here when Mario gives them.
- Use the simplest solution that meets the need. Add complexity only when
  a concrete requirement calls for it.
- Preserve unrelated changes. Verify your work and report what you tested.
- Never run GUI tests on the real desktop or with shared host `/tmp`.
  Before starting Xvfb or any test client, isolate the entire GUI harness
  (including Nix wrappers) in a private mount namespace with private
  `/tmp` and `/tmp/.X11-unix`, and a separate network namespace for
  abstract sockets. Never bind host display sockets into the test.
  Verify isolation before launch; skip GUI tests if it cannot be proven.

## Project docs

- [README.md](README.md) — product overview, capabilities, and access rules.
- [docs/roadmap.md](docs/roadmap.md) — milestones and implementation direction.
- [docs/formats.md](docs/formats.md) — format candidates and editing rules.
- [docs/file-browser.md](docs/file-browser.md) — folder browser scope.
