// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! The solve log: sessions and their solves, as plain data.
//!
//! [`SolveLog`] keeps solves in recording order and is edited through methods
//! that return typed errors, so every mutation is unit-tested without a UI.
//! It serialises to the JSON text kept in local storage; deserialising goes
//! through the `cubeccino-core` types, which re-validate every field, so
//! hand-edited or imported text cannot smuggle in an out-of-range time or an
//! over-long comment.

use std::collections::{HashMap, HashSet};

use cubeccino_core::{
    Comment, CoreError, Penalty, Puzzle, Session, SessionId, SessionName, Solve, SolveId, UtcMillis,
};
use serde::{Deserialize, Serialize};

/// Why a mutation of the log failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SolveLogError {
    /// No solve in the log has this identifier.
    #[error("no solve with id {0}")]
    UnknownSolve(SolveId),
    /// A session's name was rejected. The names come from
    /// [`Puzzle::display_name`], so this does not happen for any puzzle.
    #[error("invalid session name: {0}")]
    SessionName(CoreError),
}

/// A solve taken out of the log, with the place it held, so it can be put
/// back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedSolve {
    solve: Solve,
    /// Where the solve was, as a fallback.
    index: usize,
    /// The solve that came just before it, so the restore can find its place
    /// again even if the log has been rearranged, as a merge with the stored
    /// log does.
    after: Option<SolveId>,
    /// The solve that came just after it, for when the one before is gone too.
    before: Option<SolveId>,
}

impl DeletedSolve {
    /// Moves the remembered index later by `by`, for solves that have been put
    /// in front of everything since: the stored history a merge prepends.
    pub const fn shift_index(&mut self, by: usize) {
        self.index = self.index.saturating_add(by);
    }

    /// The deleted solve.
    #[must_use]
    pub const fn solve(&self) -> &Solve {
        &self.solve
    }
}

/// Every session and solve the user has recorded.
///
/// Solves are in recording order, oldest first. A puzzle's default session is
/// the first session of that puzzle, created on demand by
/// [`SolveLog::session_for`].
///
/// Deserialising checks the records against each other, not only one by one:
/// see [`StoredLogError`]. A log that fails is refused whole, so the app keeps
/// the stored text instead of overwriting it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawSolveLog")]
pub struct SolveLog {
    sessions: Vec<Session>,
    solves: Vec<Solve>,
}

/// A stored log as it is read, before its records are checked against each
/// other.
#[derive(Deserialize)]
struct RawSolveLog {
    sessions: Vec<Session>,
    solves: Vec<Solve>,
}

/// Why a stored log was refused: its records contradict each other.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoredLogError {
    /// Two sessions have the same identifier.
    #[error("two sessions share the id {0}")]
    DuplicateSession(SessionId),
    /// Two solves have the same identifier.
    #[error("two solves share the id {0}")]
    DuplicateSolve(SolveId),
    /// A solve names a session the log does not have.
    #[error("solve {solve} belongs to the unknown session {session}")]
    UnknownSession {
        /// The solve.
        solve: SolveId,
        /// The session it names.
        session: SessionId,
    },
    /// A solve's puzzle is not its session's puzzle.
    #[error("solve {0} is for a different puzzle than its session")]
    PuzzleMismatch(SolveId),
}

impl TryFrom<RawSolveLog> for SolveLog {
    type Error = StoredLogError;

    fn try_from(raw: RawSolveLog) -> Result<Self, Self::Error> {
        let mut session_puzzles = HashMap::with_capacity(raw.sessions.len());
        for session in &raw.sessions {
            if session_puzzles.insert(session.id, session.puzzle).is_some() {
                return Err(StoredLogError::DuplicateSession(session.id));
            }
        }
        let mut seen = HashSet::with_capacity(raw.solves.len());
        for solve in &raw.solves {
            if !seen.insert(solve.id) {
                return Err(StoredLogError::DuplicateSolve(solve.id));
            }
            match session_puzzles.get(&solve.session_id) {
                None => {
                    return Err(StoredLogError::UnknownSession {
                        solve: solve.id,
                        session: solve.session_id,
                    });
                }
                Some(puzzle) if *puzzle != solve.puzzle => {
                    return Err(StoredLogError::PuzzleMismatch(solve.id));
                }
                Some(_) => {}
            }
        }
        Ok(Self {
            sessions: raw.sessions,
            solves: raw.solves,
        })
    }
}

impl SolveLog {
    /// The default session of `puzzle`: the first session of that puzzle.
    fn default_session(&self, puzzle: Puzzle) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|session| session.puzzle == puzzle)
    }

    /// The identifier of `puzzle`'s default session, creating the session on
    /// demand.
    ///
    /// A new session is named after the puzzle and stamped with `created_at`;
    /// `new_id` is only called when one is created, so the caller supplies
    /// identifiers and the log stays deterministic in tests.
    ///
    /// # Errors
    ///
    /// Returns [`SolveLogError::SessionName`] if the puzzle's name is not a
    /// valid session name, which no puzzle's is.
    pub fn session_for(
        &mut self,
        puzzle: Puzzle,
        created_at: UtcMillis,
        new_id: impl FnOnce() -> SessionId,
    ) -> Result<SessionId, SolveLogError> {
        if let Some(session) = self.default_session(puzzle) {
            return Ok(session.id);
        }
        let name = SessionName::new(puzzle.display_name()).map_err(SolveLogError::SessionName)?;
        let id = new_id();
        self.sessions.push(Session {
            id,
            puzzle,
            name,
            created_at,
        });
        Ok(id)
    }

    /// How many solves the log holds, of every puzzle.
    #[must_use]
    pub const fn solve_count(&self) -> usize {
        self.solves.len()
    }

    /// Appends a solve.
    pub fn record(&mut self, solve: Solve) {
        self.solves.push(solve);
    }

    /// The solve with this identifier.
    #[must_use]
    pub fn solve(&self, id: SolveId) -> Option<&Solve> {
        self.solves.iter().find(|solve| solve.id == id)
    }

    fn solve_mut(&mut self, id: SolveId) -> Result<&mut Solve, SolveLogError> {
        self.solves
            .iter_mut()
            .find(|solve| solve.id == id)
            .ok_or(SolveLogError::UnknownSolve(id))
    }

    /// Replaces a solve's penalty. The raw time is kept, so the penalty can
    /// be changed again.
    ///
    /// # Errors
    ///
    /// Returns [`SolveLogError::UnknownSolve`] if there is no such solve.
    pub fn set_penalty(&mut self, id: SolveId, penalty: Penalty) -> Result<(), SolveLogError> {
        self.solve_mut(id)?.penalty = penalty;
        Ok(())
    }

    /// Replaces a solve's comment; `None` removes it.
    ///
    /// # Errors
    ///
    /// Returns [`SolveLogError::UnknownSolve`] if there is no such solve.
    pub fn set_comment(
        &mut self,
        id: SolveId,
        comment: Option<Comment>,
    ) -> Result<(), SolveLogError> {
        self.solve_mut(id)?.comment = comment;
        Ok(())
    }

    /// Removes a solve, keeping what [`SolveLog::restore`] needs to put it
    /// back.
    ///
    /// # Errors
    ///
    /// Returns [`SolveLogError::UnknownSolve`] if there is no such solve.
    pub fn delete(&mut self, id: SolveId) -> Result<DeletedSolve, SolveLogError> {
        let index = self
            .solves
            .iter()
            .position(|solve| solve.id == id)
            .ok_or(SolveLogError::UnknownSolve(id))?;
        let after = index
            .checked_sub(1)
            .and_then(|previous| self.solves.get(previous))
            .map(|solve| solve.id);
        let before = self.solves.get(index + 1).map(|solve| solve.id);
        Ok(DeletedSolve {
            solve: self.solves.remove(index),
            index,
            after,
            before,
        })
    }

    /// Puts a deleted solve back where it was among its neighbours, which stays
    /// right when the log was rearranged meanwhile, as a merge with the stored
    /// log does. It goes just after the solve that preceded it; if that one is
    /// gone, just before the one that followed it; if both are gone, or it had
    /// none, at the index it held, or at the end if the log has fewer solves
    /// now. A solve that is already in the log is left alone, so restoring
    /// twice does not duplicate it.
    ///
    /// A merge can also fold the solve's session into another one of the same
    /// puzzle while it is deleted. The solve is then pointed at that puzzle's
    /// default session, so it never comes back belonging to a session the log
    /// no longer has.
    pub fn restore(&mut self, deleted: DeletedSolve) {
        if self.solve(deleted.solve.id).is_some() {
            return;
        }
        let mut solve = deleted.solve;
        if !self
            .sessions
            .iter()
            .any(|session| session.id == solve.session_id)
        {
            // A session is only dropped by folding it into one of the same
            // puzzle, so there is one; with none, the solve has nowhere to
            // belong and is not put back.
            let Some(session) = self.default_session(solve.puzzle) else {
                return;
            };
            solve.session_id = session.id;
        }
        let position_of = |wanted: SolveId| self.solves.iter().position(|other| other.id == wanted);
        let index = deleted
            .after
            .and_then(position_of)
            .map(|position| position + 1)
            .or_else(|| deleted.before.and_then(position_of))
            .unwrap_or_else(|| deleted.index.min(self.solves.len()));
        self.solves.insert(index, solve);
    }

    /// The 1-based place of the solve `id` in its puzzle's list, oldest first,
    /// which is the number the list shows. `None` for an unknown solve, or one
    /// outside the puzzle's default session.
    #[must_use]
    pub fn number_of(&self, id: SolveId) -> Option<usize> {
        let solve = self.solve(id)?;
        self.solves_for(solve.puzzle)
            .iter()
            .position(|listed| listed.id == id)
            .map(|index| index + 1)
    }

    /// The solves of `puzzle`'s default session, oldest first.
    #[must_use]
    pub fn solves_for(&self, puzzle: Puzzle) -> Vec<&Solve> {
        let Some(session) = self.default_session(puzzle) else {
            return Vec::new();
        };
        self.solves
            .iter()
            .filter(|solve| solve.session_id == session.id)
            .collect()
    }

    /// Folds the log stored on disk together with what was recorded in memory
    /// while it was still being read.
    ///
    /// The stored log comes first. A session recorded in memory for a puzzle
    /// the stored log already has is folded into the stored session: its
    /// solves are re-pointed to the stored session. A solve whose identifier
    /// is already stored is dropped, the stored copy winning; the rest are
    /// appended after the stored solves in their own order.
    pub fn merge_loaded(&mut self, stored: Self) {
        let in_memory = std::mem::replace(self, stored);
        let mut remap: Vec<(SessionId, SessionId)> = Vec::new();
        for session in in_memory.sessions {
            let target = self
                .sessions
                .iter()
                .find(|stored| stored.id == session.id || stored.puzzle == session.puzzle)
                .map(|stored| stored.id);
            match target {
                Some(target) => remap.push((session.id, target)),
                None => self.sessions.push(session),
            }
        }
        for mut solve in in_memory.solves {
            if self.solve(solve.id).is_some() {
                continue;
            }
            if let Some((_, target)) = remap.iter().find(|(from, _)| *from == solve.session_id) {
                solve.session_id = *target;
            }
            self.solves.push(solve);
        }
    }
}

#[cfg(test)]
mod tests {
    use cubeccino_core::{RawTime, ScrambleText, TimingSource};

    use super::*;

    fn solve_in(session_id: SessionId, puzzle: Puzzle, millis: u32) -> Solve {
        Solve {
            id: SolveId::generate(),
            session_id,
            puzzle,
            cube_id: None,
            scramble: ScrambleText::new("R U R' U'").unwrap(),
            raw_time: RawTime::from_millis(millis).unwrap(),
            penalty: Penalty::None,
            timing_source: TimingSource::Keyboard,
            recorded_at: UtcMillis::from_millis(1_764_374_400_000),
            comment: None,
        }
    }

    /// A log with one session per listed puzzle and the given solve times for
    /// the first puzzle, in recording order.
    fn log_with(puzzle: Puzzle, times: &[u32]) -> (SolveLog, SessionId, Vec<SolveId>) {
        let mut log = SolveLog::default();
        let session = log
            .session_for(puzzle, UtcMillis::from_millis(0), SessionId::generate)
            .unwrap();
        let ids = times
            .iter()
            .map(|&millis| {
                let solve = solve_in(session, puzzle, millis);
                let id = solve.id;
                log.record(solve);
                id
            })
            .collect();
        (log, session, ids)
    }

    fn times(log: &SolveLog, puzzle: Puzzle) -> Vec<u32> {
        log.solves_for(puzzle)
            .iter()
            .map(|solve| solve.raw_time.millis())
            .collect()
    }

    #[test]
    fn a_session_is_created_once_per_puzzle_and_reused() {
        let mut log = SolveLog::default();
        let first = log
            .session_for(
                Puzzle::Cube3x3,
                UtcMillis::from_millis(5),
                SessionId::generate,
            )
            .unwrap();
        let again = log
            .session_for(Puzzle::Cube3x3, UtcMillis::from_millis(9), || {
                panic!("a session already exists, so no id is wanted")
            })
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(log.sessions.len(), 1);
    }

    #[test]
    fn a_new_session_is_named_after_its_puzzle_and_stamped() {
        let mut log = SolveLog::default();
        log.session_for(
            Puzzle::Cube4x4,
            UtcMillis::from_millis(42),
            SessionId::generate,
        )
        .unwrap();
        let session = &log.sessions[0];
        assert_eq!(session.puzzle, Puzzle::Cube4x4);
        assert_eq!(session.name.as_str(), "4x4");
        assert_eq!(session.created_at, UtcMillis::from_millis(42));
    }

    #[test]
    fn every_puzzle_gets_a_valid_session_name() {
        let mut log = SolveLog::default();
        for puzzle in Puzzle::ALL {
            assert!(
                log.session_for(puzzle, UtcMillis::from_millis(0), SessionId::generate)
                    .is_ok(),
                "{puzzle:?}"
            );
        }
        assert_eq!(log.sessions.len(), Puzzle::ALL.len());
    }

    #[test]
    fn a_different_puzzle_gets_a_different_session() {
        let mut log = SolveLog::default();
        let three = log
            .session_for(
                Puzzle::Cube3x3,
                UtcMillis::from_millis(0),
                SessionId::generate,
            )
            .unwrap();
        let two = log
            .session_for(
                Puzzle::Cube2x2,
                UtcMillis::from_millis(0),
                SessionId::generate,
            )
            .unwrap();
        assert_ne!(three, two);
    }

    #[test]
    fn the_default_session_is_the_first_session_of_the_puzzle() {
        let (mut log, first, _) = log_with(Puzzle::Cube3x3, &[]);
        // A second 3x3 session, as a later feature may create.
        let second = SessionId::generate();
        log.sessions.push(Session {
            id: second,
            puzzle: Puzzle::Cube3x3,
            name: SessionName::new("Evening").unwrap(),
            created_at: UtcMillis::from_millis(1),
        });
        let found = log
            .session_for(
                Puzzle::Cube3x3,
                UtcMillis::from_millis(2),
                SessionId::generate,
            )
            .unwrap();
        assert_eq!(found, first);
        assert_ne!(found, second);
    }

    #[test]
    fn solves_are_listed_oldest_first_in_recording_order() {
        let (log, _, _) = log_with(Puzzle::Cube3x3, &[9_000, 8_000, 10_000]);
        assert_eq!(times(&log, Puzzle::Cube3x3), [9_000, 8_000, 10_000]);
    }

    #[test]
    fn solves_for_a_puzzle_exclude_other_puzzles_and_unknown_puzzles_are_empty() {
        let (mut log, _, _) = log_with(Puzzle::Cube3x3, &[9_000]);
        let two = log
            .session_for(
                Puzzle::Cube2x2,
                UtcMillis::from_millis(0),
                SessionId::generate,
            )
            .unwrap();
        log.record(solve_in(two, Puzzle::Cube2x2, 3_000));
        assert_eq!(times(&log, Puzzle::Cube3x3), [9_000]);
        assert_eq!(times(&log, Puzzle::Cube2x2), [3_000]);
        assert_eq!(log.solves_for(Puzzle::Cube7x7), Vec::<&Solve>::new());
    }

    #[test]
    fn set_penalty_changes_the_penalty_and_keeps_the_raw_time() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[9_000]);
        log.set_penalty(ids[0], Penalty::PlusTwo).unwrap();
        let solve = log.solve(ids[0]).unwrap();
        assert_eq!(solve.penalty, Penalty::PlusTwo);
        assert_eq!(solve.raw_time.millis(), 9_000);
        log.set_penalty(ids[0], Penalty::None).unwrap();
        assert_eq!(log.solve(ids[0]).unwrap().penalty, Penalty::None);
    }

    #[test]
    fn set_comment_sets_and_clears_a_comment() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[9_000]);
        log.set_comment(ids[0], Some(Comment::new("PB").unwrap()))
            .unwrap();
        assert_eq!(
            log.solve(ids[0])
                .unwrap()
                .comment
                .as_ref()
                .map(Comment::as_str),
            Some("PB")
        );
        log.set_comment(ids[0], None).unwrap();
        assert_eq!(log.solve(ids[0]).unwrap().comment, None);
    }

    #[test]
    fn editing_an_unknown_solve_is_an_error_and_changes_nothing() {
        let (mut log, _, _) = log_with(Puzzle::Cube3x3, &[9_000]);
        let before = log.clone();
        let unknown = SolveId::generate();
        assert_eq!(
            log.set_penalty(unknown, Penalty::Dnf),
            Err(SolveLogError::UnknownSolve(unknown))
        );
        assert_eq!(
            log.set_comment(unknown, None),
            Err(SolveLogError::UnknownSolve(unknown))
        );
        assert_eq!(
            log.delete(unknown),
            Err(SolveLogError::UnknownSolve(unknown))
        );
        assert_eq!(log, before);
    }

    #[test]
    fn deleting_a_solve_removes_it_and_hands_it_back() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        let deleted = log.delete(ids[1]).unwrap();
        assert_eq!(deleted.solve().id, ids[1]);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 3_000]);
        assert!(log.solve(ids[1]).is_none());
    }

    #[test]
    fn restoring_puts_the_solve_back_at_its_index() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        let deleted = log.delete(ids[1]).unwrap();
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 2_000, 3_000]);
    }

    #[test]
    fn restoring_the_first_solve_puts_it_first() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let deleted = log.delete(ids[0]).unwrap();
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 2_000]);
    }

    #[test]
    fn restoring_after_a_later_record_keeps_the_index() {
        let (mut log, session, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        let deleted = log.delete(ids[1]).unwrap();
        log.record(solve_in(session, Puzzle::Cube3x3, 4_000));
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 2_000, 3_000, 4_000]);
    }

    #[test]
    fn restoring_into_a_shorter_log_is_clamped_to_the_end() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        let deleted = log.delete(ids[2]).unwrap();
        // The log shrinks further before the restore.
        log.delete(ids[1]).unwrap();
        log.delete(ids[0]).unwrap();
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [3_000]);
    }

    #[test]
    fn restoring_a_solve_that_is_already_present_is_ignored() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let deleted = log.delete(ids[0]).unwrap();
        log.restore(deleted.clone());
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 2_000]);
    }

    #[test]
    fn a_restored_solve_keeps_its_edits() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        log.set_penalty(ids[0], Penalty::PlusTwo).unwrap();
        let deleted = log.delete(ids[0]).unwrap();
        log.restore(deleted);
        assert_eq!(log.solve(ids[0]).unwrap().penalty, Penalty::PlusTwo);
    }

    #[test]
    fn merging_keeps_the_stored_solves_first_and_appends_the_in_memory_ones() {
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let (mut memory, _, _) = log_with(Puzzle::Cube3x3, &[3_000, 4_000]);
        memory.merge_loaded(stored);
        assert_eq!(
            times(&memory, Puzzle::Cube3x3),
            [1_000, 2_000, 3_000, 4_000]
        );
    }

    #[test]
    fn merging_folds_an_in_memory_session_into_the_stored_one_for_the_puzzle() {
        let (stored, stored_session, _) = log_with(Puzzle::Cube3x3, &[1_000]);
        let (mut memory, memory_session, _) = log_with(Puzzle::Cube3x3, &[2_000]);
        assert_ne!(stored_session, memory_session);
        memory.merge_loaded(stored);
        assert_eq!(memory.sessions.len(), 1);
        assert_eq!(memory.sessions[0].id, stored_session);
        assert!(
            memory
                .solves_for(Puzzle::Cube3x3)
                .iter()
                .all(|solve| solve.session_id == stored_session),
            "every solve now belongs to the stored session"
        );
        assert_eq!(times(&memory, Puzzle::Cube3x3), [1_000, 2_000]);
    }

    #[test]
    fn merging_keeps_an_in_memory_session_for_a_puzzle_the_store_lacks() {
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[1_000]);
        let (mut memory, _, _) = log_with(Puzzle::Cube2x2, &[2_000]);
        memory.merge_loaded(stored);
        assert_eq!(memory.sessions.len(), 2);
        assert_eq!(times(&memory, Puzzle::Cube3x3), [1_000]);
        assert_eq!(times(&memory, Puzzle::Cube2x2), [2_000]);
    }

    #[test]
    fn merging_deduplicates_by_id_and_the_stored_copy_wins() {
        let (stored, session, ids) = log_with(Puzzle::Cube3x3, &[1_000]);
        let mut memory = SolveLog::default();
        memory.sessions.push(stored.sessions[0].clone());
        let mut copy = solve_in(session, Puzzle::Cube3x3, 1_000);
        copy.id = ids[0];
        copy.penalty = Penalty::Dnf;
        memory.record(copy);
        memory.merge_loaded(stored);
        assert_eq!(memory.solves.len(), 1);
        assert_eq!(memory.solves[0].penalty, Penalty::None);
    }

    #[test]
    fn merging_into_an_empty_memory_log_is_the_stored_log() {
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let mut memory = SolveLog::default();
        memory.merge_loaded(stored.clone());
        assert_eq!(memory, stored);
    }

    #[test]
    fn merging_an_empty_stored_log_keeps_the_in_memory_log() {
        let (mut memory, _, _) = log_with(Puzzle::Cube3x3, &[1_000]);
        let before = memory.clone();
        memory.merge_loaded(SolveLog::default());
        assert_eq!(memory, before);
    }

    #[test]
    fn the_log_round_trips_through_json() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        log.set_penalty(ids[0], Penalty::PlusTwo).unwrap();
        log.set_comment(ids[1], Some(Comment::new("clean").unwrap()))
            .unwrap();
        let json = serde_json::to_string(&log).unwrap();
        assert_eq!(serde_json::from_str::<SolveLog>(&json).unwrap(), log);
    }

    fn json_with_comment(comment: &str) -> String {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000]);
        log.set_comment(ids[0], Some(Comment::new("placeholder").unwrap()))
            .unwrap();
        serde_json::to_string(&log)
            .unwrap()
            .replace("placeholder", comment)
    }

    #[test]
    fn a_stored_comment_at_the_limit_is_accepted_and_one_over_is_rejected() {
        assert!(serde_json::from_str::<SolveLog>(&json_with_comment(&"a".repeat(500))).is_ok());
        assert!(serde_json::from_str::<SolveLog>(&json_with_comment(&"a".repeat(501))).is_err());
    }

    #[test]
    fn stored_text_that_breaks_a_core_invariant_is_rejected() {
        let (log, _, _) = log_with(Puzzle::Cube3x3, &[1_000]);
        let json = serde_json::to_string(&log).unwrap();
        // A raw time above the 24 hour cap, an empty scramble, an unknown
        // penalty and a missing field are each refused.
        for bad in [
            json.replace("\"raw_time\":1000", "\"raw_time\":4000000000"),
            json.replace("R U R' U'", "   "),
            json.replace("\"penalty\":\"none\"", "\"penalty\":\"plus3\""),
            json.replace("\"solves\":", "\"solved\":"),
        ] {
            assert!(serde_json::from_str::<SolveLog>(&bad).is_err(), "{bad}");
        }
    }

    /// Undo after a merge: the solve returns after the one that preceded it,
    /// not at the index it held in the log as it was before the merge.
    #[test]
    fn undo_after_a_merge_during_loading_restores_after_its_predecessor() {
        let (mut memory, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        // Deleted while the stored log is still being read: index 1.
        let deleted = memory.delete(ids[1]).unwrap();
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[7_000, 8_000]);
        memory.merge_loaded(stored);
        assert_eq!(
            times(&memory, Puzzle::Cube3x3),
            [7_000, 8_000, 1_000, 3_000]
        );

        memory.restore(deleted);
        assert_eq!(
            times(&memory, Puzzle::Cube3x3),
            [7_000, 8_000, 1_000, 2_000, 3_000],
            "after its predecessor 1 000, not at its old index 1"
        );
        // Every solve, the restored one too, belongs to the one session left.
        assert_eq!(memory.sessions.len(), 1);
        let session = memory.sessions[0].id;
        assert!(
            memory
                .solves
                .iter()
                .all(|solve| solve.session_id == session)
        );
    }

    #[test]
    fn a_restored_solve_whose_session_was_folded_away_joins_the_stored_session() {
        let (mut memory, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let deleted = memory.delete(ids[0]).unwrap();
        let (stored, stored_session, _) = log_with(Puzzle::Cube3x3, &[7_000]);
        memory.merge_loaded(stored);
        memory.restore(deleted);
        assert_eq!(memory.solve(ids[0]).unwrap().session_id, stored_session);
        // The whole log is still one that can be stored and read back.
        let json = serde_json::to_string(&memory).unwrap();
        assert_eq!(serde_json::from_str::<SolveLog>(&json).unwrap(), memory);
    }

    #[test]
    fn restoring_a_first_solve_after_a_merge_goes_before_its_successor() {
        let (mut memory, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let deleted = memory.delete(ids[0]).unwrap();
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[7_000]);
        memory.merge_loaded(stored);
        assert_eq!(times(&memory, Puzzle::Cube3x3), [7_000, 2_000]);
        memory.restore(deleted);
        // It had no predecessor, so it goes before the solve that followed it,
        // not at its old index 0, which is now the stored solve's.
        assert_eq!(times(&memory, Puzzle::Cube3x3), [7_000, 1_000, 2_000]);
    }

    #[test]
    fn restoring_goes_before_the_successor_when_the_predecessor_is_gone_too() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000, 4_000]);
        let deleted = log.delete(ids[2]).unwrap();
        log.delete(ids[1]).unwrap();
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 3_000, 4_000]);
    }

    #[test]
    fn restoring_falls_back_to_the_index_when_both_neighbours_are_gone() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000, 4_000]);
        let deleted = log.delete(ids[2]).unwrap();
        // Its predecessor and its successor are deleted as well.
        log.delete(ids[1]).unwrap();
        log.delete(ids[3]).unwrap();
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000]);
        log.restore(deleted);
        // The old index 2 is past the end, so it is clamped.
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 3_000]);
    }

    /// The neighbours are tried in order, so when both are present but no
    /// longer next to each other, the predecessor decides.
    #[test]
    fn restoring_prefers_the_predecessor_when_both_neighbours_are_present() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000, 3_000]);
        let deleted = log.delete(ids[1]).unwrap();
        // A solve has since been put between the two former neighbours.
        let session = log.sessions[0].id;
        log.solves
            .insert(1, solve_in(session, Puzzle::Cube3x3, 5_000));
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 5_000, 3_000]);
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [1_000, 2_000, 5_000, 3_000]);
    }

    #[test]
    fn a_deleted_last_solve_has_no_successor_and_uses_its_predecessor() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let deleted = log.delete(ids[1]).unwrap();
        assert_eq!(deleted.before, None);
        assert_eq!(deleted.after, Some(ids[0]));
        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[7_000]);
        log.merge_loaded(stored);
        log.restore(deleted);
        assert_eq!(times(&log, Puzzle::Cube3x3), [7_000, 1_000, 2_000]);
    }

    /// A log as JSON, with `change` applied to its parsed form.
    fn json_after(change: impl FnOnce(&mut serde_json::Value)) -> String {
        let (log, _, _) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let mut value = serde_json::to_value(&log).unwrap();
        change(&mut value);
        value.to_string()
    }

    #[test]
    fn a_valid_stored_log_still_loads() {
        let (log, _, _) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        let json = serde_json::to_string(&log).unwrap();
        assert_eq!(serde_json::from_str::<SolveLog>(&json).unwrap(), log);
        // Several sessions and puzzles are fine when they agree.
        let mut two_puzzles = log;
        let two = two_puzzles
            .session_for(
                Puzzle::Cube2x2,
                UtcMillis::from_millis(0),
                SessionId::generate,
            )
            .unwrap();
        two_puzzles.record(solve_in(two, Puzzle::Cube2x2, 3_000));
        let json = serde_json::to_string(&two_puzzles).unwrap();
        assert_eq!(
            serde_json::from_str::<SolveLog>(&json).unwrap(),
            two_puzzles
        );
        let empty = serde_json::to_string(&SolveLog::default()).unwrap();
        assert_eq!(
            serde_json::from_str::<SolveLog>(&empty).unwrap(),
            SolveLog::default()
        );
    }

    #[test]
    fn a_stored_log_with_a_duplicate_solve_id_is_refused() {
        let json = json_after(|value| {
            let first = value["solves"][0].clone();
            value["solves"].as_array_mut().unwrap().push(first);
        });
        let error = serde_json::from_str::<SolveLog>(&json).unwrap_err();
        assert!(
            error.to_string().contains("two solves share the id"),
            "{error}"
        );
    }

    #[test]
    fn a_stored_log_with_a_duplicate_session_id_is_refused() {
        let json = json_after(|value| {
            let first = value["sessions"][0].clone();
            value["sessions"].as_array_mut().unwrap().push(first);
        });
        let error = serde_json::from_str::<SolveLog>(&json).unwrap_err();
        assert!(
            error.to_string().contains("two sessions share the id"),
            "{error}"
        );
    }

    #[test]
    fn a_stored_solve_naming_no_session_is_refused() {
        let json = json_after(|value| {
            value["solves"][1]["session_id"] =
                serde_json::Value::String(SessionId::generate().to_string());
        });
        let error = serde_json::from_str::<SolveLog>(&json).unwrap_err();
        assert!(error.to_string().contains("unknown session"), "{error}");
    }

    #[test]
    fn a_stored_solve_for_another_puzzle_than_its_session_is_refused() {
        let json = json_after(|value| {
            value["solves"][0]["puzzle"] = serde_json::Value::String("222".to_owned());
        });
        let error = serde_json::from_str::<SolveLog>(&json).unwrap_err();
        assert!(error.to_string().contains("different puzzle"), "{error}");
    }

    #[test]
    fn the_cross_record_checks_name_the_offending_record() {
        let (log, session, ids) = log_with(Puzzle::Cube3x3, &[1_000]);
        let raw = |sessions: Vec<Session>, solves: Vec<Solve>| RawSolveLog { sessions, solves };
        let mismatched = Solve {
            puzzle: Puzzle::Cube2x2,
            ..log.solves[0].clone()
        };
        assert_eq!(
            SolveLog::try_from(raw(log.sessions.clone(), vec![mismatched])),
            Err(StoredLogError::PuzzleMismatch(ids[0]))
        );
        let stray = SessionId::generate();
        let orphan = Solve {
            session_id: stray,
            ..log.solves[0].clone()
        };
        assert_eq!(
            SolveLog::try_from(raw(log.sessions.clone(), vec![orphan])),
            Err(StoredLogError::UnknownSession {
                solve: ids[0],
                session: stray
            })
        );
        assert_eq!(
            SolveLog::try_from(raw(
                [log.sessions.clone(), log.sessions].concat(),
                Vec::new()
            )),
            Err(StoredLogError::DuplicateSession(session))
        );
    }

    #[test]
    fn a_solves_number_is_its_place_in_its_puzzles_list_and_follows_a_merge() {
        let (mut memory, _, ids) = log_with(Puzzle::Cube3x3, &[1_000, 2_000]);
        assert_eq!(memory.number_of(ids[0]), Some(1));
        assert_eq!(memory.number_of(ids[1]), Some(2));
        assert_eq!(memory.number_of(SolveId::generate()), None, "unknown");

        let (stored, _, _) = log_with(Puzzle::Cube3x3, &[7_000, 8_000, 9_000]);
        memory.merge_loaded(stored);
        assert_eq!(memory.number_of(ids[0]), Some(4), "history now comes first");
        assert_eq!(memory.number_of(ids[1]), Some(5));
    }

    #[test]
    fn a_number_counts_only_the_solves_of_the_same_puzzle() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000]);
        let two = log
            .session_for(
                Puzzle::Cube2x2,
                UtcMillis::from_millis(0),
                SessionId::generate,
            )
            .unwrap();
        let other = solve_in(two, Puzzle::Cube2x2, 3_000);
        let other_id = other.id;
        log.record(other);
        assert_eq!(log.number_of(ids[0]), Some(1));
        assert_eq!(log.number_of(other_id), Some(1));
    }

    #[test]
    fn a_deleted_solves_remembered_index_can_be_moved_later() {
        let (mut log, _, ids) = log_with(Puzzle::Cube3x3, &[1_000]);
        let mut deleted = log.delete(ids[0]).unwrap();
        assert_eq!(deleted.index, 0);
        deleted.shift_index(3);
        assert_eq!(deleted.index, 3);
        deleted.shift_index(usize::MAX);
        assert_eq!(deleted.index, usize::MAX, "it saturates");
    }
}
