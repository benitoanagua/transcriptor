//! Coordinates the microphone and system-audio adapters as one recording unit.
//!
//! This layer deliberately does not persist audio yet. It guarantees that both
//! adapters must start successfully before a session is reported as recording,
//! and that a failure or dropped chunk in either adapter tears down both tracks.

use std::time::{Duration, Instant};

use crate::{
    CaptureTrack, SessionController, SessionError, SessionSnapshot, SessionState,
    timeline::{SharedQpcTimeline, SharedTimelineError},
};

#[derive(Debug)]
pub enum CaptureCoordinatorError {
    Adapter(transcriptor_audio::AudioCaptureError),
    Session(SessionError),
    UnsupportedPlatform,
}

impl std::fmt::Display for CaptureCoordinatorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Adapter(error) => write!(formatter, "{error}"),
            Self::Session(error) => write!(formatter, "{error}"),
            Self::UnsupportedPlatform => {
                formatter.write_str("La captura dual requiere Windows y WASAPI")
            }
        }
    }
}

impl std::error::Error for CaptureCoordinatorError {}

impl From<SessionError> for CaptureCoordinatorError {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

impl From<transcriptor_audio::AudioCaptureError> for CaptureCoordinatorError {
    fn from(error: transcriptor_audio::AudioCaptureError) -> Self {
        Self::Adapter(error)
    }
}

/// Owns both capture adapters and their bounded audio queues.
///
/// Dropping or stopping this value releases both capture devices. The receivers
/// are intentionally exposed separately: track identity must never be inferred
/// from arrival order or sample format.
pub struct CaptureCoordinator {
    controller: SessionController,
    started_at: Instant,
    timeline: SharedQpcTimeline,
    #[cfg(target_os = "windows")]
    microphone: Option<transcriptor_audio::AudioInputCapture>,
    #[cfg(target_os = "windows")]
    system_audio: Option<transcriptor_audio::AudioLoopbackCapture>,
    #[cfg(target_os = "windows")]
    microphone_rx: std::sync::mpsc::Receiver<transcriptor_audio::AudioChunk>,
    #[cfg(target_os = "windows")]
    system_audio_rx: std::sync::mpsc::Receiver<transcriptor_audio::AudioChunk>,
}

impl CaptureCoordinator {
    /// Starts both tracks. If either adapter fails to start, the other is
    /// immediately dropped and no recording session is returned.
    pub fn start() -> Result<Self, CaptureCoordinatorError> {
        Self::start_with_microphone(None)
    }

    /// Starts both tracks using the requested microphone. None selects the
    /// system default input. System audio continues to use the default render
    /// endpoint because WASAPI loopback is bound to that endpoint in this adapter.
    pub fn start_with_microphone(
        microphone_name: Option<&str>,
    ) -> Result<Self, CaptureCoordinatorError> {
        #[cfg(target_os = "windows")]
        {
            Self::start_windows(microphone_name)
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = microphone_name;
            Err(CaptureCoordinatorError::UnsupportedPlatform)
        }
    }

    #[cfg(target_os = "windows")]
    fn start_windows(
        microphone_name: Option<&str>,
    ) -> Result<Self, CaptureCoordinatorError> {
        use std::sync::mpsc;

        const QUEUE_CAPACITY: usize = 128;

        let started_at = Instant::now();
        let (microphone_tx, microphone_rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let (system_audio_tx, system_audio_rx) = mpsc::sync_channel(QUEUE_CAPACITY);

        let microphone = match microphone_name {
            Some(name) => transcriptor_audio::AudioInputCapture::start_named(name, microphone_tx)?,
            None => transcriptor_audio::AudioInputCapture::start_default(microphone_tx)?,
        };
        // If WASAPI startup fails, Rust drops the microphone stream here.
        let system_audio =
            transcriptor_audio::AudioLoopbackCapture::start_default(system_audio_tx)?;

        let mut controller = SessionController::new();
        controller.start(started_at.elapsed())?;

        Ok(Self {
            controller,
            started_at,
            timeline: SharedQpcTimeline::default(),
            microphone: Some(microphone),
            system_audio: Some(system_audio),
            microphone_rx,
            system_audio_rx,
        })
    }

    /// Returns the current session state using the same monotonic clock that
    /// started the capture adapters.
    pub fn snapshot(&self) -> Result<SessionSnapshot, CaptureCoordinatorError> {
        Ok(self.controller.snapshot(self.started_at.elapsed())?)
    }

    /// Checks adapter errors and queue loss. Any loss makes the entire session
    /// incomplete: a capture with missing audio must never be marked complete.
    pub fn poll_health(&mut self) -> Result<SessionSnapshot, CaptureCoordinatorError> {
        #[cfg(target_os = "windows")]
        {
            let microphone_error = self
                .microphone
                .as_ref()
                .and_then(transcriptor_audio::AudioInputCapture::take_error);

            if let Some(error) = microphone_error {
                self.fail_track(CaptureTrack::Microphone, error)?;
                return self.snapshot();
            }

            let system_error = self
                .system_audio
                .as_ref()
                .and_then(transcriptor_audio::AudioLoopbackCapture::take_error);

            if let Some(error) = system_error {
                self.fail_track(CaptureTrack::SystemAudio, error)?;
                return self.snapshot();
            }

            if let Some((track, dropped_chunks)) = first_dropped_track(self.metrics()) {
                self.fail_track(
                    track,
                    format!("Se descartaron {dropped_chunks} bloques de audio de esta pista"),
                )?;
                return self.snapshot();
            }
        }

        self.snapshot()
    }

    /// Stops both devices before marking a healthy session complete.
    /// If a previous health check marked it incomplete, that result is kept.
    pub fn stop(&mut self) -> Result<SessionSnapshot, CaptureCoordinatorError> {
        // Check pending callback/worker errors and queue loss before releasing
        // the adapters; otherwise a damaged session could be marked complete.
        let current = self.poll_health()?;

        #[cfg(target_os = "windows")]
        {
            self.microphone.take();
            self.system_audio.take();
        }

        if current.state == SessionState::Recording || current.state == SessionState::Paused {
            self.controller.stop(self.started_at.elapsed())?;
        }

        self.snapshot()
    }

    #[cfg(target_os = "windows")]
    fn fail_track(
        &mut self,
        track: CaptureTrack,
        reason: String,
    ) -> Result<(), CaptureCoordinatorError> {
        self.controller
            .fail(track, reason, self.started_at.elapsed())?;

        // Dropping the CPAL stream stops microphone capture. Dropping the
        // WASAPI handle signals its worker and joins it, releasing COM objects.
        self.microphone.take();
        self.system_audio.take();

        Ok(())
    }

    /// Adds a capture timestamp to the shared QPC timeline.
    ///
    /// On Windows, CPAL microphone and WASAPI loopback timestamps are both
    /// expressed in QPC 100 ns units. Keep the first chunks until both tracks
    /// have supplied a timestamp; after that, map either track with
    /// map_timestamp_100ns.
    pub fn observe_chunk_timestamp(
        &mut self,
        track: CaptureTrack,
        chunk: &transcriptor_audio::AudioChunk,
    ) -> Result<(), SharedTimelineError> {
        let timestamp = chunk
            .timestamp_100ns
            .ok_or(SharedTimelineError::MissingTimestamp)?;
        self.timeline.observe(track, timestamp)
    }

    /// Maps a shared QPC timestamp to elapsed time from the earliest first
    /// capture observed across the two tracks.
    pub fn map_timestamp_100ns(
        &self,
        timestamp_100ns: u64,
    ) -> Result<Duration, SharedTimelineError> {
        self.timeline.map(timestamp_100ns)
    }

    /// Returns the shared QPC origin once both tracks have supplied a chunk.
    #[must_use]
    pub fn timeline_origin_100ns(&self) -> Option<u64> {
        self.timeline.origin_100ns()
    }

    /// Elapsed active duration. Pausing is not exposed by this coordinator yet;
    /// capture adapters currently have no shared pause/resume contract.
    pub fn elapsed(&self) -> Result<Duration, CaptureCoordinatorError> {
        Ok(self.snapshot()?.elapsed)
    }

    #[cfg(target_os = "windows")]
    pub fn try_recv_microphone(
        &self,
    ) -> Result<transcriptor_audio::AudioChunk, std::sync::mpsc::TryRecvError> {
        self.microphone_rx.try_recv()
    }

    #[cfg(target_os = "windows")]
    pub fn try_recv_system_audio(
        &self,
    ) -> Result<transcriptor_audio::AudioChunk, std::sync::mpsc::TryRecvError> {
        self.system_audio_rx.try_recv()
    }

    #[cfg(target_os = "windows")]
    pub fn metrics(
        &self,
    ) -> (
        Option<transcriptor_audio::AudioCaptureMetricsSnapshot>,
        Option<transcriptor_audio::AudioCaptureMetricsSnapshot>,
    ) {
        (
            self.microphone
                .as_ref()
                .map(transcriptor_audio::AudioInputCapture::metrics),
            self.system_audio
                .as_ref()
                .map(transcriptor_audio::AudioLoopbackCapture::metrics),
        )
    }

    #[cfg(target_os = "windows")]
    pub fn device_names(&self) -> (Option<&str>, Option<&str>) {
        (
            self.microphone
                .as_ref()
                .map(|capture| capture.device_name.as_str()),
            self.system_audio
                .as_ref()
                .map(|capture| capture.device_name.as_str()),
        )
    }
}

#[cfg(target_os = "windows")]
fn first_dropped_track(
    metrics: (
        Option<transcriptor_audio::AudioCaptureMetricsSnapshot>,
        Option<transcriptor_audio::AudioCaptureMetricsSnapshot>,
    ),
) -> Option<(CaptureTrack, u64)> {
    let (microphone, system_audio) = metrics;

    if let Some(snapshot) = microphone
        && snapshot.dropped_chunks > 0
    {
        return Some((CaptureTrack::Microphone, snapshot.dropped_chunks));
    }

    if let Some(snapshot) = system_audio
        && snapshot.dropped_chunks > 0
    {
        return Some((CaptureTrack::SystemAudio, snapshot.dropped_chunks));
    }

    None
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "windows"))]
    use super::{CaptureCoordinator, CaptureCoordinatorError};

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn coordinator_reports_unsupported_platform_outside_windows() {
        assert!(matches!(
            CaptureCoordinator::start(),
            Err(CaptureCoordinatorError::UnsupportedPlatform)
        ));
        assert!(matches!(
            CaptureCoordinator::start_with_microphone(Some("USB microphone")),
            Err(CaptureCoordinatorError::UnsupportedPlatform)
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dropped_microphone_chunks_identify_the_failed_track() {
        use super::first_dropped_track;
        use crate::CaptureTrack;
        use transcriptor_audio::AudioCaptureMetricsSnapshot;

        let metrics = (
            Some(AudioCaptureMetricsSnapshot {
                dropped_chunks: 2,
                disconnected_chunks: 0,
            }),
            Some(AudioCaptureMetricsSnapshot::default()),
        );

        assert_eq!(
            first_dropped_track(metrics),
            Some((CaptureTrack::Microphone, 2))
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dropped_system_audio_chunks_identify_the_failed_track() {
        use super::first_dropped_track;
        use crate::CaptureTrack;
        use transcriptor_audio::AudioCaptureMetricsSnapshot;

        let metrics = (
            Some(AudioCaptureMetricsSnapshot::default()),
            Some(AudioCaptureMetricsSnapshot {
                dropped_chunks: 3,
                disconnected_chunks: 0,
            }),
        );

        assert_eq!(
            first_dropped_track(metrics),
            Some((CaptureTrack::SystemAudio, 3))
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn no_dropped_chunks_keeps_both_tracks_healthy() {
        use super::first_dropped_track;
        use transcriptor_audio::AudioCaptureMetricsSnapshot;

        assert_eq!(
            first_dropped_track((
                Some(AudioCaptureMetricsSnapshot::default()),
                Some(AudioCaptureMetricsSnapshot::default()),
            )),
            None
        );
    }
}
