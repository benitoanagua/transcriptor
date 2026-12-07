//! Windows DPAPI CurrentUser protection for per-track data keys.
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::slice;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use zeroize::Zeroize;

use super::DataKey;

#[derive(Debug)]
pub enum DpapiError {
    Windows(io::Error),
    InvalidKeyLength(usize),
    InvalidEnvelope,
}
impl std::fmt::Display for DpapiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows(error) => write!(f, "Windows DPAPI operation failed: {error}"),
            Self::InvalidKeyLength(length) => write!(f, "DPAPI key has invalid length: {length}"),
            Self::InvalidEnvelope => write!(f, "invalid protected-key envelope"),
        }
    }
}
impl std::error::Error for DpapiError {}

struct LocalBlob {
    blob: CRYPT_INTEGER_BLOB,
    wipe_on_drop: bool,
}
impl Default for LocalBlob {
    fn default() -> Self {
        Self {
            blob: CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() },
            wipe_on_drop: false,
        }
    }
}
impl LocalBlob {
    fn copy_to_vec(&self) -> Vec<u8> {
        if self.blob.cbData == 0 || self.blob.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: DPAPI owns a valid allocation of cbData bytes until LocalFree.
        unsafe { slice::from_raw_parts(self.blob.pbData, self.blob.cbData as usize).to_vec() }
    }
}
impl Drop for LocalBlob {
    fn drop(&mut self) {
        if self.blob.pbData.is_null() {
            return;
        }
        if self.wipe_on_drop && self.blob.cbData > 0 {
            // SAFETY: this is the writable DPAPI-owned plaintext output allocation.
            unsafe {
                slice::from_raw_parts_mut(self.blob.pbData, self.blob.cbData as usize).zeroize();
            }
        }
        // SAFETY: DPAPI allocated pbData with the LocalAlloc allocator.
        unsafe { LocalFree(self.blob.pbData.cast::<c_void>()); }
    }
}

impl super::DualTrackWriter {
    /// Creates a dual-track session and persists both per-file keys protected
    /// with DPAPI CurrentUser before the caller can append audio.
    pub fn create_protected(
        directory: impl AsRef<std::path::Path>,
        session_id: [u8; 16],
        microphone_key: DataKey,
        microphone_format: super::AudioFormat,
        system_audio_key: DataKey,
        system_audio_format: super::AudioFormat,
    ) -> Result<Self, super::ContainerError> {
        let microphone_envelope = microphone_key.protect_key_envelope()
            .map_err(io::Error::other)?;
        let system_audio_envelope = system_audio_key.protect_key_envelope()
            .map_err(io::Error::other)?;

        // The session marker is created before any key metadata. If either
        // envelope write fails, dropping this writer leaves the session incomplete.
        let writer = Self::create(
            &directory,
            session_id,
            microphone_key,
            microphone_format,
            system_audio_key,
            system_audio_format,
        )?;
        write_atomic_envelope(&directory.as_ref().join("yo.key"), &microphone_envelope)?;
        write_atomic_envelope(&directory.as_ref().join("cliente.key"), &system_audio_envelope)?;
        Ok(writer)
    }
}

fn write_atomic_envelope(
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<(), super::ContainerError> {
    use std::io::Write;
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let mut temporary = tempfile::Builder::new()
        .prefix(".transcriptor-key-")
        .suffix(".partial")
        .tempfile_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path)
        .map_err(|error| super::ContainerError::Io(error.error))?;
    Ok(())
}

impl DataKey {
    /// Creates the versioned persisted envelope for this key.
    pub fn protect_key_envelope(&self) -> Result<Vec<u8>, DpapiError> {
        let protected = self.protect_dpapi_current_user()?;
        let envelope = super::ProtectedKeyEnvelope::new(protected)
            .map_err(|_| DpapiError::InvalidEnvelope)?;
        Ok(envelope.encode())
    }

    /// Opens a versioned key envelope and recovers its CurrentUser-protected key.
    pub fn unprotect_key_envelope(bytes: &[u8]) -> Result<Self, DpapiError> {
        let envelope = super::ProtectedKeyEnvelope::decode(bytes)
            .map_err(|_| DpapiError::InvalidEnvelope)?;
        Self::unprotect_dpapi_current_user(envelope.protected_key())
    }

    /// Protects this file key using DPAPI CurrentUser (never LocalMachine).
    pub fn protect_dpapi_current_user(&self) -> Result<Vec<u8>, DpapiError> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: self.0.len() as u32,
            pbData: self.0.as_ptr().cast_mut(),
        };
        let mut output = LocalBlob::default();
        // SAFETY: input points to the live 32-byte key; all optional pointers are
        // null; output is a valid initialized out-parameter. UI is forbidden and
        // CRYPTPROTECT_LOCAL_MACHINE is deliberately not set.
        let success = unsafe {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.blob,
            )
        };
        if success == 0 {
            return Err(DpapiError::Windows(io::Error::last_os_error()));
        }
        Ok(output.copy_to_vec())
    }

    /// Unprotects a DPAPI CurrentUser blob and validates the 32-byte AES-256 key.
    pub fn unprotect_dpapi_current_user(protected: &[u8]) -> Result<Self, DpapiError> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(protected.len())
                .map_err(|_| DpapiError::InvalidKeyLength(protected.len()))?,
            pbData: protected.as_ptr().cast_mut(),
        };
        let mut output = LocalBlob { wipe_on_drop: true, ..LocalBlob::default() };
        // SAFETY: input points to the caller-owned protected bytes for this call;
        // optional description, entropy, reserved and prompt pointers are null.
        // output is a valid initialized out-parameter.
        let success = unsafe {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.blob,
            )
        };
        if success == 0 {
            return Err(DpapiError::Windows(io::Error::last_os_error()));
        }
        if output.blob.cbData != 32 || output.blob.pbData.is_null() {
            return Err(DpapiError::InvalidKeyLength(output.blob.cbData as usize));
        }
        let mut bytes = output.copy_to_vec();
        let key: [u8; 32] = bytes.as_slice().try_into()
            .map_err(|_| DpapiError::InvalidKeyLength(bytes.len()))?;
        bytes.zeroize();
        Ok(DataKey::from_bytes(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_user_round_trip() {
        let key = DataKey::from_bytes([0xA5; 32]);
        let protected = key.protect_dpapi_current_user().unwrap();
        assert_ne!(protected, vec![0xA5; 32]);
        let recovered = DataKey::unprotect_dpapi_current_user(&protected).unwrap();
        assert_eq!(recovered.0, [0xA5; 32]);

        let envelope = key.protect_key_envelope().unwrap();
        let recovered = DataKey::unprotect_key_envelope(&envelope).unwrap();
        assert_eq!(recovered.0, [0xA5; 32]);
    }

    #[test]
    fn protected_dual_track_session_persists_recoverable_dpapi_keys() {
        let directory = tempfile::tempdir().unwrap();
        let session_id = [0x62; 16];
        let microphone_key = DataKey::generate();
        let system_key = DataKey::generate();
        let mut writer = DataKey::protect_key_envelope(&microphone_key).unwrap();
        let mut system_envelope = DataKey::protect_key_envelope(&system_key).unwrap();
        let mut session = super::super::DualTrackWriter::create_protected(
            directory.path(),
            session_id,
            microphone_key,
            super::super::AudioFormat::new(48_000, 1, super::super::SampleFormat::I16),
            system_key,
            super::super::AudioFormat::new(48_000, 1, super::super::SampleFormat::I16),
        ).unwrap();
        session.write_microphone(100, b"mic!").unwrap();
        session.write_system_audio(100, b"sys!").unwrap();
        session.finish().unwrap();

        let microphone_blob = std::fs::read(directory.path().join("yo.key")).unwrap();
        let system_blob = std::fs::read(directory.path().join("cliente.key")).unwrap();
        let recovered_microphone = DataKey::unprotect_key_envelope(&microphone_blob).unwrap();
        let recovered_system = DataKey::unprotect_key_envelope(&system_blob).unwrap();
        let microphone_audio = std::fs::read(directory.path().join("yo.trn")).unwrap();
        let system_audio = std::fs::read(directory.path().join("cliente.trn")).unwrap();
        assert_eq!(super::super::decrypt_all(std::io::Cursor::new(microphone_audio), recovered_microphone).unwrap(), b"mic!");
        assert_eq!(super::super::decrypt_all(std::io::Cursor::new(system_audio), recovered_system).unwrap(), b"sys!");
        writer.zeroize();
        system_envelope.zeroize();
    }

    #[test]
    fn rejects_modified_dpapi_blob() {
        let key = DataKey::from_bytes([0x5A; 32]);
        let mut protected = key.protect_dpapi_current_user().unwrap();
        let last = protected.len() - 1;
        protected[last] ^= 1;
        assert!(DataKey::unprotect_dpapi_current_user(&protected).is_err());
    }
}
