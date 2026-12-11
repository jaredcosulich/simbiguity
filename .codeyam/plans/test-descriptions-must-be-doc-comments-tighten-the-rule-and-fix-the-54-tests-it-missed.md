---
title: "Test descriptions must be doc comments: tighten the rule and fix the 54 tests it missed"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
---

## Summary

`CLAUDE.md` requires a `///` description comment directly above every `#[test]`. The rule's check doesn't enforce that. `comment_above` in `repo-rules/src/test_descriptions.rs` (near line 228) accepts a plain `//` line as well as `///`. As a result, whole acceptance suites shipped with no doc comments. At `v0.2.0`:

| File | Tests | With `///` |
|---|---|---|
| `crates/simbiguity-hemodynamics/src/tests.rs` | 19 | 0 |
| `crates/simbiguity-signals/src/tests.rs` | 16 | 0 |
| `crates/simbiguity-perception/tests/acceptance.rs` | 11 | 0 |
| `crates/simbiguity-rhythms/tests/acceptance.rs` | 8 | 0 |

There may be more. The new check will find them.

## Implementation

### 1. Tighten the check

**File**: `repo-rules/src/test_descriptions.rs`

`comment_above` accepts only `///` lines. Attributes between the comment and `#[test]` stay allowed, as they are now. Add a unit test showing a test preceded only by `// description` fails, and one preceded by `/// description` passes.

### 2. Fix every test the tighter check flags

Turn each `//` description into a `///` comment written for a learner: what the test proves and why it matters, as in the neurons and learn crates. Don't just swap the slashes where the text is a terse label. Change no test logic.

## Rules

- No test logic changes, and no test removed.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `plain_comment_is_not_a_test_description` | 1 | exact | required | the check rejects a `#[test]` described only by `//` |
| `tests_without_doc_comment` | 0 | exact | required | `#[test]` functions in the workspace with no `///` description directly above |
