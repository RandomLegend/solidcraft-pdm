//! Two people, Anna and Ben, working on one server vault from workspaces of their own.

use std::fs;
use std::path::Path;

use protocol::{Action, ErrorCode};
use remote::{Client, RemoteStatus, Workspace};
use scpdm_server::Server;

struct Team {
    _dirs: Vec<tempfile::TempDir>,
    url: String,
    anna: Workspace,
    ben: Workspace,
}

fn design(part_number: &str, features: usize) -> String {
    let features = vec![r#"{"id": 1, "type": "sketch"}"#; features].join(",");
    format!(r#"{{"format": "solidcraft/29", "name": "part", "units": "mm", "metadata": {{"part_number": "{part_number}"}}, "features": [{features}]}}"#)
}

fn assembly(lid: &str) -> String {
    format!(
        r#"{{"format": "solidcraft/29", "name": "box", "components": [{{"id": 2, "name": "Lid", "parent": 0}}],
            "links": {{"2": {{"path": "{lid}", "feature": 1}}}}}}"#
    )
}

fn login(url: &str, user: &str, password: &str) -> Client {
    let mut client = Client::new(url, None);
    client.login(user, password).unwrap();
    client
}

fn workspace(url: &str, user: &str, password: &str) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(dir.path(), login(url, user, password), user, "workshop").unwrap();
    (dir, ws)
}

/// A server with a vault, Anna and Ben (both may change it), and a lid and a box (linking the
/// lid) added by Anna.
fn team() -> Team {
    let data = tempfile::tempdir().unwrap();
    let server = Server::open(data.path(), "Test").unwrap();
    server.add_vault("workshop").unwrap();
    for (user, admin) in [("anna", false), ("ben", false), ("root", true), ("reader", false)] {
        server.accounts.add_user(user, &format!("{user}-password"), admin).unwrap();
    }
    server.accounts.grant("anna", "workshop", protocol::Access::Write).unwrap();
    server.accounts.grant("ben", "workshop", protocol::Access::Write).unwrap();
    server.accounts.grant("reader", "workshop", protocol::Access::Read).unwrap();
    let url = scpdm_server::spawn_for_tests(server);

    let (a, mut anna) = workspace(&url, "anna", "anna-password");
    let (b, ben) = workspace(&url, "ben", "ben-password");
    write(&anna, "parts/lid.solidcraft", &design("LID-1", 1));
    write(&anna, "asm/box.solidcraft", &assembly("../parts/lid.solidcraft"));
    anna.add("parts/lid.solidcraft", "First lid").unwrap();
    anna.add("asm/box.solidcraft", "The box").unwrap();
    Team { _dirs: vec![data, a, b], url, anna, ben }
}

/// Writes a file in a workspace like SolidCraft does: a new file renamed over the old one.
/// That works on a read-only file on Unix; on Windows someone would first have to clear the
/// read-only flag (which is the hint that it is not checked out), as done here.
fn write(ws: &Workspace, path: &str, text: &str) {
    let file = ws.absolute(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    #[cfg(windows)]
    if let Ok(meta) = fs::metadata(&file) {
        let mut perms = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&file, perms).unwrap();
    }
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, text).unwrap();
    fs::rename(&tmp, &file).unwrap();
}

fn status(ws: &mut Workspace, path: &str) -> RemoteStatus {
    ws.status().unwrap().designs.into_iter().find(|e| e.path == path).map(|e| e.status).unwrap_or(RemoteStatus::LocalOnly)
}

fn readonly(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

const LID: &str = "parts/lid.solidcraft";
const BOX: &str = "asm/box.solidcraft";

#[test]
fn logins_and_access() {
    let t = team();
    let mut client = Client::new(&t.url, None);
    let err = client.login("anna", "wrong").unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::Unauthorized));
    assert_eq!(client.info().unwrap().protocol, protocol::PROTOCOL_VERSION);
    let anna = login(&t.url, "anna", "anna-password");
    assert_eq!(anna.vaults().unwrap()[0].name, "workshop");
    assert!(Client::new(&t.url, Some("forged".into())).vaults().unwrap_err().needs_login());

    let reader = login(&t.url, "reader", "reader-password");
    assert_eq!(reader.tree("workshop", None).unwrap().designs.len(), 2, "a reader sees the vault");
    let err = reader.act("workshop", &Action::Checkout { path: LID.into() }).unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::Forbidden), "but changes nothing");
}

#[test]
fn get_check_out_change_check_in() {
    let mut t = team();
    assert_eq!(status(&mut t.ben, LID), RemoteStatus::NotDownloaded);
    t.ben.get(LID).unwrap();
    assert_eq!(status(&mut t.ben, LID), RemoteStatus::UpToDate);
    assert!(readonly(&t.ben.absolute(LID)), "not checked out: read-only");

    t.ben.checkout(LID).unwrap();
    assert!(!readonly(&t.ben.absolute(LID)));
    let err = t.anna.checkout(LID).unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::Locked));
    assert!(err.to_string().contains("ben"), "{err}");
    assert_eq!(status(&mut t.anna, LID), RemoteStatus::CheckedOutByOther("ben".into()));

    write(&t.ben, LID, &design("LID-2", 2));
    assert_eq!(status(&mut t.ben, LID), RemoteStatus::CheckedOut { modified: true });
    let v2 = t.ben.checkin(LID, "Deeper", false).unwrap();
    assert_eq!((v2.number, v2.author.as_str()), (2, "ben"), "recorded as ben's");
    assert!(readonly(&t.ben.absolute(LID)));

    assert_eq!(status(&mut t.anna, LID), RemoteStatus::NewerOnServer);
    t.anna.get(LID).unwrap();
    assert_eq!(fs::read_to_string(t.anna.absolute(LID)).unwrap(), design("LID-2", 2));
    assert_eq!(status(&mut t.anna, LID), RemoteStatus::UpToDate);
}

#[test]
fn changes_without_check_out_are_caught_and_never_overwritten() {
    let mut t = team();
    write(&t.anna, LID, &design("LID-X", 3));
    assert_eq!(status(&mut t.anna, LID), RemoteStatus::ChangedWithoutCheckout);
    let err = t.anna.checkin(LID, "sneaky", false).unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::NotCheckedOut));

    // Ben changes it meanwhile: Anna's copy is now in conflict, and stays as she made it.
    t.ben.get(LID).unwrap();
    t.ben.checkout(LID).unwrap();
    write(&t.ben, LID, &design("LID-B", 2));
    t.ben.checkin(LID, "Ben's", false).unwrap();
    assert_eq!(status(&mut t.anna, LID), RemoteStatus::Conflict);
    assert!(t.anna.get(LID).is_err(), "a local change is never overwritten");
    assert_eq!(fs::read_to_string(t.anna.absolute(LID)).unwrap(), design("LID-X", 3));

    // Checking out and in on the old version is refused as stale.
    t.anna.checkout(LID).unwrap();
    let err = t.anna.checkin(LID, "mine", false).unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::Stale));
    // Undoing with discard takes her back to what she had fetched; then she can get the latest.
    t.anna.undo_checkout(LID, true).unwrap();
    t.anna.get(LID).unwrap();
    assert_eq!(fs::read_to_string(t.anna.absolute(LID)).unwrap(), design("LID-B", 2));
}

#[test]
fn moves_update_links_and_other_workspaces_follow() {
    let mut t = team();
    t.ben.get(LID).unwrap();
    t.ben.get(BOX).unwrap();

    // Refused while the box (whose link would change) is checked out.
    t.ben.checkout(BOX).unwrap();
    let err = t.anna.move_file(LID, "parts/cover.solidcraft").unwrap_err();
    assert_eq!(err.code(), Some(ErrorCode::Locked), "{err}");
    t.ben.undo_checkout(BOX, false).unwrap();

    let updated = t.anna.move_file(LID, "parts/cover.solidcraft").unwrap();
    assert_eq!(updated, [BOX]);
    assert!(t.anna.absolute("parts/cover.solidcraft").is_file());
    let links = scformat::read_file(t.anna.absolute(BOX)).unwrap().links;
    assert_eq!(links[0].path, "../parts/cover.solidcraft", "Anna's box was fetched again");

    let status = t.ben.status().unwrap();
    assert_eq!(status.followed_moves, [(LID.to_owned(), "parts/cover.solidcraft".to_owned())]);
    assert!(t.ben.absolute("parts/cover.solidcraft").is_file() && !t.ben.absolute(LID).exists());
    let box_status = status.designs.iter().find(|e| e.path == BOX).unwrap().status.clone();
    assert_eq!(box_status, RemoteStatus::NewerOnServer);
}

#[test]
fn releases_and_restores_on_the_server() {
    let mut t = team();
    let err = {
        t.ben.checkout(LID).unwrap();
        t.anna.act_on_design(LID, Action::Release { path: LID.into(), revision: "A".into(), note: String::new(), signed: Default::default() }).unwrap_err()
    };
    assert_eq!(err.code(), Some(ErrorCode::Locked), "not while checked out");
    t.ben.undo_checkout(LID, false).unwrap();

    let done = t.anna.act_on_design(LID, Action::Release { path: LID.into(), revision: "A".into(), note: "first".into(), signed: Default::default() }).unwrap();
    assert_eq!(done.release.unwrap().revision, "A");
    assert_eq!(scformat::read_file(t.anna.absolute(LID)).unwrap().metadata.revision.as_deref(), Some("A"), "fetched again");
    assert_eq!(status(&mut t.anna, LID), RemoteStatus::UpToDate);
    let design = t.anna.server_design(LID).unwrap().clone();
    assert_eq!(design.state, protocol::State::Released);

    let restored = t.anna.restore(LID, 1).unwrap();
    assert_eq!(restored.comment, "Restored v1");
    assert_eq!(fs::read_to_string(t.anna.absolute(LID)).unwrap(), design_v1());
    assert_eq!(t.anna.server_design(LID).unwrap().lock, None, "checked in again");
}

#[test]
fn releases_keep_production_files_on_the_server() {
    let mut t = team();
    let done = t.anna.act_on_design(LID, Action::Release { path: LID.into(), revision: "A".into(), note: String::new(), signed: Default::default() }).unwrap();
    let version = done.release.unwrap().version;
    let files = [("lid-A.step".to_owned(), b"ISO-10303-21;".to_vec()), ("lid-A.stl".to_owned(), b"solid lid".to_vec())];
    // Reading is not enough.
    let (_r, mut reader) = workspace(&t.url, "reader", "reader-password");
    assert_eq!(reader.add_release_files(LID, version, &files).unwrap_err().code(), Some(ErrorCode::Forbidden));
    assert_eq!(t.anna.add_release_files(LID, version + 1, &files).unwrap_err().code(), Some(ErrorCode::Conflict), "not a release");

    let done = t.anna.add_release_files(LID, version, &files).unwrap();
    assert_eq!(done.release.unwrap().files.len(), 2);
    // Everyone sees them, and can fetch them.
    t.ben.status().unwrap();
    let release = t.ben.server_design(LID).unwrap().release.clone().unwrap();
    assert_eq!(release.files.iter().map(|f| (f.name.as_str(), f.size)).collect::<Vec<_>>(), [("lid-A.step", 13), ("lid-A.stl", 9)]);
    assert_eq!(t.ben.object(&release.files[1].hash).unwrap(), b"solid lid");
}

#[test]
fn sc_designs_go_through_the_server() {
    let mut t = team();
    // SolidCraft 0.25 names designs `.sc`.
    write(&t.anna, "parts/clip.sc", &design("CLIP-1", 1));
    t.anna.add("parts/clip.sc", "First clip").unwrap();
    t.ben.status().unwrap();
    assert!(t.ben.server_design("parts/clip.sc").is_some());
    t.ben.get("parts/clip.sc").unwrap();
    assert_eq!(fs::read_to_string(t.ben.absolute("parts/clip.sc")).unwrap(), design("CLIP-1", 1));
}

fn design_v1() -> String {
    design("LID-1", 1)
}

#[test]
fn reference_images_and_folders_are_shared() {
    let mut t = team();
    fs::write(t.anna.absolute("parts/ref.png"), b"\x89PNG fake").unwrap();
    t.anna.put_image("parts/ref.png").unwrap();
    t.anna.act(Action::CreateFolder { path: "drawings".into() }).unwrap();

    let status = t.ben.status().unwrap();
    assert!(status.folders.contains(&"drawings".to_owned()));
    let image = status.images.iter().find(|i| i.path == "parts/ref.png").unwrap();
    assert!(image.server.is_some() && image.local.is_none());
    t.ben.get("parts/ref.png").unwrap();
    assert_eq!(fs::read(t.ben.absolute("parts/ref.png")).unwrap(), b"\x89PNG fake");
}

#[test]
fn a_workspace_reopens_with_its_login() {
    let t = team();
    let root = t.anna.root().to_path_buf();
    drop(t.anna);
    let mut again = Workspace::open(&root).unwrap();
    assert_eq!((again.user(), again.vault()), ("anna", "workshop"));
    assert_eq!(again.status().unwrap().designs.len(), 2);
    assert!(Workspace::is_workspace(&root));
    let inside = Workspace::discover(&root.join("parts")).unwrap();
    assert_eq!(inside.root(), root);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.join(remote::WORKSPACE_DIR).join("session")).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "only the owner can read the login");
    }
}

#[test]
fn a_vault_without_check_outs_takes_changes_directly() {
    let data = tempfile::tempdir().unwrap();
    let server = Server::open(data.path(), "Test").unwrap();
    server.add_vault("workshop").unwrap();
    vault::Vault::open(data.path().join("vaults/workshop")).unwrap().set_checkout_required(false).unwrap();
    for user in ["anna", "ben"] {
        server.accounts.add_user(user, &format!("{user}-password"), false).unwrap();
        server.accounts.grant(user, "workshop", protocol::Access::Write).unwrap();
    }
    let url = scpdm_server::spawn_for_tests(server);
    let (_a, mut anna) = workspace(&url, "anna", "anna-password");
    let (_b, mut ben) = workspace(&url, "ben", "ben-password");
    write(&anna, LID, &design("LID-1", 1));
    anna.add(LID, "First lid").unwrap();
    assert!(!anna.checkout_required());
    assert!(!readonly(&anna.absolute(LID)), "no hint: nothing to check out");

    // Saved in SolidCraft, checked in as it is.
    write(&anna, LID, &design("LID-2", 2));
    assert_eq!(status(&mut anna, LID), RemoteStatus::Changed);
    let v2 = anna.checkin(LID, "Saved", false).unwrap();
    assert_eq!(v2.number, 2);
    assert!(!readonly(&anna.absolute(LID)));
    assert_eq!(status(&mut anna, LID), RemoteStatus::UpToDate);

    // A check-out still keeps others out, and an old base is still refused.
    ben.get(LID).unwrap();
    ben.checkout(LID).unwrap();
    write(&anna, LID, &design("LID-3", 3));
    assert_eq!(anna.checkin(LID, "mine", false).unwrap_err().code(), Some(ErrorCode::Locked));
    write(&ben, LID, &design("LID-B", 4));
    ben.checkin(LID, "Ben's", false).unwrap();
    assert_eq!(status(&mut anna, LID), RemoteStatus::Conflict);
    assert_eq!(anna.checkin(LID, "stale", false).unwrap_err().code(), Some(ErrorCode::Stale));
}

#[test]
fn deleted_designs_go_for_everyone_and_come_back() {
    let data = tempfile::tempdir().unwrap();
    let server = Server::open(data.path(), "Test").unwrap();
    server.add_vault("workshop").unwrap();
    for user in ["anna", "ben"] {
        server.accounts.add_user(user, &format!("{user}-password"), false).unwrap();
        server.accounts.grant(user, "workshop", protocol::Access::Write).unwrap();
    }
    let url = scpdm_server::spawn_for_tests(server.clone());
    let (_a, mut anna) = workspace(&url, "anna", "anna-password");
    let (_b, mut ben) = workspace(&url, "ben", "ben-password");
    write(&anna, LID, &design("LID-1", 1));
    anna.add(LID, "First lid").unwrap();
    ben.get(LID).unwrap();

    // Not while someone else has it checked out.
    ben.checkout(LID).unwrap();
    assert_eq!(anna.delete(LID).unwrap_err().code(), Some(ErrorCode::Locked));
    ben.undo_checkout(LID, false).unwrap();

    anna.delete(LID).unwrap();
    assert!(!anna.absolute(LID).exists());
    assert!(anna.status().unwrap().designs.is_empty(), "gone here");
    let status = ben.status().unwrap();
    assert_eq!(status.followed_deletes, [LID]);
    assert!(!ben.absolute(LID).exists() && status.designs.is_empty(), "and at ben's");

    // The administrator brings it back; the workspaces get it again.
    let deleted = server.deleted_designs().unwrap();
    assert_eq!((deleted[0].path.as_str(), deleted[0].deleted_by.as_str()), (LID, "anna"));
    assert_eq!(server.restore_deleted("workshop", deleted[0].id).unwrap(), LID);
    assert_eq!(status_of(&mut ben, LID), RemoteStatus::NotDownloaded);
    ben.get(LID).unwrap();
    assert_eq!(fs::read_to_string(ben.absolute(LID)).unwrap(), design("LID-1", 1));
    assert_eq!(ben.history(LID).unwrap().len(), 1, "with its history");
}

#[test]
fn a_changed_copy_of_a_deleted_design_stays() {
    let mut t = team();
    t.ben.get(LID).unwrap();
    write(&t.ben, LID, &design("BEN", 5));
    t.anna.delete(LID).unwrap();
    let status = t.ben.status().unwrap();
    assert!(status.followed_deletes.is_empty());
    assert_eq!(status.designs.iter().find(|e| e.path == LID).unwrap().status, RemoteStatus::RemovedOnServer);
    assert_eq!(fs::read_to_string(t.ben.absolute(LID)).unwrap(), design("BEN", 5), "his work is kept");
}

fn status_of(ws: &mut Workspace, path: &str) -> RemoteStatus {
    status(ws, path)
}

/// Anna adds the designs SolidCraft 0.41 saved (scformat's `tests/fixtures/sc041`).
fn add_solidcraft_041(t: &mut Team) {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc041");
    for file in ["parts/plate.sc", "parts/bracket.sc", "asm/pair.sc", "asm/bench.sc"] {
        let to = t.anna.absolute(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixtures.join(file), &to).unwrap();
        t.anna.add(file, "From SolidCraft 0.41").unwrap();
    }
}

/// Whether `assembly`'s link to `part` records the part's fingerprint as it is in the workspace.
fn link_current(ws: &Workspace, assembly: &str, part: &str) -> bool {
    let info = scformat::read_file(ws.absolute(assembly)).unwrap();
    let digest = vault::hash(&fs::read(ws.absolute(part)).unwrap());
    let name = part.rsplit('/').next().unwrap();
    info.links.iter().any(|l| l.path.ends_with(name) && l.file_sha256.as_deref() == Some(digest.as_str()))
}

#[test]
fn a_properties_edit_on_the_server_brings_assemblies_fingerprints_up_to_date() {
    let mut t = team();
    add_solidcraft_041(&mut t);
    let edit = |description: &str| Action::Properties {
        path: "parts/plate.sc".into(),
        name: None,
        properties: vec![("description".into(), Some(description.into()))],
        comment: "Thicker".into(),
        signed: Default::default(),
    };
    let done = t.anna.act_on_design("parts/plate.sc", edit("Base plate, 5 mm")).unwrap();
    assert_eq!(done.updated, ["asm/bench.sc"]);
    assert!(link_current(&t.anna, "asm/bench.sc", "parts/plate.sc"), "the new assembly is fetched");
    assert_eq!(status(&mut t.anna, "asm/bench.sc"), RemoteStatus::UpToDate);

    // An assembly someone has checked out is left as it is.
    t.ben.get("asm/bench.sc").unwrap();
    t.ben.checkout("asm/bench.sc").unwrap();
    let done = t.anna.act_on_design("parts/plate.sc", edit("Base plate, 6 mm")).unwrap();
    assert!(done.updated.is_empty());
    assert!(!link_current(&t.anna, "asm/bench.sc", "parts/plate.sc"));
}

#[test]
fn a_release_on_the_server_brings_fingerprints_up_to_date_through_sub_assemblies() {
    let mut t = team();
    add_solidcraft_041(&mut t);
    let action = Action::Release { path: "parts/bracket.sc".into(), revision: "B".into(), note: String::new(), signed: Default::default() };
    let mut done = t.anna.act_on_design("parts/bracket.sc", action).unwrap();
    done.updated.sort();
    assert_eq!(done.updated, ["asm/bench.sc", "asm/pair.sc"]);
    assert!(link_current(&t.anna, "asm/pair.sc", "parts/bracket.sc"));
    assert!(link_current(&t.anna, "asm/bench.sc", "asm/pair.sc"));
}

/// On a server too, a design signed in SolidCraft is changed only when asked to, and a signed
/// assembly keeps its links as signed.
#[test]
fn the_server_changes_a_signed_design_only_when_asked_to() {
    let mut t = team();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc051");
    for (from, to) in [("parts/plate.sc", "parts/plate.sc"), ("parts/bracket.sc", "parts/bracket.sc"), ("asm/bench-signed.sc", "asm/bench.sc")] {
        let file = t.anna.absolute(to);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(fixtures.join(from), &file).unwrap();
        t.anna.add(to, "From SolidCraft 0.51").unwrap();
    }
    let signed = |ws: &Workspace| scformat::read_file(ws.absolute("asm/bench.sc")).unwrap().signed_as_is();
    let edit = |signed| Action::Properties {
        path: "asm/bench.sc".into(),
        name: None,
        properties: vec![("description".into(), Some("Bench, 2 m".into()))],
        comment: "Longer".into(),
        signed,
    };
    let refused = t.anna.act_on_design("asm/bench.sc", edit(protocol::Signed::Refuse)).unwrap_err();
    assert!(refused.to_string().contains("signed in SolidCraft"), "{refused}");
    assert!(signed(&t.anna));

    // A part's release leaves the signed assembly's link as it was, and says so.
    let release = Action::Release { path: "parts/plate.sc".into(), revision: "B".into(), note: String::new(), signed: Default::default() };
    let done = t.anna.act_on_design("parts/plate.sc", release).unwrap();
    assert!(done.updated.is_empty());
    assert_eq!(done.left_signed, ["asm/bench.sc"]);

    // A release of the signed assembly that keeps its signature.
    let release = Action::Release { path: "asm/bench.sc".into(), revision: "B".into(), note: String::new(), signed: protocol::Signed::Keep };
    let done = t.anna.act_on_design("asm/bench.sc", release).unwrap();
    assert_eq!(done.release.unwrap().revision, "B");
    assert!(signed(&t.anna));

    t.anna.act(Action::Revise { path: "asm/bench.sc".into() }).unwrap();
    t.anna.act_on_design("asm/bench.sc", edit(protocol::Signed::Unsign)).unwrap();
    assert!(!signed(&t.anna), "changed as asked, and fetched");

    // Moving: refused while it would change a signed design; none is left now.
    let done = t.anna.move_file_with("parts/bracket.sc", "parts/old/bracket.sc", protocol::Signed::Refuse).unwrap();
    assert_eq!(done.updated, ["asm/bench.sc"]);
}

#[test]
fn server_tree_and_history_expose_extended_metadata() {
    let mut t = team();
    let v1_json = r#"{
        "format": "solidcraft/92",
        "name": "Motor mount",
        "metadata": {
            "part_number": "MM-100",
            "revision": "A",
            "description": "CNC milled bracket",
            "project": "Gantry",
            "author": "Ada",
            "organization": "Acme",
            "license": "MIT",
            "step.properties": {
                "material": "6061-T6",
                "finish": "Clear anodized"
            }
        },
        "materials": {
            "Body1": "Aluminum 6061"
        }
    }"#;
    write(&t.anna, "parts/mount.sc", v1_json);
    t.anna.add("parts/mount.sc", "Initial mount").unwrap();

    // Ben has not downloaded mount.sc yet, but receives all indexed metadata in the server tree.
    let ben = login(&t.url, "ben", "ben-password");
    let tree = ben.tree("workshop", None).unwrap();
    let mount = tree.designs.iter().find(|d| d.path == "parts/mount.sc").unwrap();
    assert_eq!(mount.latest.description.as_deref(), Some("CNC milled bracket"));
    assert_eq!(mount.latest.project.as_deref(), Some("Gantry"));
    assert_eq!(mount.latest.design_author.as_deref(), Some("Ada"));
    assert_eq!(mount.latest.organization.as_deref(), Some("Acme"));
    assert_eq!(mount.latest.license.as_deref(), Some("MIT"));
    assert_eq!(mount.latest.materials, ["Aluminum 6061"]);
    assert_eq!(mount.latest.properties.get("material").map(String::as_str), Some("6061-T6"));
    assert_eq!(mount.latest.properties.get("finish").map(String::as_str), Some("Clear anodized"));

    // Updating the design and checking in v2 updates the indexed metadata.
    t.anna.checkout("parts/mount.sc").unwrap();
    let v2_json = r#"{
        "format": "solidcraft/92",
        "name": "Motor mount",
        "metadata": {
            "part_number": "MM-100",
            "revision": "B",
            "description": "Laser cut steel bracket",
            "project": "Gantry v2",
            "step.properties": {
                "material": "304 Stainless"
            }
        },
        "materials": {
            "Body1": "Steel 304"
        }
    }"#;
    write(&t.anna, "parts/mount.sc", v2_json);
    t.anna.checkin("parts/mount.sc", "Switch to stainless", false).unwrap();

    let history = ben.history("workshop", "parts/mount.sc").unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].description.as_deref(), Some("Laser cut steel bracket"));
    assert_eq!(history[0].project.as_deref(), Some("Gantry v2"));
    assert_eq!(history[0].materials, ["Steel 304"]);
    assert_eq!(history[0].properties.get("material").map(String::as_str), Some("304 Stainless"));
    assert_eq!(history[1].materials, ["Aluminum 6061"]);
}
