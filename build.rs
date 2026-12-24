// Embeds the icon (Explorer, Start, shortcuts) and, in release builds, the manifest that makes Windows
// always run Occam.exe as admin. Debug builds skip it so `cargo test` works from a normal terminal.
fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=occam.manifest");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=.git/logs/HEAD"); // changes with every commit
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).output().ok().filter(|o| o.status.success());
        out.map_or("unknown".into(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    // Build number: how many commits it has. The commit ends in "-dirty" if built from uncommitted changes.
    println!("cargo:rustc-env=OCCAM_BUILD={}", git(&["rev-list", "--count", "HEAD"]));
    println!("cargo:rustc-env=OCCAM_COMMIT={}", git(&["describe", "--always", "--dirty", "--exclude=*"]));
    let admin: &[&str] = if std::env::var("PROFILE").as_deref() == Ok("release") { &["REQUIRE_ADMIN"] } else { &[] };
    embed_resource::compile("icon.rc", admin).manifest_optional().unwrap();
}
