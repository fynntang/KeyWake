//! One bounded, read-only snapshot on demand. No history, polling or listener.
#[cfg(any(not(windows), test, feature = "window-tests"))]
pub fn sequence() -> u32 {
    0
}

#[cfg(any(not(windows), test, feature = "window-tests"))]
pub fn read(_: u32) -> Option<String> {
    None
}

#[cfg(all(windows, not(any(test, feature = "window-tests"))))]
pub use native::{read, sequence};

#[cfg(any(test, all(windows, not(feature = "window-tests"))))]
mod snapshot {
    pub const MAX_BYTES: usize = 8192;

    pub fn decode(units: &[u16]) -> Option<String> {
        let end = units.iter().take(MAX_BYTES + 1).position(|&c| c == 0)?;
        let value = String::from_utf16(&units[..end]).ok()?;
        (!value.is_empty() && value.len() <= MAX_BYTES).then_some(value)
    }

    pub fn checked(
        expected: u32,
        sequence: impl Fn() -> u32,
        blocked: bool,
        flags: [Option<u32>; 2],
        text: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        if blocked
            || expected == 0
            || sequence() != expected
            || flags.into_iter().flatten().any(|n| n != 1)
        {
            return None;
        }
        let value = text()?;
        (sequence() == expected).then_some(value)
    }
}

#[cfg(all(windows, not(any(test, feature = "window-tests"))))]
mod native {
    use super::snapshot;
    use windows_sys::{
        Win32::System::{DataExchange::*, Memory::*},
        core::w,
    };

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    fn has(format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    // Only CF_UNICODETEXT and the two DWORD opt-in flags use this access path.
    fn with_data<T>(format: u32, get: impl FnOnce(*const u8, usize) -> Option<T>) -> Option<T> {
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let size = GlobalSize(handle);
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                return None;
            }
            let result = get(ptr.cast(), size);
            GlobalUnlock(handle);
            result
        }
    }

    fn flag(id: u32) -> Option<u32> {
        // A present but unreadable flag must never be treated as an absent one.
        has(id).then(|| {
            with_data(id, |ptr, len| {
                (len >= 4).then(|| unsafe { ptr.cast::<u32>().read_unaligned() })
            })
            .unwrap_or(0)
        })
    }

    pub fn read(expected: u32) -> Option<String> {
        const UNICODE: u32 = 13;
        const FILES: u32 = 15;
        if expected == 0
            || sequence() != expected
            || unsafe { OpenClipboard(std::ptr::null_mut()) } == 0
        {
            return None;
        }
        let _open = Open;
        if sequence() != expected || !has(UNICODE) || has(FILES) {
            return None;
        }
        let registered = |name| {
            let id = unsafe { RegisterClipboardFormatW(name) };
            (id != 0).then_some(id)
        };
        let blocked = [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
            w!("FileGroupDescriptorW"),
            w!("FileGroupDescriptor"),
            w!("Shell IDList Array"),
        ]
        .into_iter()
        .any(|name| registered(name).is_none_or(has));
        let flags = if blocked {
            [None, None]
        } else {
            [
                flag(registered(w!("CanIncludeInClipboardHistory"))?),
                flag(registered(w!("CanUploadToCloudClipboard"))?),
            ]
        };
        snapshot::checked(expected, sequence, blocked, flags, || {
            with_data(UNICODE, |ptr, bytes| {
                // GlobalSize includes allocation padding. Scan at most MAX_BYTES
                // UTF-16 units plus the terminating NUL, then enforce UTF-8 size.
                let count = (bytes / 2).min(snapshot::MAX_BYTES + 1);
                let mut units = Vec::with_capacity(count);
                for i in 0..count {
                    let unit = unsafe { ptr.cast::<u16>().add(i).read_unaligned() };
                    units.push(unit);
                    if unit == 0 {
                        break;
                    }
                }
                snapshot::decode(&units)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::snapshot::*;
    use std::cell::Cell;

    #[test]
    fn refuses_private_files_and_changed_sequences_before_read() {
        for (seq, blocked, flags) in [
            (0, false, [None, None]),
            (2, false, [None, None]),
            (1, true, [None, None]),
            (1, false, [Some(0), None]),
            (1, false, [None, Some(0)]),
        ] {
            assert_eq!(checked(seq, || 1, blocked, flags, || panic!("read")), None);
        }
        let seq = Cell::new(1);
        assert_eq!(
            checked(
                1,
                || seq.get(),
                false,
                [Some(1), None],
                || {
                    seq.set(2);
                    Some("changed".into())
                }
            ),
            None
        );
        assert_eq!(
            checked(2, || 2, false, [None, Some(1)], || Some("ok".into())).as_deref(),
            Some("ok")
        );
    }

    #[test]
    fn strict_utf16_and_utf8_limit() {
        let units = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        assert_eq!(decode(&units("示例😄")).as_deref(), Some("示例😄"));
        assert!(decode(&units(&"a".repeat(MAX_BYTES))).is_some());
        assert!(decode(&units(&"a".repeat(MAX_BYTES + 1))).is_none());
        assert!(decode(&units(&"文".repeat(3000))).is_none());
        assert!(decode(&[0xd800, 0]).is_none());
        assert!(decode(&[65]).is_none());
    }
}
