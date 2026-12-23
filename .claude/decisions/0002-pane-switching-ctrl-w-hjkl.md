# [0002] Switch panes with `Ctrl-w` then `h`/`j`/`k`/`l`

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (initial scaffolding session)
- **Related:** 0003

## Context / question

Thunderbird's 3-pane layout has multiple regions (folder tree, mail/thread list, message
reader, and others). How does the user move focus *between* regions with the keyboard?

## Decision

Movement between panes uses a Vim-window-style chord: **`Ctrl-w` as a prefix, followed by a
direction key** `h`/`j`/`k`/`l`, moving focus left/down/up/right to the adjacent pane in that
direction, mirroring Vim's `Ctrl-w h/j/k/l` window motions.

### Key bindings defined here

- global: `Ctrl-w` `h` → focus the pane to the left
- global: `Ctrl-w` `j` → focus the pane below
- global: `Ctrl-w` `k` → focus the pane above
- global: `Ctrl-w` `l` → focus the pane to the right

## Alternatives considered

- Single-key pane cycling (e.g. `Tab`/`Shift-Tab`) — simpler but non-spatial and clashes with
  Thunderbird's own focus traversal. Not chosen.
- Numbered panes (`Ctrl-w` `1/2/3`) — unambiguous but less Vim-like. Not chosen (may be added
  later as a complement via a new decision).

## Consequences

- Requires a concrete spatial map of which pane is in which direction — this depends on the
  current layout/mode and is an **open follow-up decision** (define the pane adjacency model
  and behaviour at edges / when a pane is hidden).
- `Ctrl-w` must be intercepted before Thunderbird acts on it; verify it does not collide with a
  reserved accelerator (run `/check-decisions`).
