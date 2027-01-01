---
title: "Finish "Test `shader_matches_rust_brdf` pins 0 ± 1%" from Layered surfaces: varnish clearcoat, velv…"
mode: backend
createdAt: "2026-12-31T10:48:00Z"
source: proposed-plan
---

## Summary

An open item from the plan `layered-surfaces-varnish-clearcoat-velvet-sheen-brushed-metal-anisotropy-and-rough-metals-that-keep-their-brightness` ("Layered surfaces: varnish clearcoat, velvet sheen, brushed-metal anisotropy and rough metals that keep their brightness"): "Test `shader_matches_rust_brdf` pins 0 ± 1%". That plan's build left it undone or only partly done, and this plan finishes it.

## What the source plan asked for

The plan's `### Test `shader_matches_rust_brdf` pins 0 ± 1%` section could not be found in its Implementation section, so it is not quoted here. Read the plan at `.codeyam/plans/completed/layered-surfaces-varnish-clearcoat-velvet-sheen-brushed-metal-anisotropy-and-rough-metals-that-keep-their-brightness.md`.

## Why it was left open

The reviewer found this only partly done: crates/simbiguity-render/src/brdf.rs:818

## Implementation

### 1. Finish "Test `shader_matches_rust_brdf` pins 0 ± 1%"

Confirm what is already in place at the evidence location above, then finish what the quoted section asks for.