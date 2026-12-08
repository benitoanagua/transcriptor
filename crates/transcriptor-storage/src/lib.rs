//! Authenticated block-oriented audio container, format v2.
//! The caller must protect each per-file data key with DPAPI CurrentUser on Windows.
use aes_gcm::aead::{consts::U12, Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::RngCore;
use std::io::{self, Read, Write};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"TRNCRYP2";
const HEADER_LEN: usize = 41;
const RECORD_LEN: usize = 17;
const TAG_LEN: usize = 16;
const DATA: u8 = 1;
const FINAL: u8 = 2;
pub const BLOCK_SIZE: usize = 64 * 1024;


const KEY_MAGIC: &[u8; 8] = b"TRNKEY02";
const MAX_PROTECTED_KEY_BYTES: usize = 16 * 1024;

/// Versioned on-disk envelope containing only a platform-protected data key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtectedKeyEnvelope {
    protected_key: Vec<u8>,
}
impl ProtectedKeyEnvelope {
    pub fn new(protected_key: Vec<u8>) -> Result<Self, KeyEnvelopeError> {
        if protected_key.is_empty() || protected_key.len() > MAX_PROTECTED_KEY_BYTES {
            return Err(KeyEnvelopeError::InvalidLength);
        }
        Ok(Self { protected_key })
    }
    pub fn protected_key(&self) -> &[u8] { &self.protected_key }
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(12 + self.protected_key.len());
        bytes.extend_from_slice(KEY_MAGIC);
        bytes.extend_from_slice(&(self.protected_key.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&self.protected_key);
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, KeyEnvelopeError> {
        if bytes.len() < 12 || &bytes[..8] != KEY_MAGIC {
            return Err(KeyEnvelopeError::InvalidHeader);
        }
        let length = u32::from_le_bytes(bytes[8..12].try_into().expect("fixed slice")) as usize;
        if length == 0 || length > MAX_PROTECTED_KEY_BYTES || bytes.len() != 12 + length {
            return Err(KeyEnvelopeError::InvalidLength);
        }
        Self::new(bytes[12..].to_vec())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEnvelopeError { InvalidHeader, InvalidLength }
impl std::fmt::Display for KeyEnvelopeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHeader => write!(f, "invalid protected-key envelope header"),
            Self::InvalidLength => write!(f, "invalid protected-key envelope length"),
        }
    }
}
impl std::error::Error for KeyEnvelopeError {}

/// Identifies which independent track and session a container belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TrackKind { Microphone = 1, SystemAudio = 2 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackIdentity {
    pub session_id: [u8; 16],
    pub kind: TrackKind,
}
impl TrackIdentity {
    pub const fn new(session_id: [u8; 16], kind: TrackKind) -> Self {
        Self { session_id, kind }
    }
}

/// PCM representation stored in the authenticated track header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SampleFormat { F32 = 1, I16 = 2, U16 = 3 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: SampleFormat,
}
impl AudioFormat {
    pub const fn new(sample_rate: u32, channels: u16, sample_format: SampleFormat) -> Self {
        Self { sample_rate, channels, sample_format }
    }
    fn validate(self) -> Result<(), ContainerError> {
        if !(8_000..=384_000).contains(&self.sample_rate) || !(1..=32).contains(&self.channels) {
            return Err(ContainerError::InvalidHeader);
        }
        Ok(())
    }
    fn frame_bytes(self) -> usize {
        let sample_bytes = match self.sample_format {
            SampleFormat::F32 => 4,
            SampleFormat::I16 | SampleFormat::U16 => 2,
        };
        sample_bytes * self.channels as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackDescriptor {
    pub identity: TrackIdentity,
    pub format: AudioFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioChunkMetadata {
    pub sequence: u32,
    /// Capture timestamp in the shared Windows QPC 100 ns time domain.
    pub timestamp_100ns: u64,
}

pub struct DataKey([u8; 32]);
impl DataKey {
    pub fn generate() -> Result<Self, io::Error> {
        let mut key = [0; 32];
        rand::rngs::OsRng.try_fill_bytes(&mut key).map_err(io::Error::other)?;
        Ok(Self(key))
    }
    pub fn from_bytes(key: [u8; 32]) -> Self { Self(key) }
    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.0).expect("fixed AES-256 key length")
    }
}
impl Drop for DataKey {
    fn drop(&mut self) { self.0.zeroize(); }
}

#[derive(Debug)]
pub enum ContainerError {
    Io(io::Error), InvalidHeader, InvalidRecord, InvalidSequence,
    Authentication, Truncated, TrailingData, SequenceExhausted,
}
impl std::fmt::Display for ContainerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "container I/O error: {e}"),
            Self::InvalidHeader => write!(f, "invalid encrypted track header"),
            Self::InvalidRecord => write!(f, "invalid encrypted track record"),
            Self::InvalidSequence => write!(f, "encrypted track sequence mismatch"),
            Self::Authentication => write!(f, "encrypted track authentication failed"),
            Self::Truncated => write!(f, "encrypted track is truncated or lacks final marker"),
            Self::TrailingData => write!(f, "data follows authenticated final marker"),
            Self::SequenceExhausted => write!(f, "encrypted track sequence exhausted"),
        }
    }
}
impl std::error::Error for ContainerError {}
impl From<io::Error> for ContainerError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::UnexpectedEof { Self::Truncated } else { Self::Io(e) }
    }
}

struct EncryptedTrackWriter<W: Write> {
    output: W,
    key: DataKey,
    header: [u8; HEADER_LEN],
    sequence: u32,
    audio_records: u32,
    last_timestamp_100ns: Option<u64>,
    failed: bool,
}
impl<W: Write> EncryptedTrackWriter<W> {
    fn new(
        mut output: W,
        key: DataKey,
        identity: TrackIdentity,
        format: AudioFormat,
    ) -> Result<Self, ContainerError> {
        format.validate()?;
        let mut header = [0; HEADER_LEN];
        header[..8].copy_from_slice(MAGIC);
        header[8] = 2;
        rand::rngs::OsRng.try_fill_bytes(&mut header[9..17]).map_err(io::Error::other)?;
        header[17..33].copy_from_slice(&identity.session_id);
        header[33] = identity.kind as u8;
        header[34..38].copy_from_slice(&format.sample_rate.to_le_bytes());
        header[38..40].copy_from_slice(&format.channels.to_le_bytes());
        header[40] = format.sample_format as u8;
        output.write_all(&header)?;
        Ok(Self {
            output, key, header, sequence: 0, audio_records: 0, last_timestamp_100ns: None, failed: false,
        })
    }

    /// Writes one timestamped PCM chunk. The caller should size capture chunks
    /// so each fits in one authenticated record (at most 64 KiB).
    pub fn write_chunk(&mut self, timestamp_100ns: u64, bytes: &[u8]) -> Result<(), ContainerError> {
        if self.failed { return Err(ContainerError::InvalidRecord); }
        let result = (|| {
            if bytes.is_empty() || bytes.len() > BLOCK_SIZE
                || !bytes.len().is_multiple_of(self.audio_format().frame_bytes())
                || self.last_timestamp_100ns.is_some_and(|last| timestamp_100ns < last)
            {
                return Err(ContainerError::InvalidRecord);
            }
            self.write_record(DATA, timestamp_100ns, bytes)?;
            self.audio_records = self.audio_records.checked_add(1)
                .ok_or(ContainerError::SequenceExhausted)?;
            self.last_timestamp_100ns = Some(timestamp_100ns);
            Ok(())
        })();
        if result.is_err() { self.failed = true; }
        result
    }

    fn has_audio_records(&self) -> bool { self.audio_records > 0 }

    fn audio_format(&self) -> AudioFormat {
        AudioFormat {
            sample_rate: u32::from_le_bytes(self.header[34..38].try_into().expect("fixed slice")),
            channels: u16::from_le_bytes(self.header[38..40].try_into().expect("fixed slice")),
            sample_format: match self.header[40] {
                1 => SampleFormat::F32,
                2 => SampleFormat::I16,
                _ => SampleFormat::U16,
            },
        }
    }

    fn write_record(&mut self, kind: u8, timestamp_100ns: u64, plain: &[u8]) -> Result<(), ContainerError> {
        let sequence = self.sequence;
        if sequence == u32::MAX { return Err(ContainerError::SequenceExhausted); }
        let length = u32::try_from(plain.len()).map_err(|_| ContainerError::InvalidRecord)?;
        let mut record = [0; RECORD_LEN];
        record[0] = kind;
        record[1..5].copy_from_slice(&sequence.to_le_bytes());
        record[5..13].copy_from_slice(&timestamp_100ns.to_le_bytes());
        record[13..17].copy_from_slice(&length.to_le_bytes());
        let associated = aad(&self.header, &record);
        let nonce = nonce(&self.header, sequence);
        let encrypted = self.key.cipher()
            .encrypt(&nonce, Payload { msg: plain, aad: &associated })
            .map_err(|_| ContainerError::Authentication)?;
        self.output.write_all(&record)?;
        self.output.write_all(&encrypted)?;
        self.sequence += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<W, ContainerError> {
        if self.failed { return Err(ContainerError::InvalidRecord); }
        self.write_record(FINAL, 0, &[])?;
        self.output.flush()?;
        Ok(self.output)
    }
}

/// Result of scanning a crash-interrupted encrypted track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub descriptor: TrackDescriptor,
    pub plaintext_bytes: u64,
    pub authenticated_audio_records: u32,
    pub last_timestamp_100ns: Option<u64>,
    /// True only when an authenticated final record was found and EOF followed it.
    pub complete: bool,
}

/// Recovers only the consecutive authenticated prefix of a track. A missing or
/// partially written tail returns complete = false. Invalid authentication,
/// sequence, timestamp or metadata is corruption and returns an error.
pub fn recover_authenticated_prefix<R: Read, W: Write>(
    mut input: R,
    mut output: W,
    key: DataKey,
) -> Result<RecoveryReport, ContainerError> {
    let mut header = [0; HEADER_LEN];
    input.read_exact(&mut header)?;
    let descriptor = parse_header(&header)?;
    output.write_all(&header)?;
    let cipher = key.cipher();
    let mut expected = 0_u32;
    let mut report = RecoveryReport {
        descriptor,
        plaintext_bytes: 0,
        authenticated_audio_records: 0,
        last_timestamp_100ns: None,
        complete: false,
    };
    loop {
        let mut record = [0; RECORD_LEN];
        match read_record_header(&mut input, &mut record) {
            Ok(false) => { output.flush()?; return Ok(report); }
            Ok(true) => {}
            Err(ContainerError::Truncated) => { output.flush()?; return Ok(report); }
            Err(error) => return Err(error),
        }
        let kind = record[0];
        let sequence = u32::from_le_bytes(record[1..5].try_into().expect("fixed slice"));
        let timestamp = u64::from_le_bytes(record[5..13].try_into().expect("fixed slice"));
        let length = u32::from_le_bytes(record[13..17].try_into().expect("fixed slice")) as usize;
        if sequence != expected { return Err(ContainerError::InvalidSequence); }
        if length > BLOCK_SIZE || (kind == FINAL && (length != 0 || timestamp != 0))
            || (kind != DATA && kind != FINAL)
        {
            return Err(ContainerError::InvalidRecord);
        }
        if kind == DATA && report.last_timestamp_100ns.is_some_and(|last| timestamp < last) {
            return Err(ContainerError::InvalidRecord);
        }
        if kind == DATA && (length == 0 || !length.is_multiple_of(descriptor.format.frame_bytes())) {
            return Err(ContainerError::InvalidRecord);
        }
        let mut encrypted = vec![0; length + TAG_LEN];
        if let Err(error) = input.read_exact(&mut encrypted) {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                output.flush()?;
                return Ok(report);
            }
            return Err(ContainerError::Io(error));
        }
        let associated = aad(&header, &record);
        let nonce_value = nonce(&header, sequence);
        let plaintext = Zeroizing::new(
            cipher.decrypt(&nonce_value, Payload { msg: &encrypted, aad: &associated })
                .map_err(|_| ContainerError::Authentication)?,
        );
        if kind == FINAL {
            let mut trailing = [0; 1];
            if input.read(&mut trailing)? != 0 { return Err(ContainerError::TrailingData); }
            output.write_all(&record)?;
            output.write_all(&encrypted)?;
            report.complete = true;
            output.flush()?;
            return Ok(report);
        }
        if plaintext.len() != length { return Err(ContainerError::InvalidRecord); }
        // Preserve the authenticated encrypted record; recovery must never
        // materialize a plaintext audio file.
        output.write_all(&record)?;
        output.write_all(&encrypted)?;
        report.plaintext_bytes = report.plaintext_bytes
            .checked_add(length as u64).ok_or(ContainerError::InvalidRecord)?;
        report.authenticated_audio_records = report.authenticated_audio_records
            .checked_add(1).ok_or(ContainerError::SequenceExhausted)?;
        report.last_timestamp_100ns = Some(timestamp);
        expected = expected.checked_add(1).ok_or(ContainerError::SequenceExhausted)?;
    }
}

fn read_record_header<R: Read>(
    input: &mut R,
    record: &mut [u8; RECORD_LEN],
) -> Result<bool, ContainerError> {
    let mut offset = 0;
    while offset < RECORD_LEN {
        match input.read(&mut record[offset..]) {
            Ok(0) if offset == 0 => return Ok(false),
            Ok(0) => return Err(ContainerError::Truncated),
            Ok(count) => offset += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(ContainerError::Io(error)),
        }
    }
    Ok(true)
}

/// Atomic encrypted track writer. It creates a private temporary file in the
/// destination directory and publishes the final name only after the authenticated
/// final record and file flush have succeeded.
struct AtomicTrackWriter {
    writer: Option<EncryptedTrackWriter<tempfile::NamedTempFile>>,
    final_path: std::path::PathBuf,
}
impl AtomicTrackWriter {
    fn create(
        final_path: impl AsRef<std::path::Path>,
        key: DataKey,
        identity: TrackIdentity,
        format: AudioFormat,
    ) -> Result<Self, ContainerError> {
        use std::fs;
        let final_path = final_path.as_ref().to_path_buf();
        let parent = final_path.parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        if !parent.is_dir() {
            return Err(ContainerError::Io(io::Error::new(
                io::ErrorKind::NotFound, "track destination directory does not exist",
            )));
        }
        match fs::symlink_metadata(&final_path) {
            Ok(_) => return Err(ContainerError::Io(io::Error::new(
                io::ErrorKind::AlreadyExists, "track destination already exists",
            ))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(ContainerError::Io(error)),
        }
        let temporary = tempfile::Builder::new()
            .prefix(".transcriptor-")
            .suffix(".partial")
            .tempfile_in(parent)?;
        let writer = EncryptedTrackWriter::new(temporary, key, identity, format)?;
        Ok(Self { writer: Some(writer), final_path })
    }

    pub fn write_chunk(&mut self, timestamp_100ns: u64, bytes: &[u8]) -> Result<(), ContainerError> {
        self.writer.as_mut().ok_or(ContainerError::InvalidRecord)?.write_chunk(timestamp_100ns, bytes)
    }

    /// Flushes and atomically publishes without replacing an existing destination.
    pub fn finish(mut self) -> Result<std::path::PathBuf, ContainerError> {
        if !self.writer.as_ref().is_some_and(EncryptedTrackWriter::has_audio_records) {
            return Err(ContainerError::InvalidRecord);
        }
        let temporary = self.writer.take().ok_or(ContainerError::InvalidRecord)?.finish()?;
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(&self.final_path)
            .map_err(|error| ContainerError::Io(error.error))?;
        Ok(self.final_path.clone())
    }
}

/// Coordinates the two encrypted tracks and keeps the session incomplete marker
/// until both track files have been finalized successfully.
pub struct DualTrackWriter {
    microphone: Option<AtomicTrackWriter>,
    system_audio: Option<AtomicTrackWriter>,
    marker_path: std::path::PathBuf,
    failed: bool,
}
impl DualTrackWriter {
    fn create(
        directory: impl AsRef<std::path::Path>,
        session_id: [u8; 16],
        microphone_key: DataKey,
        microphone_format: AudioFormat,
        system_audio_key: DataKey,
        system_audio_format: AudioFormat,
    ) -> Result<Self, ContainerError> {
        use std::fs::{self, OpenOptions};
        let directory = directory.as_ref();
        if !directory.is_dir() {
            return Err(ContainerError::Io(io::Error::new(
                io::ErrorKind::NotFound, "session directory does not exist",
            )));
        }
        let marker_path = directory.join(".recording-incomplete");
        let mut marker = OpenOptions::new().write(true).create_new(true).open(&marker_path)?;
        marker.write_all(b"TRNSESSION1")?;
        marker.write_all(&session_id)?;
        marker.sync_all()?;
        drop(marker);

        let microphone = AtomicTrackWriter::create(
            directory.join("yo.trn"),
            microphone_key,
            TrackIdentity::new(session_id, TrackKind::Microphone),
            microphone_format,
        )?;
        let system_audio = AtomicTrackWriter::create(
            directory.join("cliente.trn"),
            system_audio_key,
            TrackIdentity::new(session_id, TrackKind::SystemAudio),
            system_audio_format,
        )?;
        // Ensure the directory itself is still present before returning the coordinator.
        if !fs::metadata(directory)?.is_dir() {
            return Err(ContainerError::InvalidRecord);
        }
        Ok(Self {
            microphone: Some(microphone),
            system_audio: Some(system_audio),
            marker_path,
            failed: false,
        })
    }

    pub fn write_microphone(&mut self, timestamp_100ns: u64, bytes: &[u8]) -> Result<(), ContainerError> {
        let result = self.microphone.as_mut()
            .ok_or(ContainerError::InvalidRecord)?
            .write_chunk(timestamp_100ns, bytes);
        if result.is_err() { self.failed = true; }
        result
    }

    pub fn write_system_audio(&mut self, timestamp_100ns: u64, bytes: &[u8]) -> Result<(), ContainerError> {
        let result = self.system_audio.as_mut()
            .ok_or(ContainerError::InvalidRecord)?
            .write_chunk(timestamp_100ns, bytes);
        if result.is_err() { self.failed = true; }
        result
    }

    /// Finalizes both tracks, then removes the incomplete marker as the last step.
    pub fn finish(mut self) -> Result<(), ContainerError> {
        if self.failed { return Err(ContainerError::InvalidRecord); }
        self.microphone.take().ok_or(ContainerError::InvalidRecord)?.finish()?;
        self.system_audio.take().ok_or(ContainerError::InvalidRecord)?.finish()?;
        std::fs::remove_file(&self.marker_path)?;
        Ok(())
    }
}

/// Authenticated summary returned after a track has been fully decrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecryptionReport {
    pub descriptor: TrackDescriptor,
    pub plaintext_bytes: u64,
    pub audio_records: u32,
    pub last_timestamp_100ns: Option<u64>,
}

/// Streams authenticated chunks to a caller-owned temporary sink. Each callback
/// receives its original QPC timestamp and PCM bytes. The sink must not be
/// published unless this function returns Ok: a later bad record invalidates it.
pub fn decrypt_chunks<R: Read, F>(
    mut input: R,
    key: DataKey,
    mut on_chunk: F,
) -> Result<DecryptionReport, ContainerError>
where
    F: FnMut(AudioChunkMetadata, &[u8]) -> Result<(), ContainerError>,
{
    let mut header = [0; HEADER_LEN];
    input.read_exact(&mut header)?;
    let descriptor = parse_header(&header)?;
    let cipher = key.cipher();
    let mut expected = 0_u32;
    let mut report = DecryptionReport {
        descriptor,
        plaintext_bytes: 0,
        audio_records: 0,
        last_timestamp_100ns: None,
    };
    loop {
        let mut record = [0; RECORD_LEN];
        input.read_exact(&mut record)?;
        let kind = record[0];
        let sequence = u32::from_le_bytes(record[1..5].try_into().expect("fixed slice"));
        let timestamp = u64::from_le_bytes(record[5..13].try_into().expect("fixed slice"));
        let length = u32::from_le_bytes(record[13..17].try_into().expect("fixed slice")) as usize;
        if sequence != expected { return Err(ContainerError::InvalidSequence); }
        if length > BLOCK_SIZE || (kind == FINAL && (length != 0 || timestamp != 0))
            || (kind != DATA && kind != FINAL)
        {
            return Err(ContainerError::InvalidRecord);
        }
        if kind == DATA && report.last_timestamp_100ns.is_some_and(|last| timestamp < last) {
            return Err(ContainerError::InvalidRecord);
        }
        if kind == DATA && (length == 0 || !length.is_multiple_of(descriptor.format.frame_bytes())) {
            return Err(ContainerError::InvalidRecord);
        }
        let mut encrypted = vec![0; length + TAG_LEN];
        input.read_exact(&mut encrypted)?;
        let associated = aad(&header, &record);
        let nonce_value = nonce(&header, sequence);
        let plaintext = Zeroizing::new(
            cipher.decrypt(&nonce_value, Payload { msg: &encrypted, aad: &associated })
                .map_err(|_| ContainerError::Authentication)?,
        );
        if kind == FINAL {
            let mut trailing = [0; 1];
            if input.read(&mut trailing)? != 0 { return Err(ContainerError::TrailingData); }
            return Ok(report);
        }
        let callback_result = on_chunk(AudioChunkMetadata { sequence, timestamp_100ns: timestamp }, plaintext.as_slice());
        plaintext.zeroize();
        callback_result?;
        report.plaintext_bytes = report.plaintext_bytes
            .checked_add(length as u64).ok_or(ContainerError::InvalidRecord)?;
        report.audio_records = report.audio_records
            .checked_add(1).ok_or(ContainerError::SequenceExhausted)?;
        report.last_timestamp_100ns = Some(timestamp);
        expected = expected.checked_add(1).ok_or(ContainerError::SequenceExhausted)?;
    }
}

/// Convenience writer for consumers that need concatenated PCM after validating
/// the complete container. Timestamp-aware consumers should use decrypt_chunks.
pub fn decrypt_to<R: Read, W: Write>(
    input: R,
    mut output: W,
    key: DataKey,
) -> Result<u64, ContainerError> {
    let report = decrypt_chunks(input, key, |_, bytes| {
        output.write_all(bytes).map_err(ContainerError::Io)
    })?;
    output.flush()?;
    Ok(report.plaintext_bytes)
}

#[cfg(test)]
fn decrypt_all<R: Read>(input: R, key: DataKey) -> Result<Vec<u8>, ContainerError> {
    let mut output = Vec::new();
    if let Err(error) = decrypt_to(input, &mut output, key) {
        output.zeroize();
        return Err(error);
    }
    Ok(output)
}

fn parse_header(header: &[u8; HEADER_LEN]) -> Result<TrackDescriptor, ContainerError> {
    if &header[..8] != MAGIC || header[8] != 2 {
        return Err(ContainerError::InvalidHeader);
    }
    let kind = match header[33] {
        1 => TrackKind::Microphone,
        2 => TrackKind::SystemAudio,
        _ => return Err(ContainerError::InvalidHeader),
    };
    let sample_format = match header[40] {
        1 => SampleFormat::F32,
        2 => SampleFormat::I16,
        3 => SampleFormat::U16,
        _ => return Err(ContainerError::InvalidHeader),
    };
    let mut session_id = [0; 16];
    session_id.copy_from_slice(&header[17..33]);
    let format = AudioFormat {
        sample_rate: u32::from_le_bytes(header[34..38].try_into().expect("fixed slice")),
        channels: u16::from_le_bytes(header[38..40].try_into().expect("fixed slice")),
        sample_format,
    };
    format.validate()?;
    Ok(TrackDescriptor { identity: TrackIdentity { session_id, kind }, format })
}

fn nonce(header: &[u8; HEADER_LEN], seq: u32) -> Nonce<U12> {
    let mut n = [0; 12];
    n[..8].copy_from_slice(&header[9..17]);
    n[8..].copy_from_slice(&seq.to_be_bytes());
    *Nonce::<U12>::from_slice(&n)
}
fn aad(header: &[u8; HEADER_LEN], rec: &[u8; RECORD_LEN]) -> Vec<u8> {
    let mut v = Vec::with_capacity(HEADER_LEN + RECORD_LEN);
    v.extend_from_slice(header);
    v.extend_from_slice(rec);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn key() -> DataKey { DataKey::from_bytes([7; 32]) }
    fn format() -> AudioFormat { AudioFormat::new(48_000, 1, SampleFormat::I16) }
    fn identity() -> TrackIdentity {
        TrackIdentity::new([0x11; 16], TrackKind::Microphone)
    }
    fn encrypted(bytes: &[u8]) -> Vec<u8> {
        let mut writer = EncryptedTrackWriter::new(Vec::new(), key(), identity(), format()).unwrap();
        if !bytes.is_empty() { writer.write_chunk(123_456, bytes).unwrap(); }
        writer.finish().unwrap()
    }

    #[test]
    fn dual_track_writer_removes_incomplete_marker_only_after_both_tracks_finish() {
        let dir = tempfile::tempdir().unwrap();
        let session_id = [0x42; 16];
        let mut writer = DualTrackWriter::create(
            dir.path(), session_id, key(), format(), DataKey::from_bytes([8; 32]), format(),
        ).unwrap();
        assert!(dir.path().join(".recording-incomplete").exists());
        writer.write_microphone(123_456, b"mic!").unwrap();
        writer.write_system_audio(123_456, b"system!!").unwrap();
        writer.finish().unwrap();
        assert!(!dir.path().join(".recording-incomplete").exists());

        let mic = std::fs::read(dir.path().join("yo.trn")).unwrap();
        let system = std::fs::read(dir.path().join("cliente.trn")).unwrap();
        assert_eq!(decrypt_all(Cursor::new(mic), key()).unwrap(), b"mic!");
        assert_eq!(decrypt_all(Cursor::new(system), DataKey::from_bytes([8; 32])).unwrap(), b"system!!");
    }

    #[test]
    fn dual_track_writer_keeps_marker_if_a_track_has_no_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let writer = DualTrackWriter::create(
            dir.path(), [0x31; 16], key(), format(), DataKey::from_bytes([8; 32]), format(),
        ).unwrap();
        assert!(matches!(writer.finish(), Err(ContainerError::InvalidRecord)));
        assert!(dir.path().join(".recording-incomplete").exists());
    }

    #[test]
    fn dropping_dual_track_writer_keeps_session_incomplete_marker() {
        let dir = tempfile::tempdir().unwrap();
        let writer = DualTrackWriter::create(
            dir.path(), [0x24; 16], key(), format(), DataKey::from_bytes([8; 32]), format(),
        ).unwrap();
        drop(writer);
        assert!(dir.path().join(".recording-incomplete").exists());
    }

    #[test]
    fn atomic_writer_publishes_only_finished_encrypted_track() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yo.trn");
        let mut writer = AtomicTrackWriter::create(&path, key(), identity(), format()).unwrap();
        writer.write_chunk(123_456, b"private audio!").unwrap();
        assert!(!path.exists());
        let published = writer.finish().unwrap();
        assert_eq!(published, path);
        let encrypted = std::fs::read(&path).unwrap();
        assert_eq!(decrypt_all(Cursor::new(encrypted), key()).unwrap(), b"private audio!");
    }

    #[test]
    fn atomic_writer_refuses_to_publish_an_empty_track() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yo.trn");
        let writer = AtomicTrackWriter::create(&path, key(), identity(), format()).unwrap();
        assert!(matches!(writer.finish(), Err(ContainerError::InvalidRecord)));
        assert!(!path.exists());
    }

    #[test]
    fn atomic_writer_never_overwrites_existing_track() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yo.trn");
        std::fs::write(&path, b"keep").unwrap();
        assert!(matches!(
            AtomicTrackWriter::create(&path, key(), identity(), format()),
            Err(ContainerError::Io(ref error)) if error.kind() == std::io::ErrorKind::AlreadyExists
        ));
        assert_eq!(std::fs::read(path).unwrap(), b"keep");
    }

    #[test]
    fn protected_key_envelope_round_trip_and_rejects_trailing_bytes() {
        let envelope = ProtectedKeyEnvelope::new(vec![1, 2, 3, 4]).unwrap();
        let encoded = envelope.encode();
        assert_eq!(ProtectedKeyEnvelope::decode(&encoded).unwrap(), envelope);
        let mut with_trailing = encoded;
        with_trailing.push(0);
        assert_eq!(ProtectedKeyEnvelope::decode(&with_trailing), Err(KeyEnvelopeError::InvalidLength));
    }

    #[test]
    fn round_trip_empty_and_multi_chunk_tracks() {
        let empty = encrypted(&[]);
        assert_eq!(decrypt_all(Cursor::new(empty), key()).unwrap(), Vec::<u8>::new());

        let mut writer = EncryptedTrackWriter::new(Vec::new(), key(), identity(), format()).unwrap();
        writer.write_chunk(100, &[0x5a; BLOCK_SIZE]).unwrap();
        writer.write_chunk(200, &[0x6b; 20]).unwrap();
        let expected = [vec![0x5a; BLOCK_SIZE], vec![0x6b; 20]].concat();
        assert_eq!(decrypt_all(Cursor::new(writer.finish().unwrap()), key()).unwrap(), expected);
    }

    #[test]
    fn decrypted_chunks_preserve_qpc_timestamps_and_audio_format() {
        let mut writer = EncryptedTrackWriter::new(Vec::new(), key(), identity(), format()).unwrap();
        writer.write_chunk(10_000, b"abcd").unwrap();
        writer.write_chunk(20_000, b"efgh").unwrap();
        let bytes = writer.finish().unwrap();
        let mut chunks = Vec::new();
        let report = decrypt_chunks(Cursor::new(bytes), key(), |metadata, pcm| {
            chunks.push((metadata, pcm.to_vec()));
            Ok(())
        }).unwrap();
        assert_eq!(report.descriptor.identity, identity());
        assert_eq!(report.descriptor.format, format());
        assert_eq!(chunks[0].0.timestamp_100ns, 10_000);
        assert_eq!(chunks[1].0.timestamp_100ns, 20_000);
        assert_eq!(chunks[0].1, b"abcd");
        assert_eq!(chunks[1].1, b"efgh");
    }

    #[test]
    fn failed_chunk_write_prevents_container_finalization() {
        let mut writer = EncryptedTrackWriter::new(Vec::new(), key(), identity(), format()).unwrap();
        writer.write_chunk(20_000, b"abcd").unwrap();
        assert!(matches!(writer.write_chunk(10_000, b"efgh"), Err(ContainerError::InvalidRecord)));
        assert!(matches!(writer.finish(), Err(ContainerError::InvalidRecord)));
    }

    #[test]
    fn rejects_regressing_chunk_timestamps_and_unaligned_pcm() {
        let mut writer = EncryptedTrackWriter::new(Vec::new(), key(), identity(), format()).unwrap();
        writer.write_chunk(20_000, b"abcd").unwrap();
        assert!(matches!(writer.write_chunk(10_000, b"efgh"), Err(ContainerError::InvalidRecord)));
        assert!(matches!(writer.write_chunk(30_000, b"odd"), Err(ContainerError::InvalidRecord)));
    }

    #[test]
    fn recovery_returns_authenticated_prefix_as_incomplete_without_final_record() {
        let complete = encrypted(b"recoverable audio!");
        let truncated = &complete[..complete.len() - (RECORD_LEN + TAG_LEN)];
        let mut recovered_container = Vec::new();
        let report = recover_authenticated_prefix(Cursor::new(truncated), &mut recovered_container, key()).unwrap();
        assert!(!report.complete);
        assert_eq!(report.plaintext_bytes, b"recoverable audio!".len() as u64);
        assert_eq!(report.descriptor.format, format());
        assert!(!recovered_container.windows(b"recoverable audio!".len())
            .any(|window| window == b"recoverable audio!"));

        let mut verified_copy = Vec::new();
        let second_report = recover_authenticated_prefix(
            Cursor::new(&recovered_container), &mut verified_copy, key(),
        ).unwrap();
        assert!(!second_report.complete);
        assert_eq!(second_report.plaintext_bytes, report.plaintext_bytes);
        assert_eq!(verified_copy, recovered_container);
    }

    #[test]
    fn recovery_rejects_a_complete_record_with_bad_authentication() {
        let mut bytes = encrypted(b"corrupted audio!");
        bytes[HEADER_LEN + RECORD_LEN] ^= 1;
        assert!(matches!(
            recover_authenticated_prefix(Cursor::new(bytes), Vec::new(), key()),
            Err(ContainerError::Authentication)
        ));
    }

    #[test]
    fn rejects_modified_nonce_session_track_or_audio_format_metadata() {
        // Offset 5 is part of the magic and must be rejected as an invalid
        // header before authentication. Offset 9 is the nonce prefix and is
        // authenticated indirectly because changing it changes every record nonce.
        for (offset, mask) in [(9, 1), (17, 1), (33, 3), (34, 1)] {
            let mut bytes = encrypted(b"audio!");
            bytes[offset] ^= mask;
            assert!(matches!(
                decrypt_all(Cursor::new(bytes), key()),
                Err(ContainerError::Authentication)
            ));
        }
    }

    #[test]
    fn rejects_modified_magic_and_version_as_invalid_header() {
        for offset in [0, 8] {
            let mut bytes = encrypted(b"audio!");
            bytes[offset] ^= 1;
            assert!(matches!(
                decrypt_all(Cursor::new(bytes), key()),
                Err(ContainerError::InvalidHeader)
            ));
        }
    }

    #[test]
    fn rejects_modified_ciphertext() {
        let mut bytes = encrypted(b"private audio!");
        bytes[HEADER_LEN + RECORD_LEN] ^= 0x40;
        assert!(matches!(decrypt_all(Cursor::new(bytes), key()), Err(ContainerError::Authentication)));
    }

    #[test]
    fn rejects_truncation_without_final_marker() {
        let mut bytes = encrypted(b"audio!");
        bytes.truncate(bytes.len() - 10);
        assert!(matches!(decrypt_all(Cursor::new(bytes), key()), Err(ContainerError::Truncated)));
    }

    #[test]
    fn rejects_trailing_data() {
        let mut bytes = encrypted(b"audio!");
        bytes.push(0);
        assert!(matches!(decrypt_all(Cursor::new(bytes), key()), Err(ContainerError::TrailingData)));
    }

    #[test]
    fn rejects_wrong_key() {
        assert!(matches!(
            decrypt_all(Cursor::new(encrypted(b"audio!")), DataKey::from_bytes([8; 32])),
            Err(ContainerError::Authentication)
        ));
    }
}

#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::DpapiError;
