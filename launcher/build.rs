fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/keywake.ico");
        println!("cargo:rerun-if-changed=keywake.rc");
        embed_resource::compile_for_everything("keywake.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Windows resource compiler failed to embed KeyWake icon");
    }
}
