# [0004] The top menu bar is out of scope

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (initial scaffolding session)
- **Related:** —

## Context / question

The goal is to control "every UI element" with the keyboard. Does that include Thunderbird's
top application menu bar (File, Edit, View, Go, Message, Tools, Help)?

## Decision

**No.** The top menu bar is explicitly **out of scope**. The add-on must not bind keys that
target it and must not generate hints for its menus or menu items. Every other actionable UI
region is in scope.

## Alternatives considered

- Include the menu bar via hints — rejected by the developer as out of scope; menu bars are
  already keyboard-accessible through the OS/`Alt` accelerators.

## Consequences

- Hint-generation in the JS host must **exclude** the menu-bar DOM/XUL subtree.
- `/check-decisions` treats any binding or hint that targets the menu bar as a violation.
