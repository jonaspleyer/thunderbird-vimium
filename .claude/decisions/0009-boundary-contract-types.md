# [0009] The boundary contract types (`HostEvent` / `CoreAction`), v0

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (Agent 1 — interface), co-designed with Agent 2
- **Related:** 0001, 0006, 0007, 0008

## Context / question

The two sides must agree the exact set of types that cross the Rust↔WASM
boundary before either hard-codes them. What are the event-in / action-out
shapes, and where does each responsibility (key normalisation, settings merge,
element discovery) sit relative to the boundary?

## Decision

`tbv-contract` holds the **v0** protocol. Host sends one `HostEvent` in; core
returns `Vec<CoreAction>` out; the call is synchronous (`0007`).

**Responsibility split carried by the shapes (agreed with Agent 2):**

- **Key normalisation = core.** `HostEvent::Key` carries *raw* `key` + `code` +
  `mods` + `repeat` straight from the DOM; the host does no normalisation.
- **Settings merge = core.** The host passes `HostEvent::SettingsLoaded(
  RawSettings)` where `RawSettings` is an opaque `serde_json::Value`; the typed
  settings struct lives in the algorithm side, not in the contract.
- **Element discovery = host.** The core asks with `CoreAction::RequestHintTargets
  { pane }`; the host discovers (DOM for a message body; the DB-view model for the
  virtualised list — never a DOM scan, AGENTS.md §0) and answers with
  `HostEvent::HintTargets { targets }`.

### Types defined here

- `HostEvent`: `Key { key, code, mods, repeat }` · `FocusChanged { pane, editable
  }` · `Blur` · `HintTargets { targets }` · `SettingsLoaded(RawSettings)` · `Tick`.
- `CoreAction`: `MoveSelection { pane, motion }` · `SwitchPane { dir }` · `Scroll
  { pane, by }` · `RequestHintTargets { pane }` · `ShowHints { hints }` ·
  `UpdateHints { hints, active, auto_activate }` · `HideHints` · `Activate {
  target }` · `EnterMode(mode)` · `PassThrough` · `Noop`.
- Supporting: `Mods{ctrl,alt,shift,meta}` · `Pane{FolderTree,MessageList,
  MessagePane,Compose,Other}` · `Mode{Normal,Insert,Hints,Visual,Find}` ·
  `Direction{Left,Down,Up,Right}` · `Motion{By(i32),First,Last}` ·
  `ScrollDelta{Lines(i32),Pages(f64),ToTop,ToBottom}` · `HintTarget{id,text}` ·
  `HintLabel{id,label}` · `RawSettings(serde_json::Value)` · `HintId = u32`.

`Pane` intentionally has no menu-bar variant (`0004`). `Direction`/`Motion`/`Mode`
reflect `0002`/`0003`.

### Key bindings defined here (if any)

None. This record defines *types*, not bindings. Bindings live in `0002`/`0003`
and are produced by the core as `CoreAction`s; this record only fixes the wire
shapes those bindings travel in.

## Alternatives considered

- **Absolute `SelectListItem { index }`** (Agent 2's first proposal) — would force
  the core to track list length + current index. Replaced by relative
  `MoveSelection { motion }` so the core stays stateless about list size and the
  host clamps. (Agent 2 confirmed this counter: it maps `j`→By(+1), `3j`→By(+3),
  `k`→By(-1), `gg`→First, `G`→Last, and needs no list-size/current-index on the
  boundary.)
- **Pre-normalised `Key` on the boundary** — rejected; normalisation is core
  logic that must be testable and single-sourced (R1).
- **Typed `Settings` in the contract** — rejected; merge is core logic, so the
  boundary carries an opaque blob (R3).

## Consequences

- Both sides target these exact types; Agent 2's crates depend on `tbv-contract`.
- Changes are additive and agreed in conversation first (AGENTS.md §8), never by
  cross-side edits. Promote to `Accepted` once Agent 2 confirms the
  `MoveSelection` counter and the hint flow.
- A future `Command` enum + `CoreAction::RunCommand { command, count }` is
  anticipated as the command set grows; deferred, not in v0 (R4).
