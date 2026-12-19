//! Synchronous one-shot previews. Call only from a background executor.
use keywake_protocol::{
    preview::{ARG, accepts, valid_result},
    receive, send,
};
use std::{
    io::{self, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub fn request(exe: &Path, query: &str, language: &str) -> Option<String> {
    if !exe.is_absolute() || !accepts(query) {
        return None;
    }
    let mut command = Command::new(exe);
    command
        .arg(ARG)
        .current_dir(exe.parent()?)
        .env("KEYWAKE_LANG", language)
        .env_remove("KEYWAKE_LOCALES_DIR");
    run(command, query, Duration::from_millis(1200))
        .ok()
        .flatten()
}

fn run(mut command: Command, query: &str, timeout: Duration) -> io::Result<Option<String>> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = exchange(&mut child, query.to_owned(), Instant::now() + timeout);
    if result.is_err() && !matches!(child.try_wait(), Ok(Some(_))) && child.kill().is_ok() {
        let _ = child.wait();
    }
    result
}

fn exchange(child: &mut Child, query: String, deadline: Instant) -> io::Result<Option<String>> {
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    // Neither pipe may block the deadline, even if the plugin never reads or replies.
    let (tx, rx) = mpsc::channel();
    thread::Builder::new().spawn(move || {
        let reply =
            send(input, query).and_then(|_| receive::<Option<String>>(&mut BufReader::new(output)));
        let _ = tx.send(reply);
    })?;
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Ok(None);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let result = rx
                .recv_timeout(remaining)
                .map_err(|_| io::ErrorKind::TimedOut)??;
            return Ok(result.filter(|value| valid_result(value)));
        }
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_path_lookups_and_missing_plugins() {
        assert!(request(Path::new("scratchpad"), "1+2", "zh").is_none());
        assert!(
            request(
                &std::env::current_exe().unwrap().join("missing"),
                "1+2",
                "zh"
            )
            .is_none()
        );
    }

    #[test]
    fn silent_plugin_times_out() {
        const CHILD: &str = "KEYWAKE_TEST_SILENT_CHILD";
        if std::env::var_os(CHILD).is_some() {
            thread::sleep(Duration::from_secs(5));
            return;
        }
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.arg("silent_plugin_times_out").env(CHILD, "1");
        let error = run(command, "1+2", Duration::from_millis(100)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
