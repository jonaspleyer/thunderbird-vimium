# [0003] `j`/`k` move within the mail list and the folder list

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (initial scaffolding session)
- **Related:** 0002

## Context / question

Within a list-like pane (the mail/thread list, the folder tree), how does the user move the
selection with the keyboard?

## Decision

When a list pane holds focus, **`j` moves the selection to the next item and `k` to the
previous item**, as in Vim. This applies to at least the mail list and the folder list.

### Key bindings defined here

- mail-list: `j` → select next message
- mail-list: `k` → select previous message
- folder-list: `j` → select next folder
- folder-list: `k` → select previous folder

## Alternatives considered

- Arrow keys only — already Thunderbird's default; the point of this project is Vim motions.
- Reusing Thunderbird's native next/previous-message commands under the hood — likely the
  implementation, but the *binding* is decided here.

## Consequences

- Leaves several list behaviours as **open follow-up decisions**, each to be queried and
  recorded separately when first needed: `gg`/`G` (first/last), `Ctrl-d`/`Ctrl-u` or `{`/`}`
  (page/thread jumps), `h`/`l` on the folder tree (collapse/expand vs. pane switch — note the
  potential overlap with `0002`), counts (e.g. `5j`), and what `j`/`k` do in a threaded view.
- `h`/`l` inside the folder tree must be reconciled with `0002`'s `Ctrl-w h/l`; flag any
  conflict via `/check-decisions`.
