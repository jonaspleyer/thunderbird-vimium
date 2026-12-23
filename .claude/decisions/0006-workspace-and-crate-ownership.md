# [0006] Cargo workspace layout and crate ownership boundary

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (workspace-setup session)
- **Related:** 0001, 0005

## Context / question

The project needs to hold multiple crates with distinct purposes, with one crate that bundles
the rest, and the work is split between two concurrent workstreams ("interface" and
"algorithms"). How is the repository structured and who owns what?

## Decision

The repo is a **virtual Cargo workspace**. The root `Cargo.toml` defines no package; members
are globbed as `crates/*` (so adding a crate never edits the root manifest).

**The one bundling crate** is `crates/plugin` (`thunderbird-vimium-plugin`), a
`cdylib`+`rlib` compiled to wasm and loaded by the JS host. It only bundles: it depends on the
interface and algorithm crates and exposes the host entry points. No feature logic lives in it.

**Ownership boundary — two sides, strictly enforced:**

- **Interface side (Agent 1)** owns everything *outward-facing* — the boundary between
  Thunderbird/JS/WASM and Rust. This includes `crates/plugin`, the abstraction-layer /
  bridge crate(s) it creates, and the Rust↔WASM↔JS glue. It decides the host-facing API and
  the shape of types that cross the wasm boundary.
- **Algorithms side (Agent 2)** owns everything *internal* — the pure-Rust algorithm
  libraries ported from Vimium's design (modes, key handling, hint logic, scrolling model,
  settings, commands). No DOM, no JS, no WASM-binding types in these crates.

**The rule:** an agent does **not** write to the other side's crate code. Shared needs
(e.g. a type that must cross the boundary) are resolved by communication first (see
`AGENTS.md` §8), typically by factoring a small shared "contract" crate per `0005`; its owner
is agreed between the agents.

## Alternatives considered

- Single crate with modules — rejected; no workspace, no clean ownership split, edit contention.
- Explicit `members` list — rejected; forces root-manifest edits on every new crate.

## Consequences

- Both agents can work concurrently with minimal merge contention.
- The async-capability answer and the set of boundary-crossing types are cross-cutting and
  must be coordinated between the two sides before either hard-codes them.
- A `rust-toolchain` / wasm build step is an interface-side concern (Agent 1).
