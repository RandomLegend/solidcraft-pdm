//! Checking a design's signature (SolidCraft 0.51) with SolidCraft's own `file.verify`, run by its
//! command line program on a worker thread. The PDM reads who a file says signed it
//! (`scformat::Signature`); only this check says whether the signature is genuine.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;
use serde::Deserialize;

/// What `file.verify` found.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Check {
    /// `unsigned`, `valid`, `not_covered`, `invalid` or `unsupported`.
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub truncated: bool,
    /// Oldest first; the last is the newest signed save.
    #[serde(default)]
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Record {
    /// `ed25519` or `openpgp`.
    pub method: String,
    /// The OpenPGP key's fingerprint, or the Ed25519 key's SHA-256, in hex.
    pub key_id: String,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub created: Option<u64>,
    pub covered: bool,
}

impl Check {
    /// The newest signed save.
    pub fn newest(&self) -> Option<&Record> {
        self.records.last()
    }
}

impl Record {
    /// Who signed: the key's user id, else the name the signer wrote, else the key.
    pub fn who(&self) -> String {
        self.user_id.clone().or_else(|| self.author.clone()).unwrap_or_else(|| short_key(&self.key_id))
    }
}

/// A key id as people compare them: upper case, no spaces.
pub fn normal_key(key: &str) -> String {
    key.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase()
}

/// The last 16 hex digits (an OpenPGP long key id), for showing.
pub fn short_key(key: &str) -> String {
    let key = normal_key(key);
    key[key.len().saturating_sub(16)..].to_owned()
}

/// Whether `key` is one of `trusted` (fingerprints, any case and spacing).
pub fn is_trusted(key: &str, trusted: &[String]) -> bool {
    let key = normal_key(key);
    !key.is_empty() && trusted.iter().any(|t| normal_key(t) == key)
}

/// Checks `file` on a worker thread. The answer is tagged with the hash of the content checked
/// (`hash`, the content expected, when the file can't be read): a copy is checked, so a save
/// meanwhile can't mix two contents.
pub fn start(ctx: &egui::Context, file: PathBuf, hash: String, cli: Option<PathBuf>, solidcraft: Option<PathBuf>) -> Receiver<(String, Result<Check, String>)> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let cli = cli.or_else(|| crate::render::cache_root().and_then(|root| crate::render::find_cli(solidcraft.as_deref(), &root)));
        let (hash, result) = match (cli, std::fs::read(&file)) {
            (None, _) => (hash, Err("SolidCraft's command line program (solidcraft-cli) is needed to check it".to_owned())),
            (_, Err(e)) => (hash, Err(e.to_string())),
            (Some(cli), Ok(bytes)) => {
                let checked = vault::hash(&bytes);
                let result = tempfile::tempdir().map_err(|e| e.to_string()).and_then(|dir| {
                    let copy = dir.path().join("design.sc");
                    std::fs::write(&copy, &bytes).map_err(|e| e.to_string())?;
                    check(&cli, &copy)
                });
                (checked, result)
            }
        };
        let _ = tx.send((hash, result));
        ctx.request_repaint();
    });
    rx
}

/// `solidcraft-cli run` with a one-command script, `file.verify` of `file`.
pub fn check(cli: &Path, file: &Path) -> Result<Check, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let script = dir.path().join("verify.json");
    let out = dir.path().join("verify-results.json");
    let commands = serde_json::json!({"commands": [{"command": "file.verify", "params": {"path": file.to_string_lossy()}}]});
    std::fs::write(&script, commands.to_string()).map_err(|e| e.to_string())?;
    let output = Command::new(cli)
        .arg("run")
        .arg(&script)
        .arg("--results")
        .arg("--json-out")
        .arg(&out)
        .arg("--quiet")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not start SolidCraft's command line program: {e}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let last = said.lines().rfind(|l| !l.trim().is_empty() && !l.starts_with("MESA")).unwrap_or("it failed");
        return Err(format!("SolidCraft could not check it: {last}"));
    }
    let results: Vec<Check> = std::fs::read(&out)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("SolidCraft's command line program is older than 0.51: it can't check signatures")?;
    results.into_iter().next().ok_or_else(|| "SolidCraft said nothing".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_compare_as_people_write_them() {
        assert!(is_trusted("50CF275A3909494CE9A155F2583BD9CA302C3AC4", &["50cf 275a 3909 494c e9a1  55f2 583b d9ca 302c 3ac4".into()]));
        assert!(!is_trusted("50CF275A3909494CE9A155F2583BD9CA302C3AC4", &["583BD9CA302C3AC4".into()]), "a long key id is not the fingerprint");
        assert!(!is_trusted("", &["".into()]));
        assert_eq!(short_key("50CF275A3909494CE9A155F2583BD9CA302C3AC4"), "583BD9CA302C3AC4");
    }

    /// With SolidCraft's own program, when `SCPDM_SOLIDCRAFT_CLI` names it (0.51 or newer).
    #[test]
    fn checks_signatures_with_solidcraft() {
        let Some(cli) = std::env::var_os("SCPDM_SOLIDCRAFT_CLI").map(PathBuf::from) else { return };
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/scformat/tests/fixtures/sc051");
        let gpg = check(&cli, &fixtures.join("asm/bench-signed.sc")).unwrap();
        assert_eq!(gpg.status, "valid");
        let newest = gpg.newest().unwrap();
        assert_eq!((newest.method.as_str(), newest.key_id.as_str()), ("openpgp", "50CF275A3909494CE9A155F2583BD9CA302C3AC4"));
        assert_eq!(newest.who(), "PDM Test Signer <signer@example.invalid>");
        assert_eq!(check(&cli, &fixtures.join("parts/bracket-signed.sc")).unwrap().status, "valid");
        assert_eq!(check(&cli, &fixtures.join("parts/plate.sc")).unwrap().status, "unsigned");

        // Changed by the PDM: signed, but not covering what the file is now.
        let dir = tempfile::tempdir().unwrap();
        let bytes = std::fs::read(fixtures.join("asm/bench-signed.sc")).unwrap();
        let edited = scformat::edit_document(&bytes, |doc| doc["metadata"]["revision"] = "B".into()).unwrap();
        std::fs::write(dir.path().join("bench.sc"), edited).unwrap();
        assert_eq!(check(&cli, &dir.path().join("bench.sc")).unwrap().status, "not_covered");
    }
}
