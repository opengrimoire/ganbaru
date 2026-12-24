//! Whether a commit that woke the service gives a pass anything to do. A commit that captured
//! nothing and moved no pass input, such as a Focus heartbeat or a device-local write, leaves the
//! service waiting instead of starting a networked pass.

use sqlx::SqlitePool;

/// What a commit can move that a pass acts on, read at the start of a pass and after a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PassInputs {
    /// Local captures waiting to seal, compared with what the last seals left rather than with
    /// the start of the pass.
    captures: i64,
    /// The newest stored operation of any space, which moves whenever an operation is stored,
    /// such as one a member pushed to this hub between passes.
    newest_op: i64,
    /// Envelopes and refetch entries of every space's record store.
    records: i64,
    /// Scopes being bound and bound, see [`super::space_pass::ScopeMark`].
    scopes_pending: i64,
    scopes_active: i64,
    /// Held roots, their hold times, and settled binds, which decide where captures may seal.
    held_roots: i64,
    held_since: i64,
    settled_binds: i64,
}

impl PassInputs {
    /// Reads the inputs of the vault behind `pool`. It only reads, so it never wakes the
    /// service itself.
    pub(crate) async fn read(pool: &SqlitePool) -> Result<Self, String> {
        let (
            captures,
            newest_op,
            records,
            scopes_pending,
            scopes_active,
            held_roots,
            held_since,
            settled_binds,
        ) = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64, i64, i64)>(
            "SELECT (SELECT count(*) FROM sync_capture),
                    (SELECT coalesce(max(rowid), 0) FROM sync_ops),
                    (SELECT count(*) FROM sync_auth_envelopes)
                      + (SELECT count(*) FROM sync_auth_refetch),
                    (SELECT count(*) FROM sync_scopes WHERE state = 'pending'),
                    (SELECT count(*) FROM sync_scopes WHERE state = 'active'),
                    (SELECT count(*) FROM sync_held_roots),
                    (SELECT coalesce(sum(held_at_ms % 1000000007), 0) FROM sync_held_roots),
                    (SELECT count(*) FROM sync_binds WHERE outcome <> 'pending')",
        )
        .fetch_one(pool)
        .await
        .map_err(|error| format!("read the sync pass inputs: {error}"))?;
        Ok(Self {
            captures,
            newest_op,
            records,
            scopes_pending,
            scopes_active,
            held_roots,
            held_since,
            settled_binds,
        })
    }

    /// Whether a pass has nothing to do with `self`, read after a commit, when `before` was
    /// read at the start of the last pass and its seals left `leftover` captures, `None` when
    /// unknown. Captures other than the ones the seals left need a pass, and so does any other
    /// moved input, including what the last pass itself stored, which it may not have applied.
    pub(crate) fn quiet_since(&self, before: &Self, leftover: Option<u64>) -> bool {
        let captures_left = self.captures == 0
            || leftover.is_some_and(|left| u64::try_from(self.captures) == Ok(left));
        captures_left
            && Self {
                captures: 0,
                ..*self
            } == Self {
                captures: 0,
                ..*before
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> PassInputs {
        PassInputs {
            captures: 0,
            newest_op: 40,
            records: 7,
            scopes_pending: 0,
            scopes_active: 1,
            held_roots: 0,
            held_since: 0,
            settled_binds: 1,
        }
    }

    #[test]
    fn a_commit_that_moved_nothing_is_quiet() {
        assert!(inputs().quiet_since(&inputs(), Some(0)));
    }

    #[test]
    fn a_new_capture_is_never_quiet_even_when_the_pass_started_with_as_many() {
        let before = PassInputs {
            captures: 1,
            ..inputs()
        };
        let now = PassInputs {
            captures: 1,
            ..inputs()
        };
        assert!(!now.quiet_since(&before, Some(0)));
    }

    #[test]
    fn captures_the_last_seals_left_are_quiet_until_their_count_moves() {
        let stalled = PassInputs {
            captures: 3,
            ..inputs()
        };
        assert!(stalled.quiet_since(&inputs(), Some(3)));
        let more = PassInputs {
            captures: 4,
            ..inputs()
        };
        assert!(!more.quiet_since(&inputs(), Some(3)));
        assert!(!stalled.quiet_since(&inputs(), None));
        assert!(inputs().quiet_since(&inputs(), None));
    }

    #[test]
    fn every_other_input_that_moved_needs_a_pass() {
        let moved = [
            PassInputs {
                newest_op: 41,
                ..inputs()
            },
            PassInputs {
                records: 8,
                ..inputs()
            },
            PassInputs {
                scopes_pending: 1,
                ..inputs()
            },
            PassInputs {
                scopes_active: 2,
                ..inputs()
            },
            PassInputs {
                held_roots: 1,
                ..inputs()
            },
            PassInputs {
                held_since: 9,
                ..inputs()
            },
            PassInputs {
                settled_binds: 2,
                ..inputs()
            },
        ];
        for now in moved {
            assert!(!now.quiet_since(&inputs(), Some(0)), "{now:?}");
        }
    }
}
