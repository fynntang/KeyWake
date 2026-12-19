//! Bundle only the SDK and its local dependencies, using the same crate versions
//! as the launcher. The generated project's vendor tree is a separate workspace.
use std::{collections::BTreeSet, env, fmt::Write, fs, path::Path};

const MEMBERS: &[&str] = &[
    "sdk",
    "crates/i18n",
    "crates/options",
    "crates/platform",
    "crates/protocol",
    "crates/ui",
];

fn collect(root: &Path, dir: &str, files: &mut BTreeSet<String>) {
    for entry in fs::read_dir(root.join(dir)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{dir}/{name}");
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            collect(root, &path, files);
        } else if kind.is_file() && matches!(name.rsplit('.').next(), Some("rs" | "svg" | "json")) {
            files.insert(path);
        }
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = env::var_os("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let mut files = BTreeSet::from(["LICENSE".to_owned()]);
    let mut dependencies = BTreeSet::new();
    println!("cargo:rerun-if-changed=../../LICENSE");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    for member in MEMBERS {
        println!("cargo:rerun-if-changed=../../{member}/Cargo.toml");
        println!("cargo:rerun-if-changed=../../{member}/src");
        let path = format!("{member}/Cargo.toml");
        let manifest = fs::read_to_string(root.join(&path)).unwrap();
        // The SDK's final dev-dependencies and integration test need the launcher runtime.
        let manifest = if *member == "sdk" {
            let production = manifest.split("[dev-dependencies]").next().unwrap();
            fs::write(out.join("sdk.toml"), production).unwrap();
            production
        } else {
            files.insert(path);
            &manifest
        };
        for line in manifest
            .lines()
            .filter(|line| line.replace(' ', "").contains("workspace=true"))
        {
            // Both dep.workspace = true and dep = { workspace = true, ... }.
            dependencies.insert(line.split(['.', '=']).next().unwrap().trim().to_owned());
        }
        collect(&root, &format!("{member}/src"), &mut files);
    }
    println!("cargo:rerun-if-changed=../../crates/i18n/locales");
    collect(&root, "crates/i18n/locales", &mut files);

    let original = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let mut workspace = format!(
        "[workspace]\nmembers = {MEMBERS:?}\nresolver = \"3\"\n\n[workspace.dependencies]\n"
    );
    // Keep whole declarations, including the multi-line windows-sys feature list.
    let mut keep = false;
    let (_, declarations) = original.split_once("[workspace.dependencies]").unwrap();
    for line in declarations
        .lines()
        .take_while(|line| !line.starts_with('['))
    {
        if !line.starts_with(char::is_whitespace)
            && let Some((name, _)) = line.split_once('=')
        {
            keep = dependencies.remove(name.trim());
        }
        if keep {
            writeln!(workspace, "{line}").unwrap();
        }
    }
    assert!(
        dependencies.is_empty(),
        "Missing SDK dependencies: {dependencies:?}"
    );
    let kit = workspace
        .lines()
        .find(|line| line.starts_with("gpui-kit = "))
        .unwrap();
    assert!(
        kit.ends_with('}'),
        "Expected a single-line gpui-kit declaration"
    );
    fs::write(out.join("workspace.toml"), &workspace).unwrap();

    let mut bundle = format!("pub const KIT_DEP: &str = {kit:?};\n");
    bundle.push_str("pub const SDK_FILES: &[(&str, &[u8])] = &[\n");
    bundle.push_str("(\"Cargo.toml\", include_bytes!(\"workspace.toml\")),\n");
    bundle.push_str("(\"sdk/Cargo.toml\", include_bytes!(\"sdk.toml\")),\n");
    for path in files {
        writeln!(bundle, "({path:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../\", {path:?}))),").unwrap();
    }
    bundle.push_str("];\n");
    fs::write(out.join("bundle.rs"), bundle).unwrap();
}
