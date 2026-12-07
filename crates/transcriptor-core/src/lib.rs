//! Core session lifecycle and shared monotonic timeline primitives.
//!
//! The application orchestrator supplies elapsed monotonic time (for example,
//! `Instant::now() - session_origin`). Wall-clock timestamps must never be
//! passed here. Both capture adapters must be mapped onto this same timeline
//! before their chunks are persisted.

pub mod capture;
pub mod timeline;

use std::time::Duration;

/// The two independently captured sources that make up a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureTrack {
    Microphone,
    SystemAudio,
}

/// Lifecycle state of a recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Ready,
    Recording,
    Paused,
    Complete,
    Incomplete,
}

/// Read-only view of the session lifecycle at a monotonic instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSnapshot {
    pub state: SessionState,
    pub elapsed: Duration,
    pub failed_track: Option<CaptureTrack>,
    pub failure_reason: Option<String>,
}

/// Invalid lifecycle operations or a non-monotonic timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    InvalidTransition {
        from: SessionState,
        operation: &'static str,
    },
    ClockWentBackwards,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTransition { from, operation } => {
                write!(formatter, "No se puede ejecutar {operation} desde {from:?}")
            }
            Self::ClockWentBackwards => {
                formatter.write_str("El reloj monotónico de la sesión retrocedió")
            }
        }
    }
}

impl std::error::Error for SessionError {}

/// Coordinates the lifecycle of both capture tracks.
///
/// The supplied `Duration` values are offsets from one shared monotonic
/// origin. Paused time is excluded from `elapsed`. A failure in either track
/// makes the whole session incomplete; callers must stop both capture adapters.
#[derive(Debug, Clone)]
pub struct SessionController {
    state: SessionState,
    last_transition_at: Duration,
    elapsed_before_transition: Duration,
    failed_track: Option<CaptureTrack>,
    failure_reason: Option<String>,
}

impl Default for SessionController {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionController {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SessionState::Ready,
            last_transition_at: Duration::ZERO,
            elapsed_before_transition: Duration::ZERO,
            failed_track: None,
            failure_reason: None,
        }
    }

    pub fn start(&mut self, now: Duration) -> Result<(), SessionError> {
        self.require_state(SessionState::Ready, "iniciar")?;
        self.check_time(now)?;
        self.last_transition_at = now;
        self.state = SessionState::Recording;
        Ok(())
    }

    pub fn pause(&mut self, now: Duration) -> Result<(), SessionError> {
        self.require_state(SessionState::Recording, "pausar")?;
        self.accumulate_until(now)?;
        self.state = SessionState::Paused;
        Ok(())
    }

    pub fn resume(&mut self, now: Duration) -> Result<(), SessionError> {
        self.require_state(SessionState::Paused, "reanudar")?;
        self.check_time(now)?;
        self.last_transition_at = now;
        self.state = SessionState::Recording;
        Ok(())
    }

    /// Completes a healthy session. The orchestrator should stop both capture
    /// adapters before calling this method.
    pub fn stop(&mut self, now: Duration) -> Result<(), SessionError> {
        match self.state {
            SessionState::Recording => self.accumulate_until(now)?,
            SessionState::Paused => self.check_time(now)?,
            from => {
                return Err(SessionError::InvalidTransition {
                    from,
                    operation: "detener",
                });
            }
        }
        self.state = SessionState::Complete;
        Ok(())
    }

    /// Marks the entire session incomplete when either capture track fails.
    /// The caller is responsible for stopping the other track immediately.
    pub fn fail(
        &mut self,
        track: CaptureTrack,
        reason: impl Into<String>,
        now: Duration,
    ) -> Result<(), SessionError> {
        match self.state {
            SessionState::Recording => self.accumulate_until(now)?,
            SessionState::Paused => self.check_time(now)?,
            from => {
                return Err(SessionError::InvalidTransition {
                    from,
                    operation: "marcar como incompleta",
                });
            }
        }
        self.failed_track = Some(track);
        self.failure_reason = Some(reason.into());
        self.state = SessionState::Incomplete;
        Ok(())
    }

    pub fn snapshot(&self, now: Duration) -> Result<SessionSnapshot, SessionError> {
        let elapsed = match self.state {
            SessionState::Recording => {
                let current = now
                    .checked_sub(self.last_transition_at)
                    .ok_or(SessionError::ClockWentBackwards)?;
                self.elapsed_before_transition + current
            }
            SessionState::Ready
            | SessionState::Paused
            | SessionState::Complete
            | SessionState::Incomplete => {
                if now < self.last_transition_at {
                    return Err(SessionError::ClockWentBackwards);
                }
                self.elapsed_before_transition
            }
        };

        Ok(SessionSnapshot {
            state: self.state,
            elapsed,
            failed_track: self.failed_track,
            failure_reason: self.failure_reason.clone(),
        })
    }

    fn require_state(
        &self,
        expected: SessionState,
        operation: &'static str,
    ) -> Result<(), SessionError> {
        if self.state == expected {
            Ok(())
        } else {
            Err(SessionError::InvalidTransition {
                from: self.state,
                operation,
            })
        }
    }

    fn check_time(&self, now: Duration) -> Result<(), SessionError> {
        if now < self.last_transition_at {
            Err(SessionError::ClockWentBackwards)
        } else {
            Ok(())
        }
    }

    fn accumulate_until(&mut self, now: Duration) -> Result<(), SessionError> {
        self.check_time(now)?;
        self.elapsed_before_transition += now - self.last_transition_at;
        self.last_transition_at = now;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn pause_and_resume_exclude_paused_time_from_elapsed() {
        let mut session = SessionController::new();
        session.start(seconds(10)).unwrap();
        session.pause(seconds(20)).unwrap();

        let paused = session.snapshot(seconds(40)).unwrap();
        assert_eq!(paused.state, SessionState::Paused);
        assert_eq!(paused.elapsed, seconds(10));

        session.resume(seconds(50)).unwrap();
        let recording = session.snapshot(seconds(57)).unwrap();
        assert_eq!(recording.state, SessionState::Recording);
        assert_eq!(recording.elapsed, seconds(17));

        session.stop(seconds(60)).unwrap();
        let complete = session.snapshot(seconds(60)).unwrap();
        assert_eq!(complete.state, SessionState::Complete);
        assert_eq!(complete.elapsed, seconds(20));
    }

    #[test]
    fn failure_of_either_track_marks_the_whole_session_incomplete() {
        let mut session = SessionController::new();
        session.start(seconds(3)).unwrap();
        session
            .fail(
                CaptureTrack::SystemAudio,
                "El dispositivo de salida se desconectó",
                seconds(8),
            )
            .unwrap();

        let snapshot = session.snapshot(seconds(9)).unwrap();
        assert_eq!(snapshot.state, SessionState::Incomplete);
        assert_eq!(snapshot.elapsed, seconds(5));
        assert_eq!(snapshot.failed_track, Some(CaptureTrack::SystemAudio));
        assert_eq!(
            snapshot.failure_reason.as_deref(),
            Some("El dispositivo de salida se desconectó")
        );
    }

    #[test]
    fn failure_while_paused_does_not_count_paused_time() {
        let mut session = SessionController::new();
        session.start(seconds(0)).unwrap();
        session.pause(seconds(4)).unwrap();
        session
            .fail(CaptureTrack::Microphone, "Micrófono perdido", seconds(20))
            .unwrap();

        let snapshot = session.snapshot(seconds(21)).unwrap();
        assert_eq!(snapshot.state, SessionState::Incomplete);
        assert_eq!(snapshot.elapsed, seconds(4));
    }

    #[test]
    fn rejects_invalid_transitions() {
        let mut session = SessionController::new();
        assert_eq!(
            session.pause(seconds(0)),
            Err(SessionError::InvalidTransition {
                from: SessionState::Ready,
                operation: "pausar",
            })
        );
        assert_eq!(session.snapshot(seconds(0)).unwrap().state, SessionState::Ready);
    }

    #[test]
    fn rejects_monotonic_clock_regression() {
        let mut session = SessionController::new();
        session.start(seconds(10)).unwrap();
        assert_eq!(session.pause(seconds(9)), Err(SessionError::ClockWentBackwards));
        assert_eq!(
            session.snapshot(seconds(9)),
            Err(SessionError::ClockWentBackwards)
        );
    }

    #[test]
    fn stopped_session_cannot_be_restarted_or_failed() {
        let mut session = SessionController::new();
        session.start(seconds(0)).unwrap();
        session.stop(seconds(2)).unwrap();

        assert!(matches!(
            session.start(seconds(3)),
            Err(SessionError::InvalidTransition { .. })
        ));
        assert!(matches!(
            session.fail(CaptureTrack::Microphone, "late error", seconds(3)),
            Err(SessionError::InvalidTransition { .. })
        ));
    }
}