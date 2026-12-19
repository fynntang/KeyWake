//! Output for command-line invocations of the desktop executable.
use std::io::{self, Write};

pub fn report(message: &str, error: bool) {
    #[cfg(windows)]
    attach_if_needed(error);

    // Lock after attachment: Rust's standard streams use Unicode console
    // writes on Windows and pass UTF-8 through to files and pipes.
    if error {
        let _ = writeln!(io::stderr().lock(), "{message}");
    } else {
        let _ = writeln!(io::stdout().lock(), "{message}");
    }
}

#[cfg(windows)]
fn attach_if_needed(error: bool) {
    use windows_sys::Win32::{
        Foundation::{GetHandleInformation, INVALID_HANDLE_VALUE},
        System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
            STD_OUTPUT_HANDLE, SetStdHandle,
        },
    };

    let target = if error {
        STD_ERROR_HANDLE
    } else {
        STD_OUTPUT_HANDLE
    };
    // A GUI executable may have no console but still inherit redirected
    // streams. Never attach over a usable destination or close borrowed handles.
    unsafe {
        let inherited = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| {
            let handle = GetStdHandle(id);
            let mut flags = 0;
            let valid = !handle.is_null()
                && handle != INVALID_HANDLE_VALUE
                && GetHandleInformation(handle, &mut flags) != 0;
            (id, handle, valid)
        });
        if inherited
            .iter()
            .any(|&(id, _, valid)| id == target && valid)
        {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            // Attaching can reset the other channels as well.
            for (id, handle, valid) in inherited {
                if valid && GetStdHandle(id) != handle {
                    SetStdHandle(id, handle);
                }
            }
        }
    }
}
