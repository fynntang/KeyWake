//! Only an explicit launcher action may call open. Never interpret clipboard content here.
pub fn valid(command: &str) -> bool {
    command.len() <= 4096 && !command.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}

pub fn reject_paste(editing_command: bool, pasted: &str) -> bool {
    (editing_command || pasted.trim_start().starts_with('>')) && !valid(pasted)
}

pub fn open(command: &str) -> bool {
    valid(command) && launch(command)
}

#[cfg(windows)]
fn launch(command: &str) -> bool {
    use std::{os::windows::process::CommandExt, process::Command};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{CREATE_NEW_CONSOLE, GetCurrentProcess, OpenProcessToken},
    };
    let Some(system) = super::windows::system_dir() else {
        return false;
    };
    // Don't pass an elevated launcher's token to an interactive command.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut info).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 || info.TokenIsElevated != 0 {
            return false;
        }
    }
    let mut cmd = Command::new(system.join("cmd.exe"));
    cmd.creation_flags(CREATE_NEW_CONSOLE).arg("/D");
    if !command.is_empty() {
        // /S consumes just the outside quotes. Preserve quotes in the user's cmd syntax.
        cmd.args(["/S", "/K"]).raw_arg(format!("\"{command}\""));
    }
    cmd.spawn().is_ok()
}

#[cfg(target_os = "macos")]
fn launch(command: &str) -> bool {
    if unsafe { libc::geteuid() } == 0 {
        return false;
    }
    // Keep AppleScript constant. Prefix argv to avoid interpreting leading dashes as options.
    std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            r#"on run argv
            set cmd to item 1 of argv
            tell application id "com.apple.Terminal"
                if (length of cmd) is 1 then
                    do script ""
                else
                    do script (text 2 thru -1 of cmd)
                end if
                activate
            end tell
        end run"#,
        ])
        .arg(format!(":{command}"))
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn launch(_: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_paste_before_single_line_normalization() {
        assert!(reject_paste(false, "> echo one\r\necho two"));
        assert!(reject_paste(true, "echo one\necho two"));
        assert!(reject_paste(true, "echo\ttext"));
        assert!(!reject_paste(false, "{\n  \"a\": 1\n}"));
        assert!(!reject_paste(true, "echo \"gpyj 中文\""));
    }

    #[test]
    fn accepts_one_visible_line_only() {
        for cmd in ["", "echo \"中文 gpyj\"", "echo '>'"] {
            assert!(valid(cmd));
        }
        for cmd in [
            "echo one\r\necho two",
            "echo\t",
            "a\0b",
            "x\u{202e}y",
            "a\u{2028}b",
            &"x".repeat(4097),
        ] {
            assert!(!valid(cmd));
        }
    }
}
