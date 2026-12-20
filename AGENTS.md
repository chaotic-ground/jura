# Agents

- Write in English, the chaotic-ground organization's default.
- PR titles become the squash commit and release-please builds the changelog and version from them, so a change that touches only repository files is not `feat` or `fix` (CI checks this).
- Prefer an existing crate over hand-written code; the maintainer would rather take a dependency.
- Clippy runs with `pedantic` and CI denies warnings; fix a lint rather than allow it, and allow one only at the item with a reason.
- Raise `rust-version` in `Cargo.toml` only when a dependency or language feature needs it; CI builds with that version.
- Bump rumdl, actionlint, cargo-deny, cargo-machete and Amber in `.tool-versions`, not in workflows: updatecli moves them there, and `GITHUB_TOKEN` cannot edit workflow files.
- `.tf/` is planned in CI and applied by a maintainer locally, so a change there does nothing until someone applies it.
