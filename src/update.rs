//! Updates from GitHub releases. A release has Occam.exe, update.txt ("build=<n>", "sha256=<hash of Occam.exe>",
//! an empty line, what's new) and update.txt.sig, made by release.ps1. Only update.txt's RSA signature is trusted, not GitHub or the network:
//! whoever can replace Occam.exe gets admin rights on every PC that installs it.
use crate::{Command, CommandExt, NO_WINDOW};
use std::{fs, path::Path};

const URL: &str = "https://github.com/SpaceJamp/Occam/releases/";
/// Modulus (hex) of the public key, exponent 65537. Written by release.ps1; the private key never leaves its owner.
const KEY: &str = include_str!("../assets/update-key.txt");

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptHash(alg: usize, key: *const u8, key_len: u32, data: *const u8, len: u32, out: *mut u8, out_len: u32) -> i32;
    fn BCryptImportKeyPair(alg: usize, import: usize, kind: *const u16, key: *mut usize, blob: *const u8, len: u32, flags: u32) -> i32;
    fn BCryptVerifySignature(key: usize, pad: *const *const u16, hash: *const u8, hash_len: u32, sig: *const u8, sig_len: u32, flags: u32) -> i32;
    fn BCryptDestroyKey(key: usize) -> i32;
}

#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub build: u32,
    pub notes: String, // what's new
    pub sha256: String,
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    let status = unsafe { BCryptHash(0x41, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) }; // BCRYPT_SHA256_ALG_HANDLE
    (status == 0).then_some(out)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    (s.is_ascii() && s.len().is_multiple_of(2)).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

/// True only if `sig` is the key owner's RSA (PKCS#1, SHA-256) signature of `data`.
fn signed(data: &[u8], sig: &[u8], key: &str) -> bool {
    let (Some(modulus), Some(hash)) = (unhex(key).filter(|m| m.len() >= 384), sha256(data)) else { return false };
    // BCRYPT_RSAKEY_BLOB: magic "RSA1", bits, exponent length, modulus length, no primes; then exponent and modulus
    let mut blob: Vec<u8> = [0x3141_5352, modulus.len() as u32 * 8, 3, modulus.len() as u32, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    blob.extend([1, 0, 1]);
    blob.extend(&modulus);
    let mut h = 0;
    unsafe {
        if BCryptImportKeyPair(0xE1, 0, crate::wide("RSAPUBLICBLOB").as_ptr(), &mut h, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false; // 0xE1: BCRYPT_RSA_ALG_HANDLE
        }
        let alg = crate::wide("SHA256");
        let ok = BCryptVerifySignature(h, &alg.as_ptr(), hash.as_ptr(), 32, sig.as_ptr(), sig.len() as u32, 2) == 0; // BCRYPT_PAD_PKCS1
        BCryptDestroyKey(h);
        ok
    }
}

fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.split_once('=').filter(|(key, _)| *key == name)).map(|(_, v)| v.trim())
}

/// The release in a signed update.txt, or None if it isn't newer than `current`: an old signed release must not
/// be able to bring back bugs that were fixed since.
fn newer(text: &[u8], sig: &[u8], key: &str, current: u32) -> Result<Option<Release>, String> {
    if !signed(text, sig, key) {
        return Err("The update isn't signed by Occam's author, so it was ignored".into());
    }
    let text = String::from_utf8_lossy(text).replace('\r', "");
    let (text, notes) = text.split_once("\n\n").unwrap_or((&text, ""));
    let build = field(text, "build").and_then(|b| b.parse().ok()).ok_or("The update has no build number")?;
    let sha256 = field(text, "sha256").ok_or("The update has no fingerprint")?.to_lowercase();
    Ok((build > current).then(|| Release { build, sha256, notes: notes.trim().into() }))
}

fn download(name: &str) -> Result<Vec<u8>, String> {
    // curl comes with Windows. -q: ignore a .curlrc, which any program could have written.
    let args = ["-q", "--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--max-time", "300", "--max-filesize", "100000000"];
    let out = Command::new("curl").args(args).arg(format!("{URL}{name}")).creation_flags(NO_WINDOW).output().map_err(|e| format!("Could not start curl: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("Could not download {name}: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// Without a key there's nothing to check, so don't contact GitHub.
pub fn set_up() -> bool {
    !KEY.trim().is_empty()
}

/// Looks for a newer release. Takes a few seconds, so don't call it from the UI.
pub fn check() -> Result<Option<Release>, String> {
    if !set_up() {
        return Err("Updates aren't set up yet: there's no signing key".into());
    }
    let current = env!("OCCAM_BUILD").parse().map_err(|_| "This copy has no build number, so it can't tell what's newer")?;
    latest(current)
}

fn latest(current: u32) -> Result<Option<Release>, String> {
    // GitHub keeps sending "latest" to the previous release for minutes, separately for each file. So ask with an
    // address it hasn't seen, and take the other files from that very build. Unsigned, the number only picks the address.
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
    let text = download(&format!("latest/download/update.txt?{now}"))?;
    let build: u32 = field(&String::from_utf8_lossy(&text), "build").and_then(|b| b.parse().ok()).ok_or("The update has no build number")?;
    newer(&text, &download(&format!("download/build-{build}/update.txt.sig"))?, KEY, current)
}

/// Downloads `r` and puts it in place of the running `exe`. The new one runs from the next start.
pub fn install(r: &Release, exe: &Path) -> Result<(), String> {
    replace(exe, &download(&format!("download/build-{}/Occam.exe", r.build))?, r)
}

fn replace(exe: &Path, new: &[u8], r: &Release) -> Result<(), String> {
    if sha256(new).map(|h| hex(&h)).as_ref() != Some(&r.sha256) {
        return Err("The downloaded Occam.exe doesn't match its signed fingerprint, so it wasn't installed".into());
    }
    let (tmp, old) = (exe.with_extension("new"), exe.with_extension("old"));
    let err = |e: std::io::Error| format!("Could not replace Occam.exe: {e}");
    fs::write(&tmp, new).map_err(err)?;
    fs::rename(exe, &old).map_err(err)?; // Windows can rename a running exe, just not overwrite it
    fs::rename(&tmp, exe).map_err(|e| {
        fs::rename(&old, exe).ok();
        err(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Signed with a throwaway key that no longer exists.
    const TEXT: &[u8] = include_bytes!("../assets/test-update.txt");
    const SIG: &[u8] = include_bytes!("../assets/test-update.txt.sig");
    const TEST_KEY: &str = include_str!("../assets/test-update-key.txt");

    #[test]
    #[ignore = "needs the internet: checks the release that's on GitHub now"]
    fn published_release() {
        let r = latest(0).unwrap().unwrap();
        let dir = std::env::temp_dir().join(format!("occam-release-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("Occam.exe");
        fs::write(&exe, "running").unwrap();
        let done = install(&r, &exe);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(done, Ok(()));
        println!("build {} installs:\n{}", r.build, r.notes);
    }

    #[test]
    fn only_signed_newer_releases() {
        assert_eq!(hex(&sha256(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let r = newer(TEXT, SIG, TEST_KEY, 22).unwrap().unwrap();
        assert_eq!((r.build, r.notes.as_str()), (23, "- First change\nbuild=99")); // the notes can't pose as the build number
        assert_eq!(newer(TEXT, SIG, TEST_KEY, 23), Ok(None)); // same build
        assert_eq!(newer(TEXT, SIG, TEST_KEY, 99), Ok(None)); // older: no going back
        // Any change to the text, signature or key must be refused.
        let flip = |b: &[u8]| { let mut b = b.to_vec(); b[6] ^= 1; b };
        assert!(newer(&flip(TEXT), SIG, TEST_KEY, 22).is_err());
        assert!(newer(TEXT, &flip(SIG), TEST_KEY, 22).is_err());
        assert!(newer(TEXT, &[], TEST_KEY, 22).is_err());
        let other_key = TEST_KEY.trim().replacen(&TEST_KEY[20..22], if &TEST_KEY[20..22] == "aa" { "ab" } else { "aa" }, 1);
        assert!(newer(TEXT, SIG, &other_key, 22).is_err());
        for bad in ["", "zz", "abc", "00ff", "é"] {
            assert!(newer(TEXT, SIG, bad, 22).is_err());
        }
        // The exe must be the one in the signed text ("abc" there); otherwise nothing is touched.
        let dir = std::env::temp_dir().join(format!("occam-update-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("Occam.exe");
        fs::write(&exe, "running").unwrap();
        assert!(replace(&exe, b"abd", &r).is_err());
        let untouched = fs::read(&exe).unwrap() == b"running" && fs::read_dir(&dir).unwrap().count() == 1;
        let done = replace(&exe, b"abc", &r);
        let (now, old) = (fs::read(&exe).unwrap(), fs::read(dir.join("Occam.old")).unwrap());
        fs::remove_dir_all(&dir).unwrap();
        assert!(untouched);
        assert_eq!(done, Ok(()));
        assert_eq!((now.as_slice(), old.as_slice()), (&b"abc"[..], &b"running"[..]));
    }
}
