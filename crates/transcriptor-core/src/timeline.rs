//! Maps independent audio-device clocks onto the shared session timeline.
//!
//! Device timestamps are not assumed to share an epoch or clock rate. Each
//! track supplies pairs of (device ticks, session monotonic time) observed by
//! the capture orchestrator. Two or more anchors allow the mapper to estimate
//! the device clock rate and compensate for clock drift.

use std::time::Duration;

/// A paired observation from one device clock and the session monotonic clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockAnchor {
    /// Device timestamp in the unit selected when constructing the mapper.
    pub source_ticks: u64,
    /// Corresponding offset from the session's monotonic origin.
    pub session_time: Duration,
}

/// Errors returned while calibrating or using a device clock mapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMapError {
    ZeroClockFrequency,
    NotCalibrated,
    SourceClockWentBackwards,
    SessionClockWentBackwards,
    TimestampBeforeSessionOrigin,
    TimestampOverflow,
}

impl std::fmt::Display for ClockMapError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::ZeroClockFrequency => "La frecuencia del reloj de audio no puede ser cero",
            Self::NotCalibrated => "El reloj de audio todavía no está calibrado",
            Self::SourceClockWentBackwards => "El timestamp del dispositivo retrocedió",
            Self::SessionClockWentBackwards => "El reloj monotónico de sesión retrocedió",
            Self::TimestampBeforeSessionOrigin => {
                "El timestamp convertido precede al origen de la sesión"
            }
            Self::TimestampOverflow => "El timestamp convertido excede el rango admitido",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for ClockMapError {}

/// Converts one device's timestamp units to the shared monotonic session clock.
///
/// The first anchor establishes the offset using the nominal device frequency.
/// A second anchor estimates the actual device rate, allowing subsequent
/// conversions to compensate for clock drift. Later anchors continuously
/// refresh that estimate. Use a separate mapper for each capture track.
#[derive(Debug, Clone)]
pub struct TrackClockMapper {
    ticks_per_second: u64,
    previous: Option<ClockAnchor>,
    latest: Option<ClockAnchor>,
}

impl TrackClockMapper {
    /// Creates a mapper. For WASAPI's 100 ns timestamp units, use 10_000_000.
    pub fn new(ticks_per_second: u64) -> Result<Self, ClockMapError> {
        if ticks_per_second == 0 {
            return Err(ClockMapError::ZeroClockFrequency);
        }

        Ok(Self {
            ticks_per_second,
            previous: None,
            latest: None,
        })
    }

    /// Adds a paired observation. Both clocks must advance strictly.
    pub fn observe(&mut self, anchor: ClockAnchor) -> Result<(), ClockMapError> {
        if let Some(latest) = self.latest {
            if anchor.source_ticks <= latest.source_ticks {
                return Err(ClockMapError::SourceClockWentBackwards);
            }
            if anchor.session_time <= latest.session_time {
                return Err(ClockMapError::SessionClockWentBackwards);
            }
            self.previous = Some(latest);
        }

        self.latest = Some(anchor);
        Ok(())
    }

    /// Converts a device timestamp to the session's monotonic timeline.
    pub fn map(&self, source_ticks: u64) -> Result<Duration, ClockMapError> {
        let latest = self.latest.ok_or(ClockMapError::NotCalibrated)?;
        let nanoseconds_per_tick = if let Some(previous) = self.previous {
            let source_delta = latest.source_ticks - previous.source_ticks;
            let session_delta = latest.session_time - previous.session_time;
            session_delta.as_nanos() as f64 / source_delta as f64
        } else {
            1_000_000_000.0 / self.ticks_per_second as f64
        };

        let source_delta = source_ticks as i128 - latest.source_ticks as i128;
        let mapped_ns = latest.session_time.as_nanos() as f64
            + source_delta as f64 * nanoseconds_per_tick;

        if !mapped_ns.is_finite() || mapped_ns < 0.0 {
            return Err(ClockMapError::TimestampBeforeSessionOrigin);
        }

        let rounded_ns = mapped_ns.round();
        if rounded_ns > u128::MAX as f64 {
            return Err(ClockMapError::TimestampOverflow);
        }

        duration_from_nanos(rounded_ns as u128)
    }

    /// Estimated device-clock drift relative to its nominal frequency.
    ///
    /// Returns None until two anchors are available. Positive values mean
    /// the device clock runs faster than nominal.
    #[must_use]
    pub fn drift_ppm(&self) -> Option<f64> {
        let previous = self.previous?;
        let latest = self.latest?;
        let source_delta = latest.source_ticks - previous.source_ticks;
        let session_delta = latest.session_time - previous.session_time;

        let nominal_ns_per_tick = 1_000_000_000.0 / self.ticks_per_second as f64;
        let measured_ns_per_tick = session_delta.as_nanos() as f64 / source_delta as f64;

        Some((nominal_ns_per_tick / measured_ns_per_tick - 1.0) * 1_000_000.0)
    }

    /// Number of calibration anchors currently retained (zero to two).
    #[must_use]
    pub fn anchor_count(&self) -> usize {
        let mut count = 0;
        if self.previous.is_some() {
            count += 1;
        }
        if self.latest.is_some() {
            count += 1;
        }
        count
    }
}


/// Errors while establishing the common Windows QPC timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedTimelineError {
    MissingTimestamp,
    TimestampWentBackwards,
    TimestampBeforeOrigin,
    TimestampOverflow,
    NotCalibrated,
}

impl std::fmt::Display for SharedTimelineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::MissingTimestamp => "La pista no entregó timestamp de captura",
            Self::TimestampWentBackwards => "El timestamp QPC de una pista retrocedió",
            Self::TimestampBeforeOrigin => "El timestamp precede al origen común de captura",
            Self::TimestampOverflow => "El timestamp QPC excede el rango admitido",
            Self::NotCalibrated => "La línea temporal espera el primer bloque de ambas pistas",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for SharedTimelineError {}

/// Establishes one session timeline from CPAL and WASAPI timestamps that share
/// the Windows QPC clock (100 ns units).
///
/// The origin is the earlier of the first observed microphone and system-audio
/// timestamps. Until both tracks have supplied their first timestamp, map
/// returns NotCalibrated; callers should retain the initial chunks and map them
/// once the origin is available. Per-track monotonicity is checked independently.
#[derive(Debug, Clone, Default)]
pub struct SharedQpcTimeline {
    first_microphone: Option<u64>,
    first_system_audio: Option<u64>,
    last_microphone: Option<u64>,
    last_system_audio: Option<u64>,
    origin: Option<u64>,
}

impl SharedQpcTimeline {
    /// Records a timestamp from one track and establishes the common origin
    /// once both tracks have supplied their first timestamp.
    pub fn observe(
        &mut self,
        track: crate::CaptureTrack,
        timestamp_100ns: u64,
    ) -> Result<(), SharedTimelineError> {
        let (first, last) = match track {
            crate::CaptureTrack::Microphone => {
                (&mut self.first_microphone, &mut self.last_microphone)
            }
            crate::CaptureTrack::SystemAudio => {
                (&mut self.first_system_audio, &mut self.last_system_audio)
            }
        };

        if let Some(previous) = *last {
            if timestamp_100ns <= previous {
                return Err(SharedTimelineError::TimestampWentBackwards);
            }
        } else {
            *first = Some(timestamp_100ns);
        }
        *last = Some(timestamp_100ns);

        if self.origin.is_none()
            && let (Some(microphone), Some(system_audio)) =
                (self.first_microphone, self.first_system_audio)
        {
            self.origin = Some(microphone.min(system_audio));
        }

        Ok(())
    }

    /// Converts an absolute QPC timestamp to elapsed time from the common
    /// first-capture origin. Both tracks must have been observed first.
    pub fn map(&self, timestamp_100ns: u64) -> Result<Duration, SharedTimelineError> {
        let origin = self.origin.ok_or(SharedTimelineError::NotCalibrated)?;
        let ticks = timestamp_100ns
            .checked_sub(origin)
            .ok_or(SharedTimelineError::TimestampBeforeOrigin)?;
        let nanoseconds = u128::from(ticks)
            .checked_mul(100)
            .ok_or(SharedTimelineError::TimestampOverflow)?;
        let seconds = nanoseconds / 1_000_000_000;
        let subsecond = (nanoseconds % 1_000_000_000) as u32;
        let seconds =
            u64::try_from(seconds).map_err(|_| SharedTimelineError::TimestampOverflow)?;
        Ok(Duration::new(seconds, subsecond))
    }

    /// Returns the shared QPC origin after both tracks have been observed.
    #[must_use]
    pub fn origin_100ns(&self) -> Option<u64> {
        self.origin
    }
}

fn duration_from_nanos(nanoseconds: u128) -> Result<Duration, ClockMapError> {
    let seconds = nanoseconds / 1_000_000_000;
    let subsecond = (nanoseconds % 1_000_000_000) as u32;
    let seconds = u64::try_from(seconds).map_err(|_| ClockMapError::TimestampOverflow)?;
    Ok(Duration::new(seconds, subsecond))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HNS_PER_SECOND: u64 = 10_000_000;

    fn duration_ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn first_anchor_maps_using_nominal_clock_frequency() {
        let mut mapper = TrackClockMapper::new(HNS_PER_SECOND).unwrap();
        mapper
            .observe(ClockAnchor {
                source_ticks: 50_000_000,
                session_time: duration_ms(2_000),
            })
            .unwrap();

        assert_eq!(mapper.map(60_000_000).unwrap(), duration_ms(3_000));
        assert_eq!(mapper.anchor_count(), 1);
        assert_eq!(mapper.drift_ppm(), None);
    }

    #[test]
    fn second_anchor_compensates_for_device_clock_drift() {
        let mut mapper = TrackClockMapper::new(HNS_PER_SECOND).unwrap();
        mapper
            .observe(ClockAnchor {
                source_ticks: 10_000_000,
                session_time: duration_ms(1_000),
            })
            .unwrap();
        mapper
            .observe(ClockAnchor {
                source_ticks: 20_001_000,
                session_time: duration_ms(2_000),
            })
            .unwrap();

        let mapped = mapper.map(30_002_000).unwrap();
        assert_eq!(mapped, duration_ms(3_000));
        assert!(mapper.drift_ppm().unwrap() > 0.0);
        assert_eq!(mapper.anchor_count(), 2);
    }

    #[test]
    fn calibration_rejects_non_monotonic_observations() {
        let mut mapper = TrackClockMapper::new(HNS_PER_SECOND).unwrap();
        mapper
            .observe(ClockAnchor {
                source_ticks: 10,
                session_time: duration_ms(10),
            })
            .unwrap();

        assert_eq!(
            mapper.observe(ClockAnchor {
                source_ticks: 10,
                session_time: duration_ms(11),
            }),
            Err(ClockMapError::SourceClockWentBackwards)
        );
        assert_eq!(
            mapper.observe(ClockAnchor {
                source_ticks: 11,
                session_time: duration_ms(9),
            }),
            Err(ClockMapError::SessionClockWentBackwards)
        );
    }

    #[test]
    fn mapper_requires_calibration_and_rejects_negative_session_time() {
        let mapper = TrackClockMapper::new(HNS_PER_SECOND).unwrap();
        assert_eq!(mapper.map(1), Err(ClockMapError::NotCalibrated));

        let mut mapper = TrackClockMapper::new(HNS_PER_SECOND).unwrap();
        mapper
            .observe(ClockAnchor {
                source_ticks: 20_000,
                session_time: duration_ms(1),
            })
            .unwrap();
        assert_eq!(
            mapper.map(0),
            Err(ClockMapError::TimestampBeforeSessionOrigin)
        );
    }

    #[test]
    fn shared_qpc_timeline_waits_for_both_tracks_and_maps_to_earliest_origin() {
        let mut timeline = SharedQpcTimeline::default();
        timeline
            .observe(crate::CaptureTrack::Microphone, 20_000_000)
            .unwrap();
        assert_eq!(timeline.map(21_000_000), Err(SharedTimelineError::NotCalibrated));

        timeline
            .observe(crate::CaptureTrack::SystemAudio, 19_000_000)
            .unwrap();
        assert_eq!(timeline.origin_100ns(), Some(19_000_000));
        assert_eq!(timeline.map(20_000_000).unwrap(), Duration::from_millis(100));
        assert_eq!(timeline.map(29_000_000).unwrap(), Duration::from_secs(1));
    }

    #[test]
    fn shared_qpc_timeline_rejects_per_track_timestamp_regression() {
        let mut timeline = SharedQpcTimeline::default();
        timeline
            .observe(crate::CaptureTrack::Microphone, 100)
            .unwrap();
        assert_eq!(
            timeline.observe(crate::CaptureTrack::Microphone, 100),
            Err(SharedTimelineError::TimestampWentBackwards)
        );
        assert_eq!(
            timeline.observe(crate::CaptureTrack::Microphone, 99),
            Err(SharedTimelineError::TimestampWentBackwards)
        );
    }

    #[test]
    fn shared_qpc_timeline_rejects_values_before_origin() {
        let mut timeline = SharedQpcTimeline::default();
        timeline
            .observe(crate::CaptureTrack::Microphone, 200)
            .unwrap();
        timeline
            .observe(crate::CaptureTrack::SystemAudio, 100)
            .unwrap();
        assert_eq!(
            timeline.map(99),
            Err(SharedTimelineError::TimestampBeforeOrigin)
        );
    }

    #[test]
    fn zero_frequency_is_rejected() {
        assert_eq!(
            TrackClockMapper::new(0).err(),
            Some(ClockMapError::ZeroClockFrequency)
        );
    }
}
