//! Compiled into Windows production builds only. No hooks or input injection.
use keywake_clipboard_core::{
    Backend, Content, Error, MAX_FILES, MAX_TEXT, Picture, Result, permitted,
};
use std::{ptr, slice};
use windows_sys::{
    Win32::{
        Foundation::{GlobalFree, HGLOBAL, HWND},
        System::{DataExchange::*, Memory::*},
        UI::Shell::DragQueryFileW,
    },
    core::w,
};

const TEXT: u32 = 13; // CF_UNICODETEXT
const FILES: u32 = 15; // CF_HDROP
const DIB: u32 = 8; // CF_DIB

pub struct Windows(pub isize);

struct Open;

impl Open {
    fn acquire(hwnd: isize) -> Result<Self> {
        if hwnd != 0 && unsafe { OpenClipboard(hwnd as HWND) } != 0 {
            Ok(Self)
        } else {
            Err(Error::Busy)
        }
    }

    fn has(&self, format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    fn bytes(&self, format: u32, limit: usize) -> Result<Vec<u8>> {
        // GlobalSize bounds all reads. Unlock before decoding or releasing the clipboard.
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return Err(Error::Busy);
            }
            let size = GlobalSize(handle);
            if size == 0 || size > limit {
                return Err(Error::TooLarge);
            }
            let data = GlobalLock(handle).cast::<u8>();
            if data.is_null() {
                return Err(Error::Busy);
            }
            let bytes = slice::from_raw_parts(data, size).to_vec();
            GlobalUnlock(handle);
            Ok(bytes)
        }
    }

    fn allowed(&self) -> bool {
        let register = |name| unsafe { RegisterClipboardFormatW(name) };
        let exclude = register(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let ignore = register(w!("Clipboard Viewer Ignore"));
        let history = register(w!("CanIncludeInClipboardHistory"));
        let cloud = register(w!("CanUploadToCloudClipboard"));
        if [exclude, ignore, history, cloud].contains(&0) || self.has(exclude) || self.has(ignore) {
            return false;
        }
        let flag = |id| {
            self.has(id).then(|| {
                self.bytes(id, 64)
                    .ok()
                    .and_then(|v| v.get(..4)?.try_into().ok())
                    .map(u32::from_le_bytes)
                    .unwrap_or(0)
            })
        };
        permitted(false, flag(history), flag(cloud))
    }

    fn files(&self) -> Result<Content> {
        // Query names only. Never stat, open, or dereference copied paths.
        unsafe {
            let drop = GetClipboardData(FILES);
            if drop.is_null() {
                return Err(Error::Busy);
            }
            if GlobalSize(drop) > MAX_TEXT * 2 + 256 {
                return Err(Error::TooLarge);
            }
            let count = DragQueryFileW(drop, u32::MAX, ptr::null_mut(), 0);
            if count == 0 || count as usize > MAX_FILES {
                return Err(Error::TooLarge);
            }
            let mut paths = vec![];
            let mut total = 0;
            for i in 0..count {
                let len = DragQueryFileW(drop, i, ptr::null_mut(), 0);
                total += len as usize;
                if len == 0 || total > MAX_TEXT {
                    return Err(Error::TooLarge);
                }
                let mut path = vec![0u16; len as usize + 1];
                if DragQueryFileW(drop, i, path.as_mut_ptr(), len + 1) != len {
                    return Err(Error::Invalid);
                }
                paths.push(String::from_utf16(&path[..len as usize]).map_err(|_| Error::Invalid)?);
            }
            Ok(Content::Files(paths))
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

fn utf16(bytes: &mut Vec<u8>, s: &str) {
    bytes.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
}

struct Owned(HGLOBAL);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.0);
        }
    }
}

impl Backend for Windows {
    fn sequence(&self) -> Result<u32> {
        Ok(unsafe { GetClipboardSequenceNumber() })
    }

    fn read(&self) -> Result<Option<Content>> {
        let guard = Open::acquire(self.0)?;
        if !guard.allowed() {
            return Ok(None);
        }
        if guard.has(FILES) {
            return guard.files().map(Some);
        }
        if guard.has(DIB) {
            let bytes = guard.bytes(DIB, 36_000_256)?;
            drop(guard);
            return Picture::from_dib(&bytes).map(|img| Some(Content::Image(img)));
        }
        if !guard.has(TEXT) {
            return Ok(None);
        }
        let bytes = guard.bytes(TEXT, MAX_TEXT * 2 + 64)?;
        drop(guard);
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|v| *v != 0)
            .collect();
        let text = String::from_utf16(&units).map_err(|_| Error::Invalid)?;
        Ok((!text.trim().is_empty()).then_some(Content::Text(text)))
    }

    fn write(&self, content: &Content) -> Result<()> {
        let (format, bytes) = match content {
            Content::Text(text) => {
                let mut bytes = vec![];
                utf16(&mut bytes, text);
                (TEXT, bytes)
            }
            Content::Image(image) => (DIB, image.to_dib()?),
            Content::Files(paths) => {
                // DROPFILES header followed by a double-NUL terminated UTF-16 list.
                let mut bytes = vec![0; 20];
                bytes[0] = 20;
                bytes[16] = 1;
                for path in paths {
                    utf16(&mut bytes, path);
                }
                bytes.extend([0, 0]);
                (FILES, bytes)
            }
        };
        // Prepare the complete payload first. Ownership transfers only on success.
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if handle.is_null() {
                return Err(Error::Unavailable);
            }
            let owned = Owned(handle);
            let data = GlobalLock(handle).cast::<u8>();
            if data.is_null() {
                return Err(Error::Unavailable);
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            GlobalUnlock(handle);
            let _guard = Open::acquire(self.0)?;
            if EmptyClipboard() == 0 || SetClipboardData(format, handle).is_null() {
                return Err(Error::Busy);
            }
            std::mem::forget(owned);
        }
        Ok(())
    }
}
