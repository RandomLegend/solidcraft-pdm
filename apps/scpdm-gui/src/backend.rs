//! What the window works on: a local vault, or a workspace of a server vault. The operations the
//! window uses, for both; a workspace's go to the server.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use protocol::Action;
use remote::{RemoteStatus, Workspace};
use vault::{Lifecycle, MoveReport, Release, Vault, Version};

pub enum Backend {
    Local(Box<Vault>),
    /// Shared with the background scan.
    Remote(Arc<Mutex<Workspace>>),
}

/// An error, as text for the status line.
pub type Result<T> = std::result::Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Backend {
    /// The local vault or workspace containing `dir`.
    pub fn open(dir: &Path) -> std::result::Result<Backend, OpenError> {
        if let Ok(ws) = Workspace::discover(dir) {
            return Ok(Backend::Remote(Arc::new(Mutex::new(ws))));
        }
        match Vault::discover(dir) {
            Ok(v) => Ok(Backend::Local(Box::new(v))),
            Err(vault::Error::NotAVault(_)) => Err(OpenError::NotAVault),
            Err(e) => Err(OpenError::Other(e.to_string())),
        }
    }

    pub fn is_remote(&self) -> bool {
        matches!(self, Backend::Remote(_))
    }

    pub fn workspace(&self) -> Option<MutexGuard<'_, Workspace>> {
        match self {
            Backend::Remote(ws) => Some(ws.lock().unwrap_or_else(|e| e.into_inner())),
            Backend::Local(_) => None,
        }
    }

    pub fn shared_workspace(&self) -> Option<Arc<Mutex<Workspace>>> {
        match self {
            Backend::Remote(ws) => Some(ws.clone()),
            Backend::Local(_) => None,
        }
    }

    pub fn local(&mut self) -> Option<&mut Vault> {
        match self {
            Backend::Local(v) => Some(&mut **v),
            Backend::Remote(_) => None,
        }
    }

    pub fn root(&self) -> PathBuf {
        match self {
            Backend::Local(v) => v.root().to_path_buf(),
            Backend::Remote(_) => self.workspace().map(|w| w.root().to_path_buf()).unwrap_or_default(),
        }
    }

    pub fn absolute(&self, path: &str) -> PathBuf {
        self.root().join(path)
    }

    /// "Workshop on server.lan" for a workspace; the folder's name for a vault.
    pub fn title(&self) -> String {
        let root = self.root();
        let folder = root.file_name().map_or(root.display().to_string(), |n| n.to_string_lossy().into_owned());
        match self.workspace() {
            Some(ws) => format!("{} on {}", ws.vault(), host(ws.client().url())),
            None => folder,
        }
    }

    pub fn history(&self, path: &str) -> Result<Vec<Version>> {
        match self {
            Backend::Local(v) => v.history(path).map_err(text),
            Backend::Remote(_) => {
                let ws = self.workspace().expect("remote");
                Ok(ws.history(path).map_err(text)?.into_iter().map(version).collect())
            }
        }
    }

    pub fn version_bytes(&self, v: &Version) -> Result<Vec<u8>> {
        match self {
            Backend::Local(vault) => vault.version_bytes(v).map_err(text),
            Backend::Remote(_) => self.workspace().expect("remote").object(&v.hash).map_err(text),
        }
    }

    pub fn thumbnail(&self, v: &Version) -> Option<Vec<u8>> {
        let hash = v.thumbnail.as_ref()?;
        match self {
            Backend::Local(vault) => vault.thumbnail(v).ok().flatten(),
            Backend::Remote(_) => self.workspace()?.object(hash).ok(),
        }
    }

    /// The design's lifecycle, and the revision to propose for its next release.
    pub fn lifecycle(&self, path: &str, entry: Option<&vault::Entry>) -> Option<(Lifecycle, String)> {
        match self {
            Backend::Local(v) => v.lifecycle(path).ok().zip(v.suggested_revision(path).ok()),
            Backend::Remote(_) => {
                // The server's state and newest release, from the last scan.
                let entry = entry?;
                let lifecycle = Lifecycle { state: entry.state?, releases: entry.release.clone().into_iter().collect() };
                let last = lifecycle.releases.first().map(|r| r.revision.clone());
                let suggested = match &last {
                    Some(r) => vault::next_revision(vault::RevisionScheme::Letters, Some(r)),
                    None => entry.latest.as_ref().and_then(|v| v.revision.clone()).filter(|r| !r.trim().is_empty()).unwrap_or_else(|| "A".into()),
                };
                Some((lifecycle, suggested))
            }
        }
    }

    pub fn restore(&mut self, path: &str, number: u32) -> Result<Version> {
        match self {
            Backend::Local(v) => v.restore(path, number).map_err(text),
            Backend::Remote(ws) => Ok(version(lock(ws).restore(path, number).map_err(text)?)),
        }
    }

    /// Moves or renames; `signed`: what to do to designs signed in SolidCraft whose links it
    /// updates (see `vault::Signed`).
    pub fn rename(&mut self, from: &str, to: &str, signed: vault::Signed) -> Result<MoveReport> {
        match self {
            Backend::Local(v) => v.rename_with(from, to, signed).map_err(text),
            Backend::Remote(ws) => {
                let done = lock(ws).move_file_with(from, to, protocol_signed(signed)).map_err(text)?;
                Ok(MoveReport {
                    to: to.to_owned(),
                    updated: done.updated.into_iter().map(|path| vault::LinkUpdate { path, version: None }).collect(),
                    failed: Vec::new(),
                    left_signed: done.left_signed,
                })
            }
        }
    }

    pub fn move_to_folder(&mut self, path: &str, folder: &str, signed: vault::Signed) -> Result<MoveReport> {
        let name = path.rsplit_once('/').map_or(path, |(_, n)| n);
        let to = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
        if to == path {
            return Ok(MoveReport { to, ..MoveReport::default() });
        }
        self.rename(path, &to, signed)
    }

    /// Deletes a design: in a vault into its recently deleted (kept 30 days), on a server for
    /// everyone (the server keeps it for an administrator to restore).
    pub fn delete(&mut self, path: &str) -> Result<()> {
        match self {
            Backend::Local(v) => v.delete(path, None).map_err(text),
            Backend::Remote(ws) => lock(ws).delete(path).map_err(text),
        }
    }

    pub fn create_folder(&mut self, folder: &str) -> Result<()> {
        match self {
            Backend::Local(v) => v.create_folder(folder).map_err(text),
            Backend::Remote(ws) => lock(ws).act(Action::CreateFolder { path: folder.to_owned() }).map(drop).map_err(text),
        }
    }

    pub fn remove_folder(&mut self, folder: &str) -> Result<()> {
        match self {
            Backend::Local(v) => v.remove_folder(folder).map_err(text),
            Backend::Remote(ws) => lock(ws).act(Action::DeleteFolder { path: folder.to_owned() }).map(drop).map_err(text),
        }
    }

    /// A new design as v1 (in a workspace: written there and added to the server).
    pub fn add_new(&mut self, path: &str, bytes: &[u8], comment: &str) -> Result<Version> {
        match self {
            Backend::Local(v) => v.add_new(path, bytes, comment).map_err(text),
            Backend::Remote(ws) => {
                let mut ws = lock(ws);
                let file = ws.absolute(path);
                if file.exists() {
                    return Err(format!("{path} exists already"));
                }
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir).map_err(text)?;
                }
                std::fs::write(&file, bytes).map_err(text)?;
                Ok(version(ws.add(path, comment).map_err(text)?))
            }
        }
    }

    /// Releases; with the signed assemblies whose links it left as they were.
    pub fn release_as(&mut self, path: &str, revision: &str, note: &str, signed: vault::Signed) -> Result<(Release, Vec<String>)> {
        match self {
            Backend::Local(v) => {
                v.take_left_signed();
                let release = v.release_with(path, revision, note, signed).map_err(text)?;
                Ok((release, v.take_left_signed()))
            }
            Backend::Remote(ws) => {
                let action = Action::Release { path: path.to_owned(), revision: revision.to_owned(), note: note.to_owned(), signed: protocol_signed(signed) };
                let done = lock(ws).act_on_design(path, action).map_err(text)?;
                Ok((release(done.release.ok_or("the server recorded no release")?), done.left_signed))
            }
        }
    }

    /// Stores production files with the release that is `version` of `path`.
    pub fn add_release_files(&mut self, path: &str, version: u32, files: &[(String, Vec<u8>)]) -> Result<()> {
        match self {
            Backend::Local(v) => {
                for (name, bytes) in files {
                    v.add_release_file(path, version, name, bytes).map_err(text)?;
                }
                Ok(())
            }
            Backend::Remote(ws) => lock(ws).add_release_files(path, version, files).map(drop).map_err(text),
        }
    }

    pub fn release_file_bytes(&self, file: &vault::ReleaseFile) -> Result<Vec<u8>> {
        match self {
            Backend::Local(v) => v.release_file_bytes(file).map_err(text),
            Backend::Remote(_) => self.workspace().expect("remote").object(&file.hash).map_err(text),
        }
    }

    pub fn revise(&mut self, path: &str) -> Result<()> {
        match self {
            Backend::Local(v) => v.revise(path).map_err(text),
            Backend::Remote(ws) => lock(ws).act(Action::Revise { path: path.to_owned() }).map(drop).map_err(text),
        }
    }

    pub fn set_obsolete(&mut self, path: &str, obsolete: bool) -> Result<()> {
        match self {
            Backend::Local(v) => v.set_obsolete(path, obsolete).map_err(text),
            Backend::Remote(ws) => lock(ws).act(Action::Obsolete { path: path.to_owned(), obsolete }).map(drop).map_err(text),
        }
    }

    /// Writes design properties; `check_in`: with this comment as a new version (on a server
    /// always: the server's copy is the one that changes). The version number, if one was made,
    /// and the signed assemblies whose links it left as they were.
    pub fn save_properties(
        &mut self,
        path: &str,
        name: &str,
        properties: &[(&str, Option<&str>)],
        check_in: Option<&str>,
        signed: vault::Signed,
    ) -> Result<(Option<u32>, Vec<String>)> {
        match self {
            Backend::Local(v) => {
                v.take_left_signed();
                v.edit_properties_with(path, Some(name), properties, signed).map_err(text)?;
                let left_signed = v.take_left_signed();
                let Some(comment) = check_in else { return Ok((None, left_signed)) };
                match v.check_in(path, comment) {
                    Ok(version) => Ok((Some(version.number), left_signed)),
                    Err(vault::Error::Unchanged(_)) => Ok((None, left_signed)),
                    Err(e) => Err(e.to_string()),
                }
            }
            Backend::Remote(ws) => {
                let action = Action::Properties {
                    path: path.to_owned(),
                    name: Some(name.to_owned()),
                    properties: properties.iter().map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned))).collect(),
                    comment: check_in.unwrap_or("Edited properties").to_owned(),
                    signed: protocol_signed(signed),
                };
                let done = lock(ws).act_on_design(path, action).map_err(text)?;
                Ok((done.version.map(|v| v.number), done.left_signed))
            }
        }
    }
}

pub enum OpenError {
    NotAVault,
    Other(String),
}

fn protocol_signed(signed: vault::Signed) -> protocol::Signed {
    match signed {
        vault::Signed::Refuse => protocol::Signed::Refuse,
        vault::Signed::Keep => protocol::Signed::Keep,
        vault::Signed::Unsign => protocol::Signed::Unsign,
    }
}

fn lock(ws: &Arc<Mutex<Workspace>>) -> MutexGuard<'_, Workspace> {
    ws.lock().unwrap_or_else(|e| e.into_inner())
}

fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).trim_end_matches('/').to_owned()
}

/// A server's version, as the vault's.
pub fn version(v: protocol::VersionInfo) -> Version {
    Version {
        number: v.number,
        hash: v.hash,
        size: v.size,
        comment: v.comment,
        author: v.author,
        created_at: v.created_at,
        path: v.path,
        name: v.name,
        part_number: v.part_number,
        revision: v.revision,
        description: v.description,
        project: v.project,
        design_author: v.design_author,
        organization: v.organization,
        license: v.license,
        materials: v.materials,
        properties: v.properties,
        format: v.format,
        thumbnail: v.thumbnail,
    }
}

pub fn state(s: protocol::State) -> vault::State {
    match s {
        protocol::State::Wip => vault::State::Wip,
        protocol::State::Released => vault::State::Released,
        protocol::State::Obsolete => vault::State::Obsolete,
    }
}

pub fn release(r: protocol::ReleaseInfo) -> Release {
    let files = r.files.into_iter().map(|f| vault::ReleaseFile { name: f.name, hash: f.hash, size: f.size }).collect();
    Release { revision: r.revision, version: r.version, released_at: r.released_at, note: r.note, files }
}

/// How a workspace design shows in the window: the vault status the filters use.
pub fn vault_status(s: &RemoteStatus) -> vault::Status {
    match s {
        RemoteStatus::UpToDate | RemoteStatus::NewerOnServer | RemoteStatus::CheckedOut { modified: false } | RemoteStatus::CheckedOutByOther(_) => {
            vault::Status::Current
        }
        RemoteStatus::CheckedOut { modified: true } | RemoteStatus::ChangedWithoutCheckout | RemoteStatus::Changed | RemoteStatus::Conflict => {
            vault::Status::Modified
        }
        RemoteStatus::LocalOnly => vault::Status::Untracked,
        RemoteStatus::NotDownloaded | RemoteStatus::RemovedOnServer => vault::Status::Missing,
    }
}
