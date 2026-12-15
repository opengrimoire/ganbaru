-- Indexes the Calendar window read selects templates through, so a window read costs what the
-- window holds rather than every event of the vault. Timed events are found by the end of their
-- span on the julian day scale, all-day events by the date of their end, and recurring templates
-- through a partial index of the ones with a rule.
CREATE INDEX idx_calendar_events_recurring ON calendar_events(id)
  WHERE rrule IS NOT NULL AND rrule <> '';
CREATE INDEX idx_calendar_events_all_day_end ON calendar_events(substr(end_time, 1, 10))
  WHERE all_day = 1;
CREATE INDEX idx_calendar_events_timed_end ON calendar_events(julianday(end_time))
  WHERE all_day = 0;
