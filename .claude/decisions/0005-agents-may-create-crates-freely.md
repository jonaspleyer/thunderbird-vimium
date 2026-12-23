# [0005] Agents may create new crates freely to abstract over aspects

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (workspace-setup session)
- **Related:** 0001, 0006

## Context / question

As the interface and algorithm work proceeds, how liberal should contributors (including
sub-agents) be about introducing new crates versus keeping everything in a few big crates?

## Decision

**Any agent may create new crates as needed to abstract over a distinct aspect — even small
crates are explicitly allowed and encouraged.** If a concern has a clean boundary (a focused
responsibility, a reusable utility, a type-only "contract" crate, etc.), prefer factoring it
into its own crate over growing an existing one. This rule applies to **all agents** and all
future sessions.

Constraints that still apply:

- New crates go under `crates/` and are picked up automatically by the `crates/*` glob in the
  root workspace manifest — do **not** hand-edit the workspace `members` list.
- A new crate must respect the ownership boundary in `0006`: it belongs to whichever side
  (interface / algorithms) created it, and the other side does not write its code.
- Each new crate stays consistent with the performance north star (`AGENTS.md` §0) and the
  wasm/host split (`0001`).

## Alternatives considered

- Few large crates — simpler dependency graph, but worse separation of concerns and more
  cross-agent edit contention. Not chosen.

## Consequences

- The dependency graph will have many small crates; keep names clear and purposes documented
  in each crate's top-level doc comment.
- `/check-decisions` and reviewers should not treat "another small crate" as a smell — it is
  the sanctioned pattern.
