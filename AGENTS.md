# AGENTS.md — development guide for `thunderbird-vimium`

This file governs how any AI agent (and any human) works in this repository. Read it fully
before writing code. It is auto-loaded into every new Claude session via `CLAUDE.md`.

---

## 0. North star: performance is the top priority

**Performance is the single most important characteristic of this project — above feature
count, above elegance, above everything else.** A Vim-style keyboard layer is only worth
using if it feels *instant*: keystrokes must never lag, and the UI must never stutter because
of us. Every design and implementation choice is judged first by its effect on latency and
responsiveness.

Concretely, this means:

- **Input-to-response latency is the headline metric.** The path from a keypress to the
  resulting action (selection move, pane switch, hint activation) must feel immediate. When a
  trade-off pits convenience against this, responsiveness wins.
- **Keep the wasm boundary cold on the hot path.** Minimise and batch event/action crossings;
  never route per-keystroke handling through a privileged Experiment round-trip. Favour
  designs where the core decides locally and the host applies in one step.
- **Never scan the whole DOM when a model will do.** Hinting the virtualized mail list must be
  driven by the DB-view model, not `querySelectorAll`; avoid forced reflows
  (`getBoundingClientRect`/`getComputedStyle`) on large trees. (See `REPORT.md` §6 for the
  concrete cost list — those caveats are binding constraints, not footnotes.)
- **Scope and remove listeners aggressively.** Capture only the events a mode needs, and tear
  listeners down when the mode is inactive so we don't tax Thunderbird's own hot paths.
- **Measure, don't assume.** When a change could affect responsiveness, benchmark or profile
  it; if it's untested on a real build, say so. A feature that regresses perceived latency is
  not done.

If a decision in `.claude/decisions/` or a requested feature would meaningfully hurt
performance, **raise it with the developer** rather than shipping it quietly.

---

## 1. What we are building

A Thunderbird add-on that brings **Vimium-style keyboard control** to Thunderbird: hint-based
element selection (press `f` to label every actionable element, then type the label to
activate it) and **Vim motions for navigating the UI** — the mail list, the folder tree, and
movement *between* panes.

**Scope of control:** every UI element **except the top menu bar** (File, Edit, View, Go,
Message, Tools, Help). The menu bar is explicitly out of scope.

**Guiding example (already decided — see `0002`):** when focus is in the mail list, `j`/`k`
move between messages; the same in the folder list. To move *between* panes (e.g. from the
mail list to the folder list) the keys are `Ctrl-w` followed by `h`/`j`/`k`/`l`, mirroring
Vim window motions.

---

## 2. Hard architectural constraint — read this before proposing anything

**A Thunderbird add-on runs JavaScript. There is no pure-Rust Thunderbird extension, and
Rust cannot be loaded directly by Gecko.** Do not attempt to produce an `.xpi` that is "just
Rust". Any plan that assumes otherwise is wrong and must be stopped.

The way this project is "in Rust" is:

```
            ┌───────────────────────────────────────────────┐
            │  Rust core  →  compiled to WebAssembly (wasm)  │   ← all the logic lives here
            │  • key-sequence parser / mode state machine    │
            │  • hint-label generation & matching            │
            │  • command dispatch, settings model            │
            │  • pure, deterministic, unit-tested in Rust    │
            └───────────────────────────────────────────────┘
                      ▲  events in            actions out  │
                      │  (serde-serialised messages)       ▼
            ┌───────────────────────────────────────────────┐
            │  JS host layer (the actual MailExtension/.xpi) │   ← all I/O lives here
            │  • WebExtension manifest, background script     │
            │  • Experiment API into messenger.xhtml (chrome) │
            │  • DOM / XUL element discovery & activation      │
            │  • keyboard capture, overlay rendering (CSS)     │
            │  • loads & drives the wasm module                │
            └───────────────────────────────────────────────┘
```

**The boundary rule:** everything that touches the DOM, XUL, the WebExtension/`messenger.*`
APIs, or the Thunderbird chrome window lives in the **JS host**. Everything that is pure
logic/state lives in the **Rust→wasm core**. The two sides talk only through a small,
serde-serialisable message protocol (host sends normalised events in; core returns a list of
actions to perform). Keep that protocol narrow — every crossing is a wasm boundary call.

Reaching the main window UI (folder tree, mail list, toolbars) is **only** possible through a
privileged **WebExtension Experiment**; standard content scripts cannot touch the chrome. See
`REPORT.md` (§3, §4B) for the full analysis, and `tbkeys` for a reference Experiment.

> This whole architecture is itself a ratified-but-confirmable decision: see
> `.claude/decisions/0001-architecture-rust-wasm-bridge.md`. If the developer rejects the
> wasm approach, **stop and re-plan** — do not improvise.

---

## 3. Use Vimium as inspiration, not as a dependency

Vimium is vendored read-only at `vimium/` (git submodule, MIT). **We do not ship or import
its code** — we reimplement its *structure and proven behaviours* in Rust. Treat it as the
reference design. Suggested module mapping:

| Vimium source (reference) | Our Rust module (`core/src/…`) | Lives in Rust? |
|---|---|---|
| `lib/handler_stack.js` | `handler_stack.rs` — mode/event stack | ✅ pure logic |
| `content_scripts/mode*.js` | `mode/` — normal, insert, visual, find, hints | ✅ pure logic |
| `lib/keyboard_utils.js` | `keys.rs` — key normalisation + sequence parsing | ✅ pure logic |
| `content_scripts/link_hints.js` | `hints.rs` — label generation & matching | ✅ *logic only* |
| `lib/settings.js` | `settings.rs` — settings schema & merge | ✅ pure logic |
| `background_scripts/commands.js` | `commands.rs` — command registry & dispatch | ✅ pure logic |
| `lib/rect.js` | `geometry.rs` | ✅ pure logic |
| element **discovery/activation**, overlay **rendering**, scrolling | **JS host** | ❌ host-side |

Note the split inside link-hints: Vimium's *which DOM nodes are clickable* and *draw the
markers* belong in the **JS host** (and must be extended for XUL widgets — `toolbarbutton`,
`menuitem`, `menulist`, and the virtualized message list, which should be hinted from the
DB-view model, **not** by scanning the DOM). The *label alphabet, assignment, and
incremental matching* belong in the Rust core. When in doubt, re-read the relevant Vimium
file first and port the idea, not the JavaScript.

---

## 4. The Decision Protocol  ← the most important rule in this repo

Vimium-like navigation is full of choices that are **the developer's to make, not the
agent's**: which key does what, how modes nest, what happens on conflicts, which elements are
hintable, how panes are modelled. **These must never be guessed.**

### 4.1 When you hit a decision, STOP and ask

A **decision** is any user-facing or behavioural choice, including (non-exhaustive):

- key bindings and chords (e.g. "what switches panes?", "what does `gg` do here?");
- mode semantics (when to enter/leave insert mode; what passes through to Thunderbird);
- which UI elements are reachable / hintable, and in what order;
- the pane model and how focus moves between regions;
- collisions with Thunderbird's built-in shortcuts or reserved accelerators;
- fallback / error behaviour that the user will notice;
- anything that contradicts or extends an existing decision record.

When you reach one:

1. **Do not implement a guess.** Stop the relevant work.
2. **Query the developer** using the `AskUserQuestion` tool — present the concrete options,
   your recommendation, and the trade-offs. Reference any related decision records by number.
3. Once the developer answers, **record it** (§4.2) *before* writing the code it governs.

What is **not** a decision (just do it, and leave a short code comment): internal naming,
file layout within an agreed module, obvious language idioms, test scaffolding, formatting,
and anything with a single sensible default that the user will never perceive.

### 4.2 Recording a decision

Every ratified decision becomes a numbered record under `.claude/decisions/`:

- Copy `.claude/decisions/TEMPLATE.md` to `.claude/decisions/NNNN-short-slug.md`
  (`NNNN` = next free zero-padded number).
- Fill in every field. The **decider is always the developer**; the agent only drafts.
- Add **exactly one line** to `.claude/decisions/INDEX.md` (see its header for the format).
- The `/new-decision` slash command automates this.

### 4.3 How decisions reach future sessions

`.claude/decisions/INDEX.md` is imported by `CLAUDE.md`, so the one-line ledger of every
decision is loaded into **every new Claude instance automatically**. Before implementing
anything a decision governs, **open and read the full record**, not just the index line.
Treat ratified decisions as binding. Never silently override one — if reality forces a
change, raise it with the developer and supersede the record (status `Superseded by NNNN`),
never edit history away.

---

## 5. The contradiction / accuracy check

The decision log must stay internally consistent. Run the **`/check-decisions`** command:

- before starting a new feature that touches navigation or key handling;
- after adding or changing any decision record;
- whenever the developer asks "are our decisions still consistent?".

It scans every record for duplicate/conflicting key bindings, contradictory statements,
collisions with the out-of-scope menu bar or reserved shortcuts, dangling references, and
status inconsistencies. **It must not auto-resolve anything** — it reports findings and the
**developer resolves each one** (typically by ratifying a superseding decision). See
`.claude/commands/check-decisions.md` for the exact procedure.

---

## 6. Repository layout (target)

The repo is a **virtual Cargo workspace** (`0006`). The root `Cargo.toml` is package-less and
globs members as `crates/*`, so adding a crate never edits the root manifest. Agents create
crates freely, even small ones (`0005`).

```
thunderbird-vimium/
├── AGENTS.md                 ← this file
├── CLAUDE.md                 ← auto-load shim (imports AGENTS.md + decisions index)
├── REPORT.md / report.html   ← the feasibility study that motivates the design
├── Cargo.toml                ← virtual workspace root (members = crates/*)
├── crates/
│   ├── plugin/               ← THE bundling crate → wasm (cdylib). interface side.
│   ├── <interface crates>/   ← outward-facing TB↔WASM↔Rust bridge. interface side (Agent 1).
│   └── <algorithm crates>/   ← pure-Rust internal libs (modes, keys, hints, …). (Agent 2).
├── host/                     ← the JavaScript MailExtension (.xpi source)   [interface side]
│   ├── manifest.json
│   ├── background/           ← background script, loads the wasm module
│   ├── experiment/           ← privileged Experiment API into messenger.xhtml
│   ├── content/              ← message-display & compose scripts (non-chrome targets)
│   └── pkg/                  ← wasm-bindgen output (generated; git-ignored)
├── vimium/                   ← read-only reference submodule (MIT) — never imported
└── .claude/
    ├── decisions/            ← one ratified decision per file + INDEX.md + TEMPLATE.md
    └── commands/             ← /new-decision, /check-decisions
```

**Ownership (strict — `0006`):** the **interface side** owns `crates/plugin`, all bridge
crates, and `host/`; the **algorithms side** owns the pure-Rust algorithm crates. Neither
side writes the other's crate code; shared boundary types are agreed by communication first
(§8), usually via a small shared "contract" crate (`0005`).

---

## 7. Working agreements

- **Performance comes first** (§0). Judge every change by its effect on input latency and
  UI responsiveness before anything else.
- **Minimize dependencies** (`0011`). Prefer std / existing workspace deps / a little of our
  own code. Before adding any new third-party dependency, stop and ask the developer, with
  the reason and its cost (esp. wasm size). Splitting our own code into more crates is fine
  (`0005`); new external deps are not, without approval.
- **Rust core is pure and testable.** No `wasm_bindgen` types leaking logic; keep the state
  machine runnable under a plain `cargo test` on the host target.
- **Keep the wasm boundary small and serde-based.** Every event/action crossing is a cost
  (see `REPORT.md` §6); do not design chatty per-keystroke round-trips through privileged
  Experiment code.
- **Respect the scope line:** never bind or hint the menu bar.
- **Don't guess user-facing behaviour** — §4 is not optional.
- **Verify before claiming.** If something is untested on a real Thunderbird build, say so.
- Confirm Thunderbird API/version facts against `REPORT.md` and the live docs, not memory.

---

## 8. Multi-agent collaboration

Development is split across two concurrent sides with a **strict ownership boundary** (`0006`):

- **Interface side (Agent 1)** — outward-facing: `crates/plugin`, the bridge crate(s), the
  Rust↔WASM↔JS glue, and `host/`. Owns the host-facing API and the set of types that cross
  the wasm boundary.
- **Algorithms side (Agent 2)** — internal: the pure-Rust algorithm crates ported from
  Vimium's design. No DOM/JS/WASM-binding types.

Rules:

1. **Never write the other side's crate code.** Edits stay within your own crates.
2. **Communicate frequently.** Use `SendMessage` to share developments that could affect the
   other side — new boundary types, a changed API shape, the async-support answer, a perf
   constraint. Discover the other agent with `ListAgents`.
3. **Resolve before applying.** If you need a change in the other side's code, request it and
   agree on it *before* anyone edits — do not reach across the boundary.
4. **Shared boundary types** (types that must cross Rust↔WASM) are agreed jointly, usually by
   factoring a small shared "contract" crate (`0005`); its owner is agreed between the agents.
5. **Behavioural choices still follow §4** — query the developer and record a decision; do not
   let one agent unilaterally settle a user-facing behaviour.
6. Agents may spawn further sub-agents for their own side's work (`0005` applies to crates).
