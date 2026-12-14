# Changelog fragments

Each feature, fix, or breaking change adds its own file here instead of editing
`CHANGELOG.md` directly, so parallel plans never conflict on `## [Unreleased]`.

## File format

Create `changelog.d/<slug>.md` with YAML front matter naming one of the four
Keep-a-Changelog subsections (`added`, `changed`, `fixed`, or `breaking`),
followed by one or more Markdown list bullets (`- ...`):

```markdown
---
section: added
---
- **Short summary (`simbiguity-crate`).** One-sentence description of what was
  added and where its demo lives.
```

## Regenerating and releasing

- Regenerate `## [Unreleased]` in `CHANGELOG.md` from all fragments:

  ```sh
  cargo run -p xtask -- changelog
  ```

  `cargo test -p repo-rules` verifies that `## [Unreleased]` matches the
  fragments in this directory and fails if `CHANGELOG.md` is stale.

- Fold all fragments into a release section and delete them when tagging:

  ```sh
  cargo run -p xtask -- release <version>
  ```

  This moves the fragments into `## [<version>]`, empties `## [Unreleased]`,
  deletes the folded `changelog.d/<slug>.md` files (keeping this `README.md`),
  commits the result, and creates the `v<version>` tag. Existing released
  sections in `CHANGELOG.md` are never rewritten.
