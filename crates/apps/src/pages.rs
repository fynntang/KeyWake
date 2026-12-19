//! Only named Windows Settings pages. Never launch a caller-supplied URI.
use super::Application;

#[cfg(windows)]
const PAGES: [(&str, &str, &str, &str); 4] = [
    (
        "page:windowsupdate",
        "Windows 更新",
        "Windows Update",
        "ms-settings:windowsupdate",
    ),
    (
        "page:activation",
        "Windows 激活",
        "Activation",
        "ms-settings:activation",
    ),
    (
        "page:optionalfeatures",
        "可选功能",
        "Optional features",
        "ms-settings:optionalfeatures",
    ),
    (
        "page:windowsdefender",
        "Windows 安全中心",
        "Windows Security",
        "ms-settings:windowsdefender",
    ),
];

#[cfg(windows)]
fn available() -> bool {
    use windows::{
        Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, AssocQueryStringW},
        core::{PWSTR, w},
    };
    let mut value = [0u16; 512];
    let mut size = value.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_PROGID,
            w!("ms-settings"),
            None,
            Some(PWSTR(value.as_mut_ptr())),
            &mut size,
        )
    };
    hr.is_ok() && value[0] != 0
}

#[cfg(windows)]
pub fn entries(english: bool) -> Vec<Application> {
    if !available() {
        return vec![];
    }
    PAGES
        .iter()
        .map(|&(id, zh, en, _)| Application {
            id: id.into(),
            name: if english { en } else { zh }.into(),
            source: if english {
                format!("Windows Settings · {zh}")
            } else {
                format!("Windows 设置 · {en}")
            },
        })
        .collect()
}

#[cfg(windows)]
fn target(id: &str) -> Option<&'static str> {
    PAGES.iter().find(|p| p.0 == id).map(|p| p.3)
}

#[cfg(windows)]
pub fn launch(id: &str) -> bool {
    use windows::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::{HSTRING, w},
    };
    let Some(uri) = target(id) else { return false };
    if !available() {
        return false;
    }
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(uri),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

#[cfg(not(windows))]
pub fn entries(_: bool) -> Vec<Application> {
    vec![]
}

#[cfg(not(windows))]
pub fn launch(_: &str) -> bool {
    false
}

#[cfg(all(test, windows))]
#[test]
fn fixed_settings_pages_only() {
    for (id, _, _, url) in PAGES {
        assert_eq!(target(id), Some(url));
    }
    for unknown in [
        "ms-settings:windowsupdate",
        "page:windowsupdate-action",
        "page:optionalfeatures?x",
        "page:",
        "page:activation\0",
    ] {
        assert_eq!(target(unknown), None);
    }
    let installed = entries(false);
    eprintln!(
        "Windows Settings protocol available: {}",
        !installed.is_empty()
    );
    assert!(installed.is_empty() || installed.len() == 4);
}
