# 0023. Protection summary counts

- Status: Accepted
- Date: 2026-12-28

## Context

Shields block ads and trackers silently. Users trust a privacy browser
more when it shows what it did: "1,204 trackers blocked this week". The
per-page count (`Tab::blocked_count`) resets on every load, so it cannot
answer that.

Any record of browsing is a privacy risk. The summary must not say
where the user went, and private browsing must leave no trace.

## Decision

The core keeps three counts of blocked requests: today, the last seven
days, and in total.
- Only counts and day numbers are kept. There are no sites, addresses
  or times of day.
- Blocks in private tabs are not counted. Even a number that grows
  would show that private browsing happened.
- Days are whole days since the Unix epoch, in the user's time zone. The
  shell sets the day with `Core::set_stats_day` at launch and when the
  app returns to the foreground. The core reads no clock and has no
  timer (performance rule 9).
- Seven daily counts are kept in a fixed ring, and the total saturates.
  Memory is constant.
- The counts are saved inside the session file (`export_session`,
  optional `"stats"` field), not in a file of their own. The session is:
  - sealed (ADR 0010);
  - never part of a settings export or sync;
  - deleted by every Burn and by clear-on-exit;
  - restored only when the launch does not burn (ADR 0020).

  So burned counts cannot come back after a crash, and no new file or
  shell step is needed.
- Damaged counts are dropped; the tabs still restore. A total below the
  sum of the days counts as damaged. Older sessions without counts
  restore as before.
- Burn resets the counts, because Burn means "erase everything". This
  covers every path: `Command::Burn`, the exit fallback when the engine
  refuses, and a launch that burns. A Burn whose first clear fails
  changes nothing, so the counts stay. The day is kept.

## Consequences

- Shells can show an honest, calm summary without network or telemetry.
  Nothing leaves the device.
- Counting adds about 20 ns to each blocked-request event (64 ns in
  total, budget 200 ns).
- If the shell forgets to set the day, new blocks count on day 0 and the
  saved days fall outside "this week". The total stays correct. The
  shell contract says to set the day before importing.
