# 0024. Closing inactive tabs

- Status: Accepted
- Date: 2026-12-28

## Context

Tabs pile up. Hundreds of forgotten tabs make the switcher hard to use
and keep old pages in the session file. Other browsers offer to close
tabs left unused for a while. Users also select several tabs in the
switcher and close them together.

## Decision

### Closing chosen tabs

The new state command `Command::CloseTabs(ids)` (FFI
`BrowserCommand::CloseTabs`) closes any set of tabs as one batch.
- One `ReopenClosedTab` undoes it, like `CloseOtherTabs`. Only the last
  `MAX_CLOSED_TABS` (25) closed tabs can be reopened, so shells confirm
  before closing more at once.
- Ids that are no longer open are skipped.
- If the active tab closes, the tab that slid into its place is focused.

### Closing inactive tabs

The new policy setting `close_inactive_tabs` (`TabRetention`: never, one
day, one week, 30 days) is off by default.
- It is not a privacy setting. Turning it on or off never makes a policy
  weaker, so it needs no confirmation.
- Settings files keep it under `"close_inactive_tabs"`. Older files read
  it as `never`.

The core records the day each normal tab was last used.
- A tab counts as used when it is shown, when the user leaves it, and
  when the day changes while it is shown.
- The day comes from `set_stats_day` (ADR 0023), so there is still no
  clock in the core. Nothing is recorded before the day is set. A tab
  with no known day is stamped with the current day the first time
  `close_inactive_tabs` runs with the setting on, so it never closes on
  that call.
- The day is saved per tab in the sealed session file (`"used"`). A
  damaged value is rejected like any other bad session field. Tabs from
  older sessions have no day, and are stamped as above. The restored
  shown tab counts as used at restore.
- Burn and every burn path clear the record.

`Core::close_inactive_tabs()` closes the normal tabs not used for the
chosen number of days, as one undoable batch. It closes at most
`MAX_CLOSED_TABS` per call, the longest unused first, so one undo always
brings the whole batch back. The rest close on later calls. It never
closes:
- pinned tabs;
- private tabs (they end with the private session);
- the active tab.

Shells call it after `on_launch` and after `set_stats_day` when the app
returns to the foreground. There is no timer (performance rule 9).

## Consequences

- Forgotten tabs go away on their own when the user asks for it, and one
  undo brings them back.
- Recording use adds two map updates to each command.
  `dispatch_activate_100_tabs` measured 125 ns before and 108 ns after,
  which is within noise.
- `Command` gains a variant. It is a breaking change for code that
  matches it exhaustively, noted in the CHANGELOG. `PrivacyPolicy` and
  `PolicyInfo` gain a field.
