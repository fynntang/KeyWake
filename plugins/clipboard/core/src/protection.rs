//! Windows current-user DPAPI. The separate Windows Hello check belongs to
//! the panel. A process already running as this user can decrypt the history.
use crate::{Error, Result};
use zeroize::Zeroizing;

pub(super) fn available() -> Result<()> {
    if cfg!(windows) {
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}

pub(super) fn protect(bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    transform(bytes, true)
}

pub(super) fn unprotect(bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    transform(bytes, false)
}

#[cfg(not(windows))]
fn transform(_: &[u8], _: bool) -> Result<Zeroizing<Vec<u8>>> {
    Err(Error::Unavailable)
}

#[cfg(windows)]
fn transform(bytes: &[u8], sealing: bool) -> Result<Zeroizing<Vec<u8>>> {
    // Public domain separation, not a secret or a PIN.
    dpapi(bytes, sealing, b"KeyWake/clipboard/history/v2")
}

#[cfg(windows)]
fn dpapi(bytes: &[u8], sealing: bool, purpose: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    fn input(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into().map_err(|_| Error::TooLarge)?,
            pbData: data.as_ptr().cast_mut(),
        })
    }

    let source = input(bytes)?;
    let context = input(purpose)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input slices are live and read-only for both calls. DPAPI
    // allocates the output. Never request a machine-wide key or interactive UI.
    let ok = unsafe {
        if sealing {
            CryptProtectData(
                &source,
                null(),
                &context,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                &context,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(if sealing {
            Error::Unavailable
        } else {
            Error::Damaged
        });
    }
    // SAFETY: on success DPAPI returns cbData bytes owned by the caller.
    unsafe {
        let buf = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(buf.to_vec());
        buf.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

#[cfg(all(windows, test))]
#[test]
fn dpapi_rejects_a_foreign_protection_context() {
    let sealed = dpapi(b"synthetic data", true, b"different application").unwrap();
    assert!(matches!(unprotect(&sealed), Err(Error::Damaged)));
}
