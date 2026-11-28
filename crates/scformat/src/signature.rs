//! A design's signatures (SolidCraft 0.51's provenance, `docs/formats/cose-provenance.md`), as the
//! file states them.
//!
//! A container may hold `provenance/log.cbor`: a chain of records, each signing a manifest of the
//! design's content (the SHA-256 of `document.json`, of `container.json` and of every other entry
//! but `cache/…` and `provenance/…`). Only SolidCraft's desktop app signs (with GnuPG, on Save).
//!
//! This reads the chain without checking a signature: who the newest record says signed, and
//! whether its manifest names exactly this file's content ([`Signature::covers`]). That is what
//! the PDM needs to know before it changes a file: any change to a covered design leaves its
//! signature covering an earlier version (SolidCraft: *not covered*). Whether the signature is
//! genuine is SolidCraft's `file.verify` to say.

use std::io::{Read, Seek};

use sha2::{Digest, Sha256};

/// The container entry holding the records.
pub const ENTRY: &str = "provenance/log.cbor";
/// SolidCraft's bounds: the entry, and a record.
const MAX_ENTRY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RECORDS: usize = 64;
const MAX_PARTS: usize = 10_000;
const MAX_DEPTH: usize = 32;

/// What a design's provenance entry says, read but not verified.
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    /// Signed saves in the file (the chain's records).
    pub records: usize,
    /// The newest record's manifest names this file's content as it is: the PDM changing the
    /// file would leave the signature covering an earlier version. `false` only when the file is
    /// known to differ from what was signed; when that can't be told (a signature of a newer
    /// SolidCraft, a damaged entry, content too large to compare) it is `true`, so the PDM asks
    /// rather than breaks a signature that may be valid.
    pub covers: bool,
    /// `ed25519` (a COSE record) or `openpgp` (GnuPG); `None` when unreadable.
    pub method: Option<String>,
    /// The newest signer, as the file names it: the OpenPGP key's first user id, else the author
    /// text it wrote. Not proof of anything until SolidCraft has checked the signature.
    pub signer: Option<String>,
    /// The signer's clock, Unix seconds (not authenticated).
    pub created: Option<u64>,
    /// Why the entry could not be read (a newer version, or damaged). The PDM still treats the
    /// design as signed ([`Signature::covers`]); SolidCraft's check says what it is.
    pub unreadable: Option<String>,
}

impl Signature {
    /// `signed by Ada <ada@example.com>`, or `signed` when it names no one.
    pub fn label(&self) -> String {
        match &self.signer {
            Some(s) => format!("signed by {s}"),
            None => "signed".to_owned(),
        }
    }
}

/// The signature of a container, when it holds one; `zip` positioned anywhere.
pub(crate) fn read<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Option<Signature> {
    let entry = zip.by_name(ENTRY).ok()?;
    let mut log = Vec::new();
    if entry.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut log).is_err() || log.len() as u64 > MAX_ENTRY_BYTES {
        return Some(unreadable(0, "the signature entry is too large"));
    }
    let (records, newest) = match newest_record(&log) {
        Ok(r) => r,
        Err(why) => return Some(unreadable(0, why)),
    };
    let (method, manifest, key) = match open_record(&newest) {
        Ok(r) => r,
        Err(why) => return Some(unreadable(records, why)),
    };
    let field = |name: &str| manifest.get(name);
    let created = field("created").and_then(Cbor::as_uint);
    let author = field("author").and_then(Cbor::as_text).map(str::to_owned);
    let signer = key.as_deref().and_then(first_user_id).or(author);
    let covers = covers(zip, &manifest).unwrap_or(true);
    Some(Signature { records, covers, method: Some(method.to_owned()), signer, created, unreadable: None })
}

fn unreadable(records: usize, why: impl Into<String>) -> Signature {
    Signature { records, covers: true, method: None, signer: None, created: None, unreadable: Some(why.into()) }
}

/// The envelope's record count and its newest record's bytes.
fn newest_record(log: &[u8]) -> Result<(usize, Vec<u8>), String> {
    let envelope = Cbor::decode(log)?;
    if envelope.get("v").and_then(Cbor::as_uint) != Some(1) {
        return Err("written by a newer SolidCraft (another signature format)".into());
    }
    let records = envelope.get("records").and_then(Cbor::as_array).ok_or("no records")?;
    if records.is_empty() || records.len() > MAX_RECORDS {
        return Err("no records, or too many".into());
    }
    let newest = records.last().and_then(Cbor::as_bytes).ok_or("a record is not a byte string")?;
    Ok((records.len(), newest.to_vec()))
}

/// A record's method, manifest, and (OpenPGP) the signer's public key packets.
fn open_record(record: &[u8]) -> Result<(&'static str, Cbor, Option<Vec<u8>>), String> {
    let value = Cbor::decode(record)?;
    match value {
        // COSE_Sign1: tag 18, [protected, unprotected, payload, signature].
        Cbor::Tag(18, inner) => {
            let payload = inner.as_array().and_then(|a| a.get(2)).and_then(Cbor::as_bytes).ok_or("a COSE record without its payload")?;
            Ok(("ed25519", Cbor::decode(payload)?, None))
        }
        Cbor::Map(_) if value.get("kind").and_then(Cbor::as_text) == Some("openpgp") => {
            let manifest = value.get("manifest").and_then(Cbor::as_bytes).ok_or("an OpenPGP record without its manifest")?;
            let key = value.get("key").and_then(Cbor::as_bytes).map(<[u8]>::to_vec);
            Ok(("openpgp", Cbor::decode(manifest)?, key))
        }
        _ => Err("a record of an unknown kind".into()),
    }
}

/// Bytes [`covers`] decompresses and hashes at most, per file: the document and the small entries
/// the PDM changes. A file needing more is taken as covered (the safe side: the PDM asks first).
const HASH_BUDGET: u64 = 64 * 1024 * 1024;

/// Whether `manifest` names the container's content as it is, as SolidCraft's verifier compares
/// it; `None` when that can't be told cheaply (the caller then assumes it does). A payload named
/// by its own SHA-256 (`blobs/<sha256>.<ext>`, as SolidCraft names them) is compared by name and
/// length rather than read again; everything else is hashed.
fn covers<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, manifest: &Cbor) -> Option<bool> {
    let mut budget = HASH_BUDGET;
    let mut digest = |zip: &mut zip::ZipArchive<R>, name: &str| -> Option<(u64, [u8; 32])> {
        let entry = zip.by_name(name).ok()?;
        if entry.size() > budget {
            return None;
        }
        let mut hasher = Sha256::new();
        let mut len = 0u64;
        let mut reader = entry.take(budget + 1);
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            len += n as u64;
            hasher.update(&buf[..n]);
        }
        budget = budget.checked_sub(len)?;
        Some((len, hasher.finalize().into()))
    };
    for (name, key) in [("document.json", "document"), ("container.json", "container")] {
        let signed = manifest.get(key)?.as_bytes()?;
        if signed != digest(zip, name)?.1 {
            return Some(false);
        }
    }
    let parts = manifest.get("parts")?.as_array()?;
    if parts.len() > MAX_PARTS {
        return None;
    }
    let names: std::collections::HashSet<String> =
        (0..zip.len()).filter_map(|i| zip.name_for_index(i).map(str::to_owned)).filter(|n| authoritative(n)).collect();
    let signed: std::collections::HashSet<&str> = parts.iter().filter_map(|p| p.get("name")?.as_text()).collect();
    if names.len() != parts.len() || signed.len() != parts.len() {
        return Some(false);
    }
    for part in parts {
        let name = part.get("name")?.as_text()?;
        if !names.contains(name) {
            return Some(false);
        }
        let (len, sha) = (part.get("len")?.as_uint()?, part.get("sha256")?.as_bytes()?);
        let (now_len, now_sha) = match blob_digest(name) {
            Some(named) => (zip.by_name(name).ok()?.size(), named),
            None => digest(zip, name)?,
        };
        if now_len != len || now_sha != sha {
            return Some(false);
        }
    }
    Some(true)
}

/// The SHA-256 a payload is named by: `blobs/<64 hex digits>`, optionally with an extension.
fn blob_digest(name: &str) -> Option<[u8; 32]> {
    let rest = name.strip_prefix("blobs/")?;
    let (hex, ext) = rest.split_at_checked(64)?;
    if !(ext.is_empty() || (ext.starts_with('.') && !ext.contains('/'))) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The entries a signature binds (SolidCraft's `is_authoritative`).
pub(crate) fn authoritative(name: &str) -> bool {
    name != "document.json" && name != "container.json" && !name.starts_with("cache/") && !name.starts_with("provenance/")
}

/// The first User ID packet (tag 13) of an OpenPGP transferable public key, as text.
fn first_user_id(mut packets: &[u8]) -> Option<String> {
    while let Some((&first, rest)) = packets.split_first() {
        if first & 0x80 == 0 {
            return None;
        }
        let (tag, len, rest) = if first & 0x40 != 0 {
            // New format: one, two or five length octets (partial lengths aren't used for keys).
            let (&o, rest) = rest.split_first()?;
            match o {
                0..=191 => (first & 0x3f, o as usize, rest),
                192..=223 => {
                    let (&o2, rest) = rest.split_first()?;
                    (first & 0x3f, ((o as usize - 192) << 8) + o2 as usize + 192, rest)
                }
                255 => (first & 0x3f, u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize, rest.get(4..)?),
                _ => return None,
            }
        } else {
            let tag = (first >> 2) & 0x0f;
            match first & 3 {
                0 => (tag, *rest.first()? as usize, rest.get(1..)?),
                1 => (tag, u16::from_be_bytes(rest.get(..2)?.try_into().ok()?) as usize, rest.get(2..)?),
                2 => (tag, u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize, rest.get(4..)?),
                _ => return None,
            }
        };
        let body = rest.get(..len)?;
        if tag == 13 {
            return Some(String::from_utf8_lossy(body).into_owned()).filter(|s| !s.trim().is_empty());
        }
        packets = &rest[len..];
    }
    None
}

/// The CBOR (RFC 8949) values a provenance entry uses; decoding is bounded in depth and size.
#[derive(Clone, Debug, PartialEq)]
enum Cbor {
    Uint(u64),
    Neg,
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Cbor>),
    Map(Vec<(Cbor, Cbor)>),
    Tag(u64, Box<Cbor>),
    Simple,
}

impl Cbor {
    fn decode(bytes: &[u8]) -> Result<Cbor, String> {
        let mut at = 0;
        let value = Cbor::item(bytes, &mut at, 0)?;
        Ok(value)
    }

    fn item(b: &[u8], at: &mut usize, depth: usize) -> Result<Cbor, String> {
        if depth > MAX_DEPTH {
            return Err("nested too deep".into());
        }
        let short = || "cut short".to_owned();
        let first = *b.get(*at).ok_or_else(short)?;
        *at += 1;
        let (major, info) = (first >> 5, first & 0x1f);
        let n: u64 = match info {
            0..=23 => info as u64,
            24..=27 => {
                let size = 1usize << (info - 24);
                let raw = b.get(*at..*at + size).ok_or_else(short)?;
                *at += size;
                raw.iter().fold(0u64, |n, &x| n << 8 | x as u64)
            }
            _ => return Err("indefinite lengths are not used here".into()),
        };
        // A count can't promise more items than bytes are left (each takes at least one).
        let left = (b.len() - *at) as u64;
        Ok(match major {
            0 => Cbor::Uint(n),
            1 => Cbor::Neg,
            2 | 3 => {
                if n > left {
                    return Err(short());
                }
                let raw = b[*at..*at + n as usize].to_vec();
                *at += n as usize;
                if major == 2 { Cbor::Bytes(raw) } else { Cbor::Text(String::from_utf8(raw).map_err(|_| "text that isn't UTF-8")?) }
            }
            4 => {
                if n > left {
                    return Err(short());
                }
                let mut items = Vec::with_capacity((n as usize).min(1024));
                for _ in 0..n {
                    items.push(Cbor::item(b, at, depth + 1)?);
                }
                Cbor::Array(items)
            }
            5 => {
                if n > left / 2 {
                    return Err(short());
                }
                let mut pairs = Vec::with_capacity((n as usize).min(1024));
                for _ in 0..n {
                    let key = Cbor::item(b, at, depth + 1)?;
                    pairs.push((key, Cbor::item(b, at, depth + 1)?));
                }
                Cbor::Map(pairs)
            }
            6 => Cbor::Tag(n, Box::new(Cbor::item(b, at, depth + 1)?)),
            _ => Cbor::Simple,
        })
    }

    fn get(&self, key: &str) -> Option<&Cbor> {
        match self {
            Cbor::Map(pairs) => pairs.iter().find(|(k, _)| k.as_text() == Some(key)).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_uint(&self) -> Option<u64> {
        if let Cbor::Uint(n) = self { Some(*n) } else { None }
    }

    fn as_bytes(&self) -> Option<&[u8]> {
        if let Cbor::Bytes(b) = self { Some(b) } else { None }
    }

    fn as_text(&self) -> Option<&str> {
        if let Cbor::Text(t) = self { Some(t) } else { None }
    }

    fn as_array(&self) -> Option<&[Cbor]> {
        if let Cbor::Array(a) = self { Some(a) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_cbor_is_refused_not_allocated() {
        // An array promising 2^63 items in a few bytes, and nesting past the bound.
        assert!(Cbor::decode(&[0x9b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(Cbor::decode(&[0x81; 40]).is_err());
        assert!(Cbor::decode(&[0x5f]).is_err(), "indefinite length");
        assert_eq!(Cbor::decode(&[0x83, 0x01, 0x20, 0x61, b'a']).unwrap(), Cbor::Array(vec![Cbor::Uint(1), Cbor::Neg, Cbor::Text("a".into())]));
    }

    #[test]
    fn payloads_are_named_by_their_digest() {
        let hex = "c3c3b587193b0ee7bf1c8395a22f9b062ec242a04be55b1f35c33d5504f73bf3";
        assert_eq!(blob_digest(&format!("blobs/{hex}.step")).map(|d| d[0]), Some(0xc3));
        assert!(blob_digest(&format!("blobs/{hex}")).is_some());
        assert!(blob_digest(&format!("blobs/{hex}x")).is_none());
        assert!(blob_digest(&format!("blobs/{hex}.a/b")).is_none());
        assert!(blob_digest("blobs/zz.step").is_none());
        assert!(blob_digest(&format!("drawings/{hex}.json")).is_none());
    }

    #[test]
    fn reads_the_user_id_of_an_openpgp_key() {
        // A public key packet (new format, tag 6), then a user id (tag 13).
        let mut key = vec![0xc6, 3, 4, 0, 0];
        key.extend([0xcd, 9]);
        key.extend(b"Ada <a@x>");
        assert_eq!(first_user_id(&key).as_deref(), Some("Ada <a@x>"));
        // Old-format packets: public key (tag 6, one length octet), user id (tag 13).
        let mut old = vec![0x98, 2, 4, 0, 0xb4, 3];
        old.extend(b"Bob");
        assert_eq!(first_user_id(&old).as_deref(), Some("Bob"));
        assert_eq!(first_user_id(&[0xcd, 200]), None, "cut short");
    }
}
