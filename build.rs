// Embeds the icon (Explorer, Start, shortcuts) and, in release builds, the manifest that makes Windows
// always run Occam.exe as admin. Debug builds skip it so `cargo test` works from a normal terminal.
fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=occam.manifest");
    let admin: &[&str] = if std::env::var("PROFILE").as_deref() == Ok("release") { &["REQUIRE_ADMIN"] } else { &[] };
    embed_resource::compile("icon.rc", admin).manifest_optional().unwrap();
}
