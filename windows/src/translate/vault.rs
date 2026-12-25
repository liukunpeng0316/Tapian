//! One Windows generic credential, shared only between this user's local sessions.
//! The target has no configuration, command-line or environment override.
use super::api;
use crate::render::wide;
use std::{
    mem::zeroed,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_NOT_FOUND, WAIT_ABANDONED, WAIT_OBJECT_0},
    Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    },
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};
use zeroize::{Zeroize, Zeroizing};

const TARGET: &str = "Tapian.Translation.DeepSeek.ApiKey.v1";
pub(super) type Key = Zeroizing<Vec<u8>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Version(u64);

fn read() -> Result<Option<(Version, Key)>, ()> {
    let target = wide(TARGET);
    let mut raw = null_mut();
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(())
            };
        }
        let entry = raw.as_ref().ok_or(())?;
        let size = entry.CredentialBlobSize as usize;
        let result = if entry.CredentialBlob.is_null() || size == 0 {
            Err(())
        } else {
            let bytes = std::slice::from_raw_parts_mut(entry.CredentialBlob, size);
            let result = if entry.Type == CRED_TYPE_GENERIC
                && entry.Persist == CRED_PERSIST_LOCAL_MACHINE
                && std::str::from_utf8(bytes).is_ok_and(api::valid_key)
            {
                let time = entry.LastWritten;
                let version =
                    Version((u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime));
                Ok(Some((version, Zeroizing::new(bytes.to_vec()))))
            } else {
                Err(())
            };
            bytes.zeroize();
            result
        };
        CredFree(raw.cast());
        result
    }
}

pub(super) fn version() -> Result<Option<Version>, ()> {
    read().map(|entry| entry.map(|(version, _)| version))
}

// Never put a saved secret in an edit control. Read it again only after consent.
pub(super) fn reuse(expected: Version) -> Result<Key, ()> {
    match read()? {
        Some((current, key)) if current == expected => Ok(key),
        _ => Err(()),
    }
}

// Two independent captures can overlap. Don't let an old response overwrite a
// newer replacement or resurrect a key forgotten since the request was approved.
fn update(expected: Option<Version>, action: impl FnOnce() -> bool) -> bool {
    let lock = wide(&format!("Local\\{TARGET}.Edit"));
    unsafe {
        let handle = CreateMutexW(null(), 0, lock.as_ptr());
        if handle.is_null() {
            return false;
        }
        let acquired = matches!(
            WaitForSingleObject(handle, 0),
            WAIT_OBJECT_0 | WAIT_ABANDONED
        );
        let ok = acquired && version() == Ok(expected) && action();
        if acquired {
            ReleaseMutex(handle);
        }
        CloseHandle(handle);
        ok
    }
}

pub(super) fn forget(expected: Version) -> bool {
    update(Some(expected), || unsafe {
        CredDeleteW(wide(TARGET).as_ptr(), CRED_TYPE_GENERIC, 0) != 0
    })
}

pub(super) fn save(expected: Option<Version>, key: &[u8]) -> bool {
    if !std::str::from_utf8(key).is_ok_and(api::valid_key) {
        return false;
    }
    update(expected, || unsafe {
        let mut target = wide(TARGET);
        let mut user = wide("Tapian DeepSeek");
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlobSize: key.len() as u32,
            CredentialBlob: key.as_ptr().cast_mut(),
            ..zeroed()
        };
        // Replace in one CredWriteW call. Never delete before writing.
        CredWriteW(&entry, 0) != 0
    })
}
