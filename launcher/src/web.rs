//! Explicit browser actions only. Parsing never resolves a host or contacts a server.
use url::{Host, Url};

/// Return the normalized destination for display, keeping the supplied URL for opening.
pub(super) fn parse(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || raw.chars().any(|c| {
            c.is_whitespace() || c.is_control()
                || matches!(c, '\\' | '"' | '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    // URL parsers can repair extra slashes, strip empty credentials and decode a host.
    // Reject those ambiguous forms before the browser gets the unmodified input.
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains(['@', '%']) || authority.ends_with(':') {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host()?;
    if let Host::Domain(name) = host {
        let name = name.strip_suffix('.').unwrap_or(name);
        if name.len() > 253
            || name.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return None;
        }
    }
    // Explicit default ports disappear from Url::port(). Keep them in the label.
    let port = authority
        .rsplit_once(':')
        .filter(|(_, tail)| !tail.contains(']'));
    match port {
        Some((_, number)) => Some(format!("{host}:{}", number.parse::<u16>().ok()?)),
        None => Some(host.to_string()),
    }
}

fn dispatch(raw: &str, browser: impl FnOnce(&str) -> bool) -> bool {
    parse(raw).is_some() && browser(raw)
}

pub(super) fn open(raw: &str) -> bool {
    dispatch(raw, browser)
}

#[cfg(any(test, feature = "window-tests"))]
fn browser(_: &str) -> bool {
    false
}

#[cfg(all(windows, not(any(test, feature = "window-tests"))))]
fn browser(raw: &str) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::w,
    };
    let wide: Vec<_> = raw.encode_utf16().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[cfg(all(unix, not(any(test, feature = "window-tests"))))]
fn browser(raw: &str) -> bool {
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    };
    let Ok(mut child) = std::process::Command::new(opener)
        .env_remove("BROWSER")
        .arg(raw)
        .spawn()
    else {
        return false;
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_destination_and_dispatches_original_once() {
        for (input, display) in [
            (
                "HTTPS://Example.Test:443/notes?q=a%20b&x=1#片段",
                "example.test:443",
            ),
            ("http://localhost:8080/a@b", "localhost:8080"),
            ("https://[::1]/", "[::1]"),
            ("https://[::1]:8443", "[::1]:8443"),
            ("https://例子.测试", "xn--fsqu00a.xn--0zwm56d"),
            ("http://127.0.0.1", "127.0.0.1"),
        ] {
            assert_eq!(parse(input).as_deref(), Some(display));
            assert!(dispatch(input, |received| received == input));
        }
        assert!(!dispatch("https://example.test", |_| false));
    }

    #[test]
    fn rejects_ambiguous_or_non_web_targets_before_dispatch() {
        for input in [
            "example.test",
            "javascript:alert(1)",
            "file:///test",
            "app://example.test",
            "https:example.test",
            "http:///example.test",
            "https://",
            "https://@example.test",
            "https://a:b@example.test",
            "https://a%40example.test",
            "https://a\\b",
            "https://a:65536",
            "https://a:",
            "https://.example.test",
            "https://a..test",
            " https://example.test",
            "https://a/ ",
            "https://a/\n",
            "https://a/\0",
            "https://a/\"--test",
            "https://a/\u{202e}txt",
        ] {
            assert!(!dispatch(input, |_| panic!("must not dispatch {input:?}")));
        }
    }
}
