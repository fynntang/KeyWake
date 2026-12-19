//! Isolated integration fixture only. Never installed or launched by Hello.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui_kit::{prelude::*, *};
use keywake_sdk::permissions::{self, PermissionState};
use std::{fs, io::Write};

struct Probe;

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("KeyWake · Permission IPC test")
    }
}

fn main() {
    if std::env::var_os("KEYWAKE_PLUGIN_DATA_DIR").is_none() {
        return;
    }
    keywake_sdk::run(
        "Permission IPC test",
        |_, cx| {
            let data = keywake_sdk::paths().expect("isolated test directory").data;
            fs::create_dir_all(&data).unwrap();
            for id in ["demo.annotate", "demo.label", "demo.invalid"] {
                let path = data.join("probe.txt");
                cx.spawn(async move |_, _| {
                    let updates = permissions::subscribe(id, "local");
                    let mut requested = false;
                    let mut last = None;
                    while let Some(state) = updates.recv().await {
                        if last == Some(state) {
                            continue;
                        }
                        last = Some(state);
                        let mut file = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&path)
                            .unwrap();
                        writeln!(file, "{id}={state:?}").unwrap();
                        if id == "demo.annotate" && !requested && state == PermissionState::Unknown
                        {
                            requested = true;
                            permissions::request(id, "local");
                            permissions::request(id, "local");
                        }
                    }
                })
                .detach();
            }
            Probe
        },
        |_, _, _| {},
    );
}
