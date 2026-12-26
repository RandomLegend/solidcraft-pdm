//! The PDM vault: a folder of SolidCraft designs whose versions are kept in `.pdm/`.
//!
//! ```text
//! my-designs/
//!   .pdm/vault.db          SQLite: documents, versions, cached hashes of working files
//!   .pdm/objects/ab/cdef…  every checked-in version and thumbnail, by SHA-256 (see `store`)
//!   enclosure/case.solidcraft
//!   …
//! ```
//!
//! The working files stay ordinary files that SolidCraft opens and saves as usual. A *document*
//! is a tracked file; *checking in* records its current content as the next version. Paths are
//! relative to the vault root with `/` separators.
//!
//! Single user for now: there is no check-out or locking.

mod lifecycle;
mod shared;
mod store;
mod trash;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

pub use lifecycle::{Lifecycle, Release, ReleaseFile, RevisionScheme, State, next_revision};
pub use shared::{Lock, Stats, is_hash};
pub use store::hash;
pub use trash::Deleted;
use store::{Store, write_atomic};

pub const PDM_DIR: &str = ".pdm";
const SCHEMA_VERSION: i32 = 6;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{} is not inside a vault (no {PDM_DIR} folder found); create one with init", .0.display())]
    NotAVault(PathBuf),
    #[error("{} is already a vault", .0.display())]
    AlreadyAVault(PathBuf),
    #[error("vault was made by a newer version of this tool (schema {0})")]
    NewerSchema(i32),
    #[error("{} is outside the vault", .0.display())]
    OutsideVault(PathBuf),
    #[error("{0} is not tracked; check it in first")]
    NotTracked(String),
    #[error("{0} has no version {1}")]
    NoSuchVersion(String, u32),
    #[error("{0} has not changed since its last version")]
    Unchanged(String),
    #[error("{0} does not exist")]
    Missing(String),
    #[error("{0} already exists")]
    Exists(String),
    #[error("{0:?} is not a valid path in the vault (use folder/name; no \"..\", no hidden names)")]
    InvalidPath(String),
    #[error("folder {0} is not empty")]
    FolderNotEmpty(String),
    #[error("{0} has changes that are not checked in; check in first")]
    NotCheckedIn(String),
    #[error("{0} is obsolete")]
    Obsolete(String),
    #[error("{0} is not released")]
    NotReleased(String),
    #[error("{0} is released as revision {1} already; revise it to work on the next revision")]
    AlreadyReleased(String, String),
    #[error("{0} was released as revision {1} before; choose another")]
    RevisionTaken(String, String),
    #[error("could not change the design: {0}")]
    Design(String),
    #[error("{0} is longer than SolidCraft allows (4 KiB)")]
    TooLong(String),
    #[error("{0} is checked out by {1}")]
    Locked(String, String),
    #[error("vault store is damaged: {0}")]
    Corrupt(String),
    #[error("{}", signed_message(.0))]
    Signed(Vec<String>),
}

fn signed_message(paths: &[String]) -> String {
    let (who, them, their) = if paths.len() == 1 { ("is", "it", "its signature") } else { ("are", "them", "their signatures") };
    format!(
        "{} {who} signed in SolidCraft, and the PDM can't sign: changing {them} here leaves {their} covering only the version before. \
         Change {them} in SolidCraft and save signed, or choose to change {them} anyway",
        paths.join(", ")
    )
}

/// What the PDM may do to a design whose signature covers it (SolidCraft 0.51) when a change
/// would leave the signature covering only the version before: only SolidCraft's desktop app
/// signs, so the PDM can't sign the changed file again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Signed {
    /// Change nothing; the call fails with [`Error::Signed`].
    #[default]
    Refuse,
    /// Releasing: record the release without writing the revision into the file (the signature
    /// keeps covering it). Anything else: as `Refuse`.
    Keep,
    /// Change it anyway: SolidCraft then shows the signature as not covering the file.
    Unsign,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One recorded version of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// 1, 2, 3… per document.
    pub number: u32,
    pub hash: String,
    pub size: u64,
    pub comment: String,
    pub author: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Where the file was when this version was checked in.
    pub path: String,
    /// Properties read from the design at check-in (absent when it was not a readable design).
    pub name: Option<String>,
    pub part_number: Option<String>,
    pub revision: Option<String>,
    pub description: Option<String>,
    pub project: Option<String>,
    /// The design's own `author` property (distinct from `author`, who checked this version in).
    pub design_author: Option<String>,
    pub organization: Option<String>,
    pub license: Option<String>,
    /// Distinct material names assigned to bodies in the design, sorted.
    pub materials: Vec<String>,
    /// Free design properties (`step.properties`: material grade, finish, supplier…).
    pub properties: BTreeMap<String, String>,
    pub format: Option<String>,
    /// Object hash of the design's saved thumbnail.
    pub thumbnail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// A design file the vault does not track yet.
    Untracked,
    /// Same content as the latest version.
    Current,
    /// Changed since the latest version.
    Modified,
    /// Tracked, but the file is gone (deleted, or moved outside the vault tool).
    Missing,
}

/// A file in the vault and how it relates to its history.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub status: Status,
    pub latest: Option<Version>,
    /// SHA-256 of the working file (absent when missing).
    pub hash: Option<String>,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// For an untracked file: a missing document whose latest version has exactly this
    /// content, so the file was probably moved there (see [`Vault::relink`]).
    pub moved_from: Option<String>,
    /// Tracked documents: work in progress, released or obsolete.
    pub state: Option<State>,
    /// The newest release, if any.
    pub release: Option<Release>,
}

pub struct Vault {
    root: PathBuf,
    db: Connection,
    store: Store,
    /// Who new versions are by; `None`: the user running the program.
    author: Option<String>,
    /// Designs whose link fingerprints the last edits brought up to date ([`Vault::take_link_updates`]).
    link_updates: Vec<LinkUpdate>,
    /// Signed designs whose link fingerprints the last edits left as they were ([`Vault::take_left_signed`]).
    left_signed: Vec<String>,
}

impl Vault {
    /// Makes `root` a vault.
    pub fn init(root: impl AsRef<Path>) -> Result<Vault> {
        let root = canonicalize(root.as_ref())?;
        let pdm = root.join(PDM_DIR);
        if pdm.exists() {
            return Err(Error::AlreadyAVault(root));
        }
        fs::create_dir_all(pdm.join("objects"))?;
        Vault::open(root)
    }

    /// Opens the vault whose root is `root`.
    pub fn open(root: impl AsRef<Path>) -> Result<Vault> {
        let root = canonicalize(root.as_ref())?;
        let pdm = root.join(PDM_DIR);
        if !pdm.is_dir() {
            return Err(Error::NotAVault(root));
        }
        let db = Connection::open(pdm.join("vault.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        // Readers (the GUI's background scan, the CLI) don't block a writer, and vice versa.
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        migrate(&db)?;
        Ok(Vault { store: Store::new(pdm.join("objects")), root, db, author: None, link_updates: Vec::new(), left_signed: Vec::new() })
    }

    /// Opens the vault containing `path` (itself or the nearest folder above with `.pdm`).
    pub fn discover(path: impl AsRef<Path>) -> Result<Vault> {
        let start = canonicalize(path.as_ref())?;
        let mut dir = Some(start.as_path());
        while let Some(d) = dir {
            if d.join(PDM_DIR).is_dir() {
                return Vault::open(d);
            }
            dir = d.parent();
        }
        Err(Error::NotAVault(start))
    }

    /// Who the versions recorded from now on are by (a server records its users); `None`: the
    /// user running the program.
    pub fn set_author(&mut self, author: Option<String>) {
        self.author = author;
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The vault path (`a/b.solidcraft`) of a file given absolute or relative to the current folder.
    pub fn relative(&self, path: impl AsRef<Path>) -> Result<String> {
        let path = path.as_ref();
        let abs = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
        // The file itself may not exist (yet): resolve its folder, keep its name.
        let abs = normalize(&abs);
        let (dir, name) = match (abs.parent(), abs.file_name()) {
            (Some(d), Some(n)) => (d, n),
            _ => return Err(Error::OutsideVault(abs)),
        };
        let dir = canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let rel = dir.join(name);
        let rel = rel.strip_prefix(&self.root).map_err(|_| Error::OutsideVault(abs.clone()))?;
        let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if parts.is_empty() || parts[0] == PDM_DIR {
            return Err(Error::OutsideVault(abs));
        }
        Ok(parts.join("/"))
    }

    /// The absolute path of a vault path.
    pub fn absolute(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// Every design file in the vault and every tracked document, sorted by path.
    pub fn scan(&mut self) -> Result<Vec<Entry>> {
        let mut files = Vec::new();
        find_designs(&self.root, &mut files)?;
        let mut latest = self.all_latest()?;
        let mut entries = Vec::new();
        let tx = self.db.transaction()?;
        for file in files {
            let Some(path) = vault_path(&self.root, &file) else { continue };
            let meta = match fs::metadata(&file) {
                Ok(m) => m,
                Err(_) => continue, // vanished during the scan
            };
            let hash = match cached_hash(&tx, &path, &file, &meta)? {
                Some(h) => h,
                None => continue,
            };
            let latest = latest.remove(&path);
            let status = match &latest {
                None => Status::Untracked,
                Some(v) if v.hash == hash => Status::Current,
                Some(_) => Status::Modified,
            };
            entries.push(Entry {
                path,
                status,
                latest,
                hash: Some(hash),
                size: Some(meta.len()),
                modified: meta.modified().ok(),
                moved_from: None,
                state: None,
                release: None,
            });
        }
        tx.commit()?;

        // What is left of `latest` is missing. An untracked file with a missing document's
        // exact content was most likely moved.
        let missing_by_hash: HashMap<&str, &str> =
            latest.iter().map(|(path, v)| (v.hash.as_str(), path.as_str())).collect();
        for e in entries.iter_mut().filter(|e| e.status == Status::Untracked) {
            e.moved_from = e.hash.as_deref().and_then(|h| missing_by_hash.get(h)).map(|p| p.to_string());
        }
        entries.extend(latest.into_iter().map(|(path, v)| Entry {
            path,
            status: Status::Missing,
            latest: Some(v),
            hash: None,
            size: None,
            modified: None,
            moved_from: None,
            state: None,
            release: None,
        }));
        let mut lifecycles = self.all_lifecycles()?;
        for e in &mut entries {
            if let Some((state, release)) = lifecycles.remove(&e.path) {
                e.state = Some(state);
                e.release = release;
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    /// Records the file's current content as its next version (tracking it if it is new).
    pub fn check_in(&mut self, path: &str, comment: &str) -> Result<Version> {
        let bytes = self.read_working(path)?;
        let hash = hash(&bytes);
        if let Some(doc) = self.document_id(path)? {
            if self.latest(doc)?.is_some_and(|v| v.hash == hash) {
                return Err(Error::Unchanged(path.to_owned()));
            }
        }
        self.record(path, &bytes, &hash, comment)
    }

    /// Writes a new design file (never over an existing one) and checks it in as v1.
    pub fn add_new(&mut self, path: &str, bytes: &[u8], comment: &str) -> Result<Version> {
        check_path(path)?;
        let file = self.absolute(path);
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&file).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Error::Exists(path.to_owned()),
            _ => e.into(),
        })?;
        std::io::Write::write_all(&mut out, bytes)?;
        out.sync_all()?;
        self.check_in(path, comment)
    }

    /// Every version of a document, newest first.
    pub fn history(&self, path: &str) -> Result<Vec<Version>> {
        let doc = self.document_id(path)?.ok_or_else(|| Error::NotTracked(path.to_owned()))?;
        let mut stmt = self.db.prepare(&format!("{VERSION_SELECT} WHERE document_id = ?1 ORDER BY number DESC"))?;
        let versions = stmt.query_map([doc], version_from_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(versions)
    }

    /// Puts version `number`'s content back into the working file, recorded as a new version
    /// ("Restored vN"), so history only grows. Changes not yet checked in are checked in first
    /// rather than lost.
    pub fn restore(&mut self, path: &str, number: u32) -> Result<Version> {
        let doc = self.document_id(path)?.ok_or_else(|| Error::NotTracked(path.to_owned()))?;
        let target = self.version(doc, number)?.ok_or_else(|| Error::NoSuchVersion(path.to_owned(), number))?;
        let file = self.absolute(path);

        let current = match fs::read(&file) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if let Some(bytes) = &current {
            let h = hash(bytes);
            if self.latest(doc)?.is_none_or(|v| v.hash != h) {
                self.record(path, bytes, &h, &format!("Automatic check-in before restoring v{number}"))?;
            }
        }
        let latest = self.latest(doc)?.expect("a tracked document has a version");
        if latest.hash == target.hash && current.is_some() {
            return Ok(latest); // already that content
        }

        let bytes = self.store.get(&target.hash)?;
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let perms = fs::metadata(&file).ok().map(|m| m.permissions());
        write_atomic(&file, &bytes, perms.as_ref())?;
        self.record(path, &bytes, &target.hash, &format!("Restored v{number}"))
    }

    /// The stored bytes of a version (to save a copy of it elsewhere).
    pub fn version_bytes(&self, version: &Version) -> Result<Vec<u8>> {
        self.store.get(&version.hash)
    }

    /// A version's thumbnail PNG, if its design carried one.
    pub fn thumbnail(&self, version: &Version) -> Result<Option<Vec<u8>>> {
        version.thumbnail.as_deref().map(|h| self.store.get(h)).transpose()
    }

    /// Moves or renames a file inside the vault, keeping its history. For a design, the links
    /// that point at it from other designs, and its own relative links, are updated so they
    /// still lead to the same files (see [`MoveReport`]). Refused, before anything moves, when a
    /// design to update is signed as it is ([`Vault::rename_with`] can allow that).
    pub fn rename(&mut self, from: &str, to: &str) -> Result<MoveReport> {
        self.rename_with(from, to, Signed::Refuse)
    }

    /// [`Vault::rename`], doing `signed` to the signed designs whose links it updates.
    pub fn rename_with(&mut self, from: &str, to: &str, signed: Signed) -> Result<MoveReport> {
        check_path(to)?;
        let (src, dst) = (self.absolute(from), self.absolute(to));
        if !src.is_file() {
            return Err(Error::Missing(from.to_owned()));
        }
        if dst.exists() || self.document_id(to)?.is_some() {
            return Err(Error::Exists(to.to_owned()));
        }
        // Worked out before the move, while every link still resolves.
        let plan = if is_design(&src) { self.link_changes(from, to)? } else { Vec::new() };
        if signed != Signed::Unsign {
            let in_the_way: Vec<String> = plan.iter().map(|c| c.design.clone()).filter(|d| self.signed_as_is(d)).collect();
            if !in_the_way.is_empty() {
                return Err(Error::Signed(in_the_way));
            }
        }
        let mut current = Vec::new();
        for change in &plan {
            current.push(self.is_current(&change.design)?);
        }

        if let Some(dir) = dst.parent() {
            fs::create_dir_all(dir)?;
        }
        // Its Also save as files (SolidCraft 0.62), read before the move.
        let exports = if is_design(&src) { also_exported(&src) } else { Vec::new() };
        fs::rename(&src, &dst)?;
        move_exports(&exports, &dst);
        self.db.execute("UPDATE documents SET path = ?2 WHERE path = ?1", params![from, to])?;
        self.db.execute("DELETE FROM stat_cache WHERE path = ?1", [from])?;

        let mut report = MoveReport { to: to.to_owned(), updated: Vec::new(), failed: Vec::new(), left_signed: Vec::new() };
        let mut rewritten = Vec::new();
        for (change, was_current) in plan.into_iter().zip(current) {
            let path = if change.design == from { to.to_owned() } else { change.design.clone() };
            let before = fs::read(self.absolute(&path)).map(|b| scformat::Fingerprints::of(&b));
            match self.rewrite_links(&path, &change.paths) {
                Ok(()) => {
                    let comment = if path == to {
                        format!("Links updated after moving from {from}")
                    } else {
                        format!("Link to {to} updated (moved from {from})")
                    };
                    // Only a design without unsaved changes gets a version; otherwise the
                    // edit joins those changes and is checked in with them.
                    let version = if was_current {
                        let bytes = self.read_working(&path)?;
                        let h = hash(&bytes);
                        Some(self.record_with(&path, &bytes, &h, &comment, true)?.number)
                    } else {
                        None
                    };
                    if let Ok(before) = before {
                        rewritten.push((path.clone(), before));
                    }
                    report.updated.push(LinkUpdate { path, version });
                }
                Err(e) => report.failed.push((path, e.to_string())),
            }
        }
        // The assemblies that link to a design whose links were rewritten: its bodies are the
        // same, so they take its new fingerprint.
        for (path, before) in rewritten {
            for update in self.refresh_fingerprints(&path, before, "its links were updated")? {
                report.updated.retain(|u| u.path != update.path);
                report.updated.push(update);
            }
        }
        report.left_signed = std::mem::take(&mut self.left_signed);
        Ok(report)
    }

    /// The designs whose link fingerprints the edits since the last call brought up to date
    /// ([`Vault::edit_properties`], [`Vault::release_as`]).
    pub fn take_link_updates(&mut self) -> Vec<LinkUpdate> {
        std::mem::take(&mut self.link_updates)
    }

    /// The signed designs whose link fingerprints the edits since the last call left as they
    /// were: bringing them up to date would leave their signatures covering only the version
    /// before. SolidCraft shows those links as changed; *Update Links* there, saved signed, does it.
    pub fn take_left_signed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.left_signed)
    }

    /// Whether the design at `path` carries a signature that covers it as it is (SolidCraft 0.51):
    /// any change the PDM makes would leave it covering only the version before.
    pub fn signed_as_is(&self, path: &str) -> bool {
        scformat::read_file(self.absolute(path)).is_ok_and(|i| i.signed_as_is())
    }

    /// After the PDM rewrote `path` (whose bytes had the fingerprints `old`) without changing its
    /// bodies (its properties, its revision, its link paths): every design whose link to it
    /// recorded the file as it was (`file_sha256`: the whole file's SHA-256 since SolidCraft 0.41,
    /// its content fingerprint since 0.54, [`scformat::fingerprint`]) records it as it is now, in
    /// the same form, as SolidCraft's Update Links would, finding the bodies unchanged. Otherwise SolidCraft would
    /// show the link as changed. As Update Links does since SolidCraft 0.51 (format 63), the
    /// linked component takes the design's new properties too (a part number or revision the
    /// assembly didn't change itself), so its bill of materials and drawings show them. That
    /// changes those designs too, so the designs linking to them follow in turn. A link that
    /// already recorded another fingerprint (a real change since) is left to show as changed;
    /// designs checked out by someone are left alone, and so are designs signed as they are
    /// ([`Vault::take_left_signed`]). A design without unsaved changes gets a version that keeps
    /// its state, as after a move.
    fn refresh_fingerprints(&mut self, path: &str, old: scformat::Fingerprints, why: &str) -> Result<Vec<LinkUpdate>> {
        let mut updates: Vec<LinkUpdate> = Vec::new();
        let mut queue = vec![(path.to_owned(), old)];
        let mut done: HashSet<String> = HashSet::new();
        while let Some((target, old)) = queue.pop() {
            let Ok(bytes) = fs::read(self.absolute(&target)) else { continue };
            let new = scformat::Fingerprints::of(&bytes);
            if new == old || !done.insert(target.clone()) {
                continue;
            }
            // Its design properties, as Update Links hands them to the components linked to it,
            // and its components' (to the parts a linked subassembly keeps of them).
            let document = scformat::read_document(&bytes).unwrap_or_default();
            let properties = document.get("metadata").and_then(serde_json::Value::as_object).cloned().unwrap_or_default();
            let target_abs = normalize(&self.absolute(&target));
            let mut files = Vec::new();
            find_designs(&self.root, &mut files)?;
            files.sort();
            for file in files {
                let Some(design) = vault_path(&self.root, &file) else { continue };
                if design == target || self.lock_of(&design)?.is_some() {
                    continue;
                }
                let Ok(info) = scformat::read_file(&file) else { continue };
                let dir = file.parent().unwrap_or(&self.root).to_path_buf();
                let stale: Vec<&scformat::Link> = info
                    .links
                    .iter()
                    .filter(|l| l.file_sha256.as_deref().is_some_and(|f| old.matches(f) && new.matching(f).is_some()))
                    .filter(|l| normalize(&dir.join(&l.path)) == target_abs)
                    .collect();
                if stale.is_empty() {
                    continue;
                }
                if info.signed_as_is() {
                    if !self.left_signed.contains(&design) {
                        self.left_signed.push(design);
                    }
                    continue;
                }
                let was_current = self.is_current(&design)?;
                let before = fs::read(&file)?;
                let edited = scformat::edit_document(&before, |doc| {
                    for link in &stale {
                        if let Some(digest) = fingerprint_now(link, &new) {
                            link.set_file_sha256(doc, digest);
                        }
                        link.inherit_metadata(doc, &properties);
                        link.follow_kept_properties(doc, &document);
                    }
                })
                .map_err(|e| Error::Corrupt(format!("{design}: {e}")))?;
                if edited == before {
                    continue;
                }
                let perms = fs::metadata(&file).ok().map(|m| m.permissions());
                write_atomic(&file, &edited, perms.as_ref())?;
                let version = if was_current {
                    let comment = format!("Link to {target} brought up to date ({why})");
                    Some(self.record_with(&design, &edited, &hash(&edited), &comment, true)?.number)
                } else {
                    None
                };
                updates.retain(|u| u.path != design);
                updates.push(LinkUpdate { path: design.clone(), version });
                queue.push((design, scformat::Fingerprints::of(&before)));
            }
        }
        Ok(updates)
    }

    /// Moves a file into `folder` ("" for the top level), keeping its name and history, and
    /// updating links like [`Vault::rename`].
    pub fn move_to_folder(&mut self, path: &str, folder: &str) -> Result<MoveReport> {
        self.move_to_folder_with(path, folder, Signed::Refuse)
    }

    /// [`Vault::move_to_folder`], doing `signed` to the signed designs whose links it updates.
    pub fn move_to_folder_with(&mut self, path: &str, folder: &str, signed: Signed) -> Result<MoveReport> {
        let name = path.rsplit_once('/').map_or(path, |(_, n)| n);
        let to = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
        if to == path {
            return Ok(MoveReport { to, ..MoveReport::default() });
        }
        self.rename_with(path, &to, signed)
    }

    /// The link paths to change when the design `from` moves to `to`: in designs linking to it,
    /// and in `from` itself (its relative links start from its folder).
    fn link_changes(&self, from: &str, to: &str) -> Result<Vec<LinkChange>> {
        let (from_abs, to_abs) = (self.absolute(from), self.absolute(to));
        let mut files = Vec::new();
        find_designs(&self.root, &mut files)?;
        let mut changes = Vec::new();
        for file in files {
            let Some(design) = vault_path(&self.root, &file) else { continue };
            let Ok(info) = scformat::read_file(&file) else { continue }; // not a readable design
            let is_moved = design == from;
            let dir = file.parent().unwrap_or(&self.root).to_path_buf();
            let new_dir = if is_moved { to_abs.parent().unwrap_or(&self.root).to_path_buf() } else { dir.clone() };
            let mut paths = Vec::new();
            // Its components' links, and the sources of the drawings it holds (SolidCraft 0.51).
            for link in info.links.iter().chain(info.drawing_sources()) {
                let stored = Path::new(&link.path);
                let target = normalize(&dir.join(stored));
                let points_at_moved = target == from_abs;
                if !points_at_moved && !is_moved {
                    continue;
                }
                let new_target = if points_at_moved { to_abs.clone() } else { target };
                let new_path = if stored.is_absolute() {
                    new_target.to_string_lossy().into_owned()
                } else {
                    relative_path(&new_dir, &new_target)
                };
                if new_path != link.path {
                    paths.push((link.clone(), new_path));
                }
            }
            if !paths.is_empty() {
                changes.push(LinkChange { design, paths });
            }
        }
        Ok(changes)
    }

    /// Writes new link paths into a design file (or new source paths into a drawing).
    fn rewrite_links(&self, path: &str, paths: &[(scformat::Link, String)]) -> Result<()> {
        let file = self.absolute(path);
        let bytes = fs::read(&file)?;
        let edited = scformat::edit_document(&bytes, |doc| {
            for (link, new_path) in paths {
                link.set_path(doc, new_path);
            }
        })
        .map_err(|e| Error::Corrupt(format!("{path}: {e}")))?;
        let perms = fs::metadata(&file).ok().map(|m| m.permissions());
        write_atomic(&file, &edited, perms.as_ref())
    }

    /// Whether a tracked file has exactly its latest version's content.
    fn is_current(&self, path: &str) -> Result<bool> {
        let Some(doc) = self.document_id(path)? else { return Ok(false) };
        let Some(latest) = self.latest(doc)? else { return Ok(false) };
        Ok(fs::read(self.absolute(path)).is_ok_and(|bytes| hash(&bytes) == latest.hash))
    }

    /// Creates a folder (and missing parents).
    pub fn create_folder(&self, folder: &str) -> Result<()> {
        check_path(folder)?;
        let dir = self.absolute(folder);
        if dir.exists() {
            return Err(Error::Exists(folder.to_owned()));
        }
        fs::create_dir_all(dir)?;
        Ok(())
    }

    /// Removes an empty folder.
    pub fn remove_folder(&self, folder: &str) -> Result<()> {
        check_path(folder)?;
        let dir = self.absolute(folder);
        if fs::read_dir(&dir)?.next().is_some() {
            return Err(Error::FolderNotEmpty(folder.to_owned()));
        }
        fs::remove_dir(dir)?;
        Ok(())
    }

    /// The reference images in the vault, sorted by path.
    pub fn images(&self) -> Result<Vec<OtherFile>> {
        let mut files = Vec::new();
        find_files(&self.root, &is_image, &mut files)?;
        let mut out: Vec<OtherFile> = files
            .into_iter()
            .filter_map(|file| {
                let meta = fs::metadata(&file).ok()?; // vanished during the scan
                Some(OtherFile { path: vault_path(&self.root, &file)?, size: meta.len(), modified: meta.modified().ok() })
            })
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// Every folder in the vault (also empty ones), as vault paths, sorted.
    pub fn folders(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let mut stack = vec![(self.root.clone(), String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || !entry.file_type()?.is_dir() {
                    continue;
                }
                let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
                stack.push((entry.path(), path.clone()));
                out.push(path);
            }
        }
        out.sort();
        Ok(out)
    }

    /// Attaches a missing document's history to the file now at `to` (moved outside the tool).
    pub fn relink(&mut self, missing: &str, to: &str) -> Result<()> {
        check_path(to)?;
        if self.document_id(missing)?.is_none() {
            return Err(Error::NotTracked(missing.to_owned()));
        }
        if self.absolute(missing).exists() {
            return Err(Error::Exists(missing.to_owned()));
        }
        if !self.absolute(to).is_file() {
            return Err(Error::Missing(to.to_owned()));
        }
        if self.document_id(to)?.is_some() {
            return Err(Error::Exists(to.to_owned()));
        }
        self.db.execute("UPDATE documents SET path = ?2 WHERE path = ?1", params![missing, to])?;
        Ok(())
    }

    fn read_working(&self, path: &str) -> Result<Vec<u8>> {
        fs::read(self.absolute(path)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::Missing(path.to_owned()),
            _ => e.into(),
        })
    }

    /// Records a new version. A released design with a new version is work in progress again,
    /// unless `keep_state` (a version that only records updated links).
    fn record(&mut self, path: &str, bytes: &[u8], hash: &str, comment: &str) -> Result<Version> {
        self.record_with(path, bytes, hash, comment, false)
    }

    fn record_with(&mut self, path: &str, bytes: &[u8], hash: &str, comment: &str, keep_state: bool) -> Result<Version> {
        self.store.put(hash, bytes)?;
        let info = scformat::read(Cursor::new(bytes)).ok();
        let thumbnail = match info.as_ref().and_then(|i| i.thumbnail_png.as_deref()) {
            Some(png) => {
                let h = store::hash(png);
                self.store.put(&h, png)?;
                Some(h)
            }
            None => None,
        };
        let metadata = info.as_ref().map(|i| &i.metadata);
        let materials = info.as_ref().map(|i| i.materials.clone()).unwrap_or_default();
        let properties: BTreeMap<String, String> = metadata
            .into_iter()
            .flat_map(|m| m.free_properties())
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let materials_json = (!materials.is_empty()).then(|| serde_json::to_string(&materials).ok()).flatten();
        let properties_json = (!properties.is_empty()).then(|| serde_json::to_string(&properties).ok()).flatten();
        let version = Version {
            number: 0,
            hash: hash.to_owned(),
            size: bytes.len() as u64,
            comment: comment.trim().to_owned(),
            author: self.author.clone().unwrap_or_else(author),
            created_at: now(),
            path: path.to_owned(),
            name: info.as_ref().and_then(|i| i.name.clone()),
            part_number: metadata.and_then(|m| m.part_number.clone()),
            revision: metadata.and_then(|m| m.revision.clone()),
            description: metadata.and_then(|m| m.description.clone()),
            project: metadata.and_then(|m| m.project.clone()),
            design_author: metadata.and_then(|m| m.author.clone()),
            organization: metadata.and_then(|m| m.organization.clone()),
            license: metadata.and_then(|m| m.license.clone()),
            materials,
            properties,
            format: info.as_ref().and_then(|i| i.format.clone()),
            thumbnail,
        };

        let tx = self.db.transaction()?;
        let doc: i64 = match tx.query_row("SELECT id FROM documents WHERE path = ?1", [path], |r| r.get(0)).optional()? {
            Some(id) => id,
            None => {
                tx.execute("INSERT INTO documents (path, created_at) VALUES (?1, ?2)", params![path, version.created_at])?;
                tx.last_insert_rowid()
            }
        };
        let number: u32 =
            tx.query_row("SELECT COALESCE(MAX(number), 0) + 1 FROM versions WHERE document_id = ?1", [doc], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO versions (document_id, number, hash, size, comment, author, created_at, path,
                                   name, part_number, revision, format, thumbnail,
                                   description, project, design_author, organization, license, materials, properties)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                doc,
                number,
                version.hash,
                version.size as i64,
                version.comment,
                version.author,
                version.created_at,
                version.path,
                version.name,
                version.part_number,
                version.revision,
                version.format,
                version.thumbnail,
                version.description,
                version.project,
                version.design_author,
                version.organization,
                version.license,
                materials_json,
                properties_json,
            ],
        )?;
        if !keep_state {
            tx.execute("UPDATE documents SET state = 'wip' WHERE id = ?1 AND state = 'released'", [doc])?;
        }
        tx.commit()?;
        Ok(Version { number, ..version })
    }

    fn document_id(&self, path: &str) -> Result<Option<i64>> {
        Ok(self.db.query_row("SELECT id FROM documents WHERE path = ?1", [path], |r| r.get(0)).optional()?)
    }

    fn latest(&self, doc: i64) -> Result<Option<Version>> {
        let sql = format!("{VERSION_SELECT} WHERE document_id = ?1 ORDER BY number DESC LIMIT 1");
        Ok(self.db.query_row(&sql, [doc], version_from_row).optional()?)
    }

    fn version(&self, doc: i64, number: u32) -> Result<Option<Version>> {
        let sql = format!("{VERSION_SELECT} WHERE document_id = ?1 AND number = ?2");
        Ok(self.db.query_row(&sql, params![doc, number], version_from_row).optional()?)
    }

    /// Every document's state and newest release, by path.
    fn all_lifecycles(&self) -> Result<HashMap<String, (State, Option<Release>)>> {
        let mut stmt = self.db.prepare(
            "SELECT d.path, d.state, r.revision, r.version, r.released_at, r.note, d.id
             FROM documents d LEFT JOIN releases r
               ON r.id = (SELECT MAX(id) FROM releases WHERE document_id = d.id)
             WHERE d.deleted_at IS NULL",
        )?;
        let mut files = self.release_files_of(None)?;
        let rows = stmt.query_map([], |r| {
            let release = match r.get::<_, Option<String>>(2)? {
                Some(revision) => Some(Release { revision, version: r.get(3)?, released_at: r.get(4)?, note: r.get(5)?, files: Vec::new() }),
                None => None,
            };
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(6)?, State::parse(&r.get::<_, String>(1)?), release))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (path, doc, state, mut release) = row?;
            if let Some(release) = &mut release {
                release.files = files.remove(&(doc, release.version)).unwrap_or_default();
            }
            out.insert(path, (state, release));
        }
        Ok(out)
    }

    /// Every document's latest version, by the document's current path.
    fn all_latest(&self) -> Result<HashMap<String, Version>> {
        let mut stmt = self.db.prepare(
            "SELECT d.path, v.number, v.hash, v.size, v.comment, v.author, v.created_at, v.path,
                    v.name, v.part_number, v.revision, v.format, v.thumbnail,
                    v.description, v.project, v.design_author, v.organization, v.license, v.materials, v.properties
             FROM documents d JOIN versions v ON v.document_id = d.id
             WHERE v.number = (SELECT MAX(number) FROM versions WHERE document_id = d.id) AND d.deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, version_from_row_at(r, 1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

const VERSION_SELECT: &str = "SELECT number, hash, size, comment, author, created_at, path,
                                     name, part_number, revision, format, thumbnail,
                                     description, project, design_author, organization, license, materials, properties
                              FROM versions";

fn version_from_row(r: &rusqlite::Row) -> rusqlite::Result<Version> {
    version_from_row_at(r, 0)
}

fn version_from_row_at(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Version> {
    let materials = r
        .get::<_, Option<String>>(i + 17)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let properties = r
        .get::<_, Option<String>>(i + 18)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(Version {
        number: r.get(i)?,
        hash: r.get(i + 1)?,
        size: r.get::<_, i64>(i + 2)? as u64,
        comment: r.get(i + 3)?,
        author: r.get(i + 4)?,
        created_at: r.get(i + 5)?,
        path: r.get(i + 6)?,
        name: r.get(i + 7)?,
        part_number: r.get(i + 8)?,
        revision: r.get(i + 9)?,
        format: r.get(i + 10)?,
        thumbnail: r.get(i + 11)?,
        description: r.get(i + 12)?,
        project: r.get(i + 13)?,
        design_author: r.get(i + 14)?,
        organization: r.get(i + 15)?,
        license: r.get(i + 16)?,
        materials,
        properties,
    })
}

fn migrate(db: &Connection) -> Result<()> {
    let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(Error::NewerSchema(version));
    }
    if version < 1 {
        db.execute_batch(
            "BEGIN;
             CREATE TABLE documents (
                 id         INTEGER PRIMARY KEY,
                 path       TEXT NOT NULL UNIQUE,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE versions (
                 id          INTEGER PRIMARY KEY,
                 document_id INTEGER NOT NULL REFERENCES documents(id),
                 number      INTEGER NOT NULL,
                 hash        TEXT NOT NULL,
                 size        INTEGER NOT NULL,
                 comment     TEXT NOT NULL,
                 author      TEXT NOT NULL,
                 created_at  INTEGER NOT NULL,
                 path        TEXT NOT NULL,
                 name        TEXT,
                 part_number TEXT,
                 revision    TEXT,
                 format      TEXT,
                 thumbnail   TEXT,
                 UNIQUE (document_id, number)
             );
             -- Hashes of working files, valid while their size and modification time match.
             CREATE TABLE stat_cache (
                 path     TEXT PRIMARY KEY,
                 size     INTEGER NOT NULL,
                 mtime_ns INTEGER NOT NULL,
                 hash     TEXT NOT NULL
             );
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        db.execute_batch(
            "BEGIN;
             ALTER TABLE documents ADD COLUMN state TEXT NOT NULL DEFAULT 'wip';
             CREATE TABLE releases (
                 id          INTEGER PRIMARY KEY,
                 document_id INTEGER NOT NULL REFERENCES documents(id),
                 version     INTEGER NOT NULL,
                 revision    TEXT NOT NULL,
                 released_at INTEGER NOT NULL,
                 note        TEXT NOT NULL
             );
             CREATE TABLE settings (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        // Check-outs (on a server's vaults): by document, so a lock follows a move.
        db.execute_batch(
            "BEGIN;
             CREATE TABLE locks (
                 document_id INTEGER PRIMARY KEY REFERENCES documents(id),
                 user        TEXT NOT NULL,
                 since       INTEGER NOT NULL
             );
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        // Deleted designs, kept for a while (`trash`): their path becomes `/deleted/<id>`
        // (never a vault path), so the name is free again.
        db.execute_batch(
            "BEGIN;
             ALTER TABLE documents ADD COLUMN deleted_at INTEGER;
             ALTER TABLE documents ADD COLUMN deleted_by TEXT;
             ALTER TABLE documents ADD COLUMN deleted_from TEXT;
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        // Production files (STEP, STL, 3MF…) made from a release, kept as objects.
        db.execute_batch(
            "BEGIN;
             CREATE TABLE release_files (
                 document_id INTEGER NOT NULL REFERENCES documents(id),
                 version     INTEGER NOT NULL,
                 name        TEXT NOT NULL,
                 hash        TEXT NOT NULL,
                 size        INTEGER NOT NULL,
                 created_at  INTEGER NOT NULL,
                 PRIMARY KEY (document_id, version, name)
             );
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        // Additional design properties and assigned materials, indexed for search (also on servers).
        db.execute_batch(
            "BEGIN;
             ALTER TABLE versions ADD COLUMN description TEXT;
             ALTER TABLE versions ADD COLUMN project TEXT;
             ALTER TABLE versions ADD COLUMN design_author TEXT;
             ALTER TABLE versions ADD COLUMN organization TEXT;
             ALTER TABLE versions ADD COLUMN license TEXT;
             ALTER TABLE versions ADD COLUMN materials TEXT;
             ALTER TABLE versions ADD COLUMN properties TEXT;
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    Ok(())
}

/// The file's hash, from the cache when its size and modification time are unchanged.
/// `None` when the file vanished.
fn cached_hash(db: &Connection, path: &str, file: &Path, meta: &fs::Metadata) -> Result<Option<String>> {
    let size = meta.len() as i64;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64);
    let cached: Option<String> = db
        .query_row(
            "SELECT hash FROM stat_cache WHERE path = ?1 AND size = ?2 AND mtime_ns = ?3",
            params![path, size, mtime],
            |r| r.get(0),
        )
        .optional()?;
    if cached.is_some() {
        return Ok(cached);
    }
    // Stat was taken before reading: if the file changes after this read, its new modification
    // time no longer matches the cached one and it is hashed again.
    let bytes = match fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let h = hash(&bytes);
    db.execute(
        "INSERT OR REPLACE INTO stat_cache (path, size, mtime_ns, hash) VALUES (?1, ?2, ?3, ?4)",
        params![path, size, mtime, h],
    )?;
    Ok(Some(h))
}

/// A vault path must be `name` or `folder/…/name`: no empty, `.`, `..` or hidden (`.pdm`)
/// components, no backslashes.
pub(crate) fn check_path(path: &str) -> Result<()> {
    let ok = !path.is_empty()
        && !path.contains('\\')
        && path.split('/').all(|c| !c.is_empty() && !c.starts_with('.'));
    if ok { Ok(()) } else { Err(Error::InvalidPath(path.to_owned())) }
}

/// The extension SolidCraft gives new designs (since 0.25).
pub const DESIGN_EXT: &str = "sc";
/// Every extension a design may have, as SolidCraft opens them: `.sc`, then `.solidcraft` (up to
/// 0.24) and `.solvecraft` (before the rename). SolidCraft saves a design under its own name, so
/// all three stay in use.
pub const DESIGN_EXTS: [&str; 3] = [DESIGN_EXT, "solidcraft", "solvecraft"];

/// The extension of a SolidCraft drawing on its own: since SolidCraft 0.51 a drawing template
/// (`drawing.template.save`); the drawings themselves live in the designs they belong to.
pub const DRAWING_EXT: &str = "scdwg";

/// Whether `path` names a SolidCraft file the vault keeps versions of: a design (`.sc`,
/// `.solidcraft` or `.solvecraft`) or a drawing template (`.scdwg`), any case. Templates are
/// kept, moved, released and shared like designs; [`is_drawing`] tells them apart.
pub fn is_design(path: &Path) -> bool {
    is_model(path) || is_drawing(path)
}

/// Whether `path` names a design proper (not a drawing).
fn is_model(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| DESIGN_EXTS.iter().any(|d| e.eq_ignore_ascii_case(d)))
}

/// Whether `path` names a SolidCraft drawing file (`.scdwg`, any case): a drawing template.
pub fn is_drawing(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(DRAWING_EXT))
}

/// A new design's file name: as given when it has a design extension (`.solidcraft` to suit an
/// older SolidCraft, say), else with `.sc`, as SolidCraft names new designs.
pub fn new_design_name(name: &str) -> String {
    if is_model(Path::new(name)) { name.to_owned() } else { format!("{name}.{DESIGN_EXT}") }
}

/// A design's file name without its extension (`pi4-case` for `pi4-case.sc`); other names
/// (drawings among them, so a drawing never reads as the design it draws) as they are.
pub fn design_stem(file_name: &str) -> &str {
    match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && DESIGN_EXTS.iter().any(|d| ext.eq_ignore_ascii_case(d)) => stem,
        _ => file_name,
    }
}

/// Whether `path` names a reference image (PNG, JPEG or WebP; any letter case).
pub fn is_image(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
}

/// Every design file below `dir`, skipping hidden files and folders (including `.pdm`).
pub fn find_designs(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    find_files(dir, &is_design, out)
}

/// Every reference image below `dir`, skipping hidden files and folders.
pub fn find_images(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    find_files(dir, &is_image, out)
}

fn find_files(dir: &Path, wanted: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            find_files(&path, wanted, out)?;
        } else if wanted(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// The files a design's saves also write beside it (`part.sc` → `part.stl`, `part.3mf`,
/// `part.step`; SolidCraft 0.62's Also save as), each with its extension, that are there now. The
/// vault doesn't track them: they are made again on every save.
fn also_exported(design: &Path) -> Vec<(PathBuf, &'static str)> {
    let Ok(info) = scformat::read_file(design) else { return Vec::new() };
    let (Some(dir), Some(stem)) = (design.parent(), design.file_stem()) else { return Vec::new() };
    info.metadata
        .also_export()
        .into_iter()
        .map(|ext| {
            let mut name = stem.to_os_string();
            name.push(".");
            name.push(ext);
            (dir.join(name), ext)
        })
        .filter(|(file, _)| file.is_file())
        .collect()
}

/// Moves a design's Also save as files ([`also_exported`]) along with it, to `design`'s new name.
/// One whose new name is taken stays where it is; failing to move one never fails the move.
fn move_exports(exports: &[(PathBuf, &'static str)], design: &Path) {
    let (Some(dir), Some(stem)) = (design.parent(), design.file_stem()) else { return };
    for (file, ext) in exports {
        let mut name = stem.to_os_string();
        name.push(".");
        name.push(ext);
        let to = dir.join(name);
        if !to.exists() {
            let _ = fs::rename(file, &to);
        }
    }
}

/// The fingerprint `link` takes for its file as it is now: in the form it recorded the file in.
fn fingerprint_now<'a>(link: &scformat::Link, now: &'a scformat::Fingerprints) -> Option<&'a str> {
    now.matching(link.file_sha256.as_deref()?)
}

/// What a move did to links (see [`Vault::rename`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoveReport {
    /// Where the file is now.
    pub to: String,
    /// Designs whose links were updated, with the version that records it (none when the design
    /// had changes not checked in yet: the edit is part of those now).
    pub updated: Vec<LinkUpdate>,
    /// Designs whose links could not be updated, and why.
    pub failed: Vec<(String, String)>,
    /// Signed designs whose link fingerprints were left as they were ([`Vault::take_left_signed`]).
    pub left_signed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkUpdate {
    pub path: String,
    pub version: Option<u32>,
}

/// New link paths for one design (or drawing source paths), each with the link it replaces.
struct LinkChange {
    design: String,
    paths: Vec<(scformat::Link, String)>,
}

/// `target` relative to the folder `dir`, `/` separated, as SolidCraft stores links.
fn relative_path(dir: &Path, target: &Path) -> String {
    let dir: Vec<_> = dir.components().collect();
    let target: Vec<_> = target.components().collect();
    let common = dir.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let ups = std::iter::repeat_n("..".to_owned(), dir.len() - common);
    let downs = target[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned());
    ups.chain(downs).collect::<Vec<_>>().join("/")
}

/// A file in the vault that is shown but not versioned (a reference image).
#[derive(Clone, Debug, PartialEq)]
pub struct OtherFile {
    pub path: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Folders below the vault root that contain designs (for a folder tree), sorted.
pub fn design_folders(entries: &[Entry]) -> Vec<String> {
    let mut set = HashSet::new();
    for e in entries {
        let mut p = e.path.as_str();
        while let Some(i) = p.rfind('/') {
            p = &p[..i];
            if !set.insert(p.to_owned()) {
                break;
            }
        }
    }
    let mut v: Vec<_> = set.into_iter().collect();
    v.sort();
    v
}

/// The absolute path without symlinks; on Windows without the `\\?\` prefix where possible,
/// which some programs do not accept.
fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    dunce::canonicalize(path)
}

/// The vault path (`/` separated) of an absolute path below `root`.
fn vault_path(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn author() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "unknown".into())
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
