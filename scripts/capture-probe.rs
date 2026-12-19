//! IPC-only fixture for the private desktop test. No screen or clipboard APIs.
#![windows_subsystem = "windows"]
use std::io::{BufRead, Write};
fn main() {
    assert!(std::env::var_os("KEYWAKE_PRIVATE_DESKTOP").is_some());
    let mut trace = std::fs::File::create_new("events.txt").unwrap();
    let mut granted = false;
    println!(r#"{{"version":1,"message":"detached"}}"#);
    for input in std::io::stdin().lock().lines().map_while(Result::ok) {
        if input.contains("\"permission\":\"screen.capture\"") {
            granted = input.contains("\"state\":\"allowed\"");
            writeln!(trace, "grant={granted}").unwrap();
        } else if input.contains("\"activate\"") {
            assert!(granted);
            writeln!(trace, "activate").unwrap();
            println!(r#"{{"version":1,"message":"parked"}}"#);
        } else if input.contains("\"end\"") || input.contains("\"close\"") {
            break;
        }
    }
}
