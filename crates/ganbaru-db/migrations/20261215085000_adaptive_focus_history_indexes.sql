-- Indexes the adaptive Focus history reads walk from the newest entry back to their limit, so a
-- phase transition reads the recent history it uses rather than sorting all of it.
CREATE INDEX idx_pomodoro_segments_finished_planned_start ON pomodoro_segments(planned_start)
  WHERE status IN ('completed', 'interrupted');
CREATE INDEX idx_distractions_block_events_occurred ON distractions_block_events(occurred_at);
