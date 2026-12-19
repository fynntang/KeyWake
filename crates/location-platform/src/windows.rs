//! Query and launch are separate. Only open() issues a shell action.
mod local;
use keywake_locations::{Action, Kind, Shortcut};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::{
            Com::*,
            SystemInformation::GetSystemDirectoryW,
            SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_LINK},
        },
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{GUID, w},
};

pub(super) fn system_dir() -> Option<PathBuf> {
    let mut buf = [0; 32768];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (len > 0 && len < buf.len()).then(|| PathBuf::from(OsString::from_wide(&buf[..len])))
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut raw = null_mut();
    unsafe {
        let hr = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            // The shell returns a NUL-terminated, task-allocated UTF-16 string.
            let mut n = 0;
            while *raw.add(n) != 0 {
                n += 1;
            }
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, n)))
        });
        CoTaskMemFree(raw.cast());
        path
    }
}

pub(super) fn known(key: Shortcut) -> Option<PathBuf> {
    match key {
        Shortcut::Home => known_folder(&FOLDERID_Profile),
        Shortcut::Desktop => known_folder(&FOLDERID_Desktop),
        Shortcut::Downloads => known_folder(&FOLDERID_Downloads),
        Shortcut::Documents => known_folder(&FOLDERID_Documents),
        Shortcut::Temp => Some(std::env::temp_dir()),
        Shortcut::Hosts => Some(system_dir()?.join(r"drivers\etc\hosts")),
        Shortcut::Path => None, // PATH is a list, never a single directory.
    }
}

pub(super) fn variable(name: &str) -> Option<OsString> {
    match name {
        "USERPROFILE" | "APPDATA" | "LOCALAPPDATA" | "PROGRAMDATA" | "SYSTEMROOT" | "WINDIR"
        | "TEMP" | "TMP" | "PATH" => std::env::var_os(name),
        _ => None,
    }
}

pub(super) fn inspect(path: &Path) -> Kind {
    match local::check(path) {
        Ok(item) => item.kind,
        Err(err) if err.kind() == io::ErrorKind::NotFound => Kind::Missing,
        Err(_) => Kind::Blocked,
    }
}

pub(super) fn open(path: &Path, action: Action) -> io::Result<()> {
    let item = local::check(path)?;
    match (item.kind, action) {
        (Kind::File, Action::Edit) if keywake_locations::editable(&item.path) => {
            let system = system_dir().ok_or(io::ErrorKind::NotFound)?;
            Command::new(system.join("notepad.exe"))
                .current_dir(system)
                .arg(&item.path)
                .spawn()
                .map(|_| ())
        }
        (Kind::Folder, Action::Folder) | (Kind::File, Action::Reveal) => {
            explore(&item.path, action)
        }
        _ => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

// Never feed a user path to Explorer's command-line parser. For files,
// a full PIDL and zero child IDs select the item in its parent.
fn explore(path: &Path, action: Action) -> io::Result<()> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut pidl = null_mut();
    let mut attrs = 0;
    let flags = if action == Action::Folder {
        SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_LINK
    } else {
        0
    };
    unsafe {
        let init = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if init < 0 && init != RPC_E_CHANGED_MODE {
            return Err(io::Error::from_raw_os_error(init));
        }
        let hr = SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, flags, &mut attrs);
        let result = if hr < 0 || pidl.is_null() {
            Err(io::ErrorKind::NotFound.into())
        } else if action == Action::Reveal {
            let status = SHOpenFolderAndSelectItems(pidl, 0, null(), 0);
            if status < 0 {
                Err(io::Error::from_raw_os_error(status))
            } else {
                Ok(())
            }
        } else if attrs & flags == (SFGAO_FILESYSTEM | SFGAO_FOLDER) {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpIDList: pidl.cast(),
                lpVerb: w!("explore"),
                nShow: SW_SHOWNORMAL,
                ..Default::default()
            };
            if ShellExecuteExW(&mut info) == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        } else {
            Err(io::ErrorKind::PermissionDenied.into())
        };
        CoTaskMemFree(pidl.cast());
        if init >= 0 {
            CoUninitialize();
        }
        result
    }
}
