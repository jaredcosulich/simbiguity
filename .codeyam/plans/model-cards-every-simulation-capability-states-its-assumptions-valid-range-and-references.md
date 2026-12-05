---
title: "Model cards: every simulation capability states its assumptions, valid range and references"
mode: ui
createdAt: "2026-12-05T18:37:23Z"
source: manual
---

## Summary

Simbiguity's tests prove the engines match textbook answers, but nothing says *which* physics each engine uses, where it stops being true, or where a learner can read more. A game built on it (the House of Ambiguity) needs to say "this circuit uses ideal batteries and ohmic bulbs" honestly. This plan adds a model card to every capability: the model, its assumptions, its valid range, and cited references. The xtask enforces them and the status page shows them.

## Key Decisions

- **Model cards live in `capabilities.toml`**, next to the tests that prove them. New keys: `model`, `assumptions` (list), `valid_range`, `references` (list of `{ title, url }`).
- **Required for simulation crates** (circuits, physics, and future engines); optional for rendering and animation.
- **Every assumption names a test that shows its edge** where one is possible (for example, `pendulum_large_angle` shows where the small-angle model breaks).
- **References are textbooks and primary sources** (OpenStax, Feynman Lectures, NIST, original papers) with stable URLs.

## Implementation

### 1. Parse the new keys

**File**: `xtask/src/capabilities.rs`

Extend the TOML-subset reader for `assumptions` and `references` (inline tables), and `Capability` with the new fields.

### 2. Enforce them

**File**: `xtask/src/capabilities_tests.rs`

A test fails when a simulation crate's capability lacks `model`, `assumptions` or at least one reference.

### 3. Write the cards

**Files**: `crates/simbiguity-circuits/capabilities.toml`, `crates/simbiguity-physics/capabilities.toml`, `crates/simbiguity-core/capabilities.toml`

### 4. Show them

**File**: `xtask/src/report.rs` (adds the fields to the generated status report) and the status page under `site/status/`

## Reused existing code

- `Capability` and its parser in `xtask/src/capabilities.rs`
- Report generation in `xtask/src/report.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_simulation_capability_has_a_model_card` | 0 | — | required | capabilities missing a card |
| `references_parse_as_title_and_url` | 1 | — | required | |

## Scenarios to Demonstrate

- Status page: the pendulum capability shows "small-angle and exact large-angle", its assumptions, and links
- A capability with no card fails the xtask test with its crate and name