# [0011] Minimize dependencies; prompt the developer before adding one

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (workspace-setup session)
- **Related:** 0001, 0005

## Context / question

How liberal should contributors (including sub-agents) be about pulling in third-party
crates / npm packages? Dependencies carry cost: wasm binary size and parse time (the §0
performance north star), build time, supply-chain and audit surface, and long-term
maintenance.

## Decision

**Avoid adding new dependencies to the project.** Prefer the standard library, existing
workspace dependencies, or a small amount of our own code over a new crate.

Before introducing **any** new external dependency (a new entry in a crate's `[dependencies]`
or in root `[workspace.dependencies]`, or a new npm/JS package in `host/`), **stop and prompt
the developer**, explaining:

1. what the dependency is and what it provides;
2. *why* it is needed and why the existing deps / std / a small in-house implementation do
   not suffice;
3. its cost — notably effect on wasm size/parse time (§0), plus build time and audit surface.

Do not add the dependency until the developer approves. This applies to **all agents** and all
future sessions. (Note the tension with `0005`: new *crates of our own* are encouraged, but
new *third-party dependencies* are not — splitting our code into more workspace crates adds no
external dependency and is fine.)

The dependencies already in the workspace at the time of this decision
(`serde`, `serde_json`, `wasm-bindgen`, `js-sys`, `web-sys`, `wasm-bindgen-futures`,
`serde-wasm-bindgen`, `console_error_panic_hook`) are the accepted baseline and need no
re-approval.

## Alternatives considered

- Freely add dependencies as convenient — rejected; conflicts with the performance north star
  and increases audit/maintenance burden.
- Ban all new dependencies outright — too rigid; a well-justified dependency may be the right
  call, so route it through the developer rather than forbidding it.

## Consequences

- `/check-decisions` and reviewers flag any new dependency that landed without a recorded
  developer approval.
- When a dependency is approved, record it (a short note here or a new decision) so the
  rationale is preserved and the baseline list stays current.
