fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Icon, manifest and version information.
        embed_resource::compile("assets/wapples.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
