//! A linked design's fingerprint, as a link records it in `file_sha256`.
//!
//! SolidCraft records one of two (design format 77, SolidCraft 0.54, `linked-design-content-digest`):
//!
//! - **`content-v1:<sha256>`**, the design's *content* fingerprint (`design_content_sha256` in
//!   SolidCraft's `io` crate): what the design says, leaving out its model and display caches,
//!   signatures, container packaging, compression and entry order. Links saved since 0.54 keep
//!   this one whenever the linked file is a design.
//! - **an unprefixed SHA-256 of the whole file**, as links saved before (SolidCraft 0.41, format
//!   46) and links to files that aren't designs keep it.
//!
//! SolidCraft compares a link with the file in the form the link has, so the PDM, bringing a link
//! up to date, writes the new fingerprint in that same form ([`Fingerprints::matching`]).

use std::io::Read;

use sha2::{Digest, Sha256};

use crate::{DRAWING_FORMAT_PREFIX, MAX_PART_BYTES, RawContainer, ZIP_SIGNATURE, read_bounded};

/// The prefix of a content fingerprint.
pub const CONTENT_PREFIX: &str = "content-v1:";

/// Both fingerprints of one file's bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fingerprints {
    /// The SHA-256 of the whole file, lower-case hex.
    pub whole: String,
    /// `content-v1:<sha256>`; `None` when the bytes aren't a design SolidCraft fingerprints (a
    /// drawing, a damaged file, a design too old to name its format).
    pub content: Option<String>,
}

impl Fingerprints {
    pub fn of(bytes: &[u8]) -> Self {
        Fingerprints { whole: hex(&Sha256::digest(bytes)), content: content_sha256(bytes) }
    }

    /// Whether a link that recorded `recorded` read these bytes.
    pub fn matches(&self, recorded: &str) -> bool {
        if recorded.starts_with(CONTENT_PREFIX) { self.content.as_deref() == Some(recorded) } else { recorded == self.whole }
    }

    /// The fingerprint to record in place of `recorded`, in its form: the content fingerprint for a
    /// link that keeps one (`None` when these bytes have none), else the whole file's.
    pub fn matching(&self, recorded: &str) -> Option<&str> {
        if recorded.starts_with(CONTENT_PREFIX) { self.content.as_deref() } else { Some(&self.whole) }
    }
}

/// The design's content fingerprint, `content-v1:<sha256>`, as SolidCraft 0.54+ computes it:
///
/// - a container: SHA-256 over `container\0`, the SHA-256 of `document.json` (uncompressed), then
///   for every other entry but `container.json`, `cache/…` and `provenance/…`, in name order, its
///   name's length (little-endian u64), its name and the SHA-256 of its content;
/// - plain JSON: SHA-256 over `json\0` and the document written compactly with every object's keys
///   in order, so layout and key order don't count.
///
/// `None` for anything that isn't a design SolidCraft would fingerprint.
pub fn content_sha256(bytes: &[u8]) -> Option<String> {
    if bytes.len() as u64 > MAX_PART_BYTES {
        return None;
    }
    let digest = if bytes.starts_with(&ZIP_SIGNATURE) { container(bytes)? } else { plain(bytes)? };
    Some(format!("{CONTENT_PREFIX}{}", hex(&digest)))
}

fn container(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let head: RawContainer = serde_json::from_slice(&read_entry(&mut zip, "container.json")?).ok()?;
    if head.content.as_deref() == Some("drawing") {
        return None;
    }
    let document = read_entry(&mut zip, "document.json")?;
    let mut hash = Sha256::new();
    hash.update(b"container\0");
    hash.update(Sha256::digest(&document));
    let mut names: Vec<String> = zip.file_names().filter(|n| is_authoritative(n)).map(str::to_owned).collect();
    names.sort_unstable();
    for name in names {
        let content = read_entry(&mut zip, &name)?;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update(Sha256::digest(&content));
    }
    Some(hash.finalize().to_vec())
}

/// The entries a signature binds, and the content fingerprint with it.
fn is_authoritative(name: &str) -> bool {
    name != "document.json" && name != "container.json" && !name.starts_with("cache/") && !name.starts_with("provenance/")
}

fn read_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    read_bounded(zip.by_name(name).ok()?, MAX_PART_BYTES, "entry").ok()
}

fn plain(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let format = doc.get("format")?.as_str()?;
    if format.starts_with(DRAWING_FORMAT_PREFIX) || crate::design_format_number(format).is_none() {
        return None;
    }
    // SolidCraft reads the document into a map that keeps its keys in order, and writes it back.
    sort_keys(&mut doc);
    let mut hash = Sha256::new();
    hash.update(b"json\0");
    hash.update(serde_json::to_vec(&doc).ok()?);
    Some(hash.finalize().to_vec())
}

fn sort_keys(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.sort_keys();
            map.values_mut().for_each(sort_keys);
        }
        serde_json::Value::Array(list) => list.iter_mut().for_each(sort_keys),
        _ => {}
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_json_ignores_layout_and_key_order() {
        let a = br#"{"format":"solidcraft/92","name":"A","metadata":{"revision":"B","part_number":"P-1"}}"#;
        let b = b"{\n  \"name\": \"A\",\n  \"metadata\": {\"part_number\": \"P-1\", \"revision\": \"B\"},\n  \"format\": \"solidcraft/92\"\n}\n";
        let (fa, fb) = (Fingerprints::of(a), Fingerprints::of(b));
        assert_ne!(fa.whole, fb.whole);
        assert_eq!(fa.content, fb.content);
        assert!(fa.content.as_deref().unwrap().starts_with(CONTENT_PREFIX));
        // A real change counts.
        let c = br#"{"format":"solidcraft/92","name":"A","metadata":{"revision":"C","part_number":"P-1"}}"#;
        assert_ne!(Fingerprints::of(c).content, fa.content);
    }

    #[test]
    fn only_designs_have_a_content_fingerprint() {
        assert_eq!(content_sha256(br#"{"format":"solidcraft-drawing/27","sheets":[]}"#), None);
        assert_eq!(content_sha256(br#"{"name":"very old"}"#), None);
        assert_eq!(content_sha256(b"not json"), None);
    }

    #[test]
    fn a_link_keeps_its_form() {
        let f = Fingerprints::of(br#"{"format":"solidcraft/92"}"#);
        let content = f.content.clone().unwrap();
        assert!(f.matches(&f.whole) && f.matches(&content));
        assert!(!f.matches("content-v1:00") && !f.matches("00"));
        assert_eq!(f.matching("old whole digest"), Some(f.whole.as_str()));
        assert_eq!(f.matching("content-v1:old"), Some(content.as_str()));
        let drawing = Fingerprints::of(br#"{"format":"solidcraft-drawing/27"}"#);
        assert_eq!(drawing.matching("content-v1:old"), None);
    }
}
