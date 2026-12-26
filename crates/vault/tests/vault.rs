use std::fs;
use std::path::Path;

use vault::{Error, Status, Vault};

fn design(part_number: &str, features: usize) -> String {
    let features = vec![r#"{"id": 1}"#; features].join(",");
    format!(
        r#"{{"format": "solidcraft/28", "name": "case", "units": "mm",
            "metadata": {{"part_number": "{part_number}", "revision": "A"}},
            "features": [{features}]}}"#
    )
}

fn setup() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("enclosure")).unwrap();
    fs::write(dir.path().join("enclosure/case.solidcraft"), design("P-1", 1)).unwrap();
    fs::write(dir.path().join("notes.txt"), "not a design").unwrap();
    let vault = Vault::init(dir.path()).unwrap();
    (dir, vault)
}

fn status(vault: &mut Vault, path: &str) -> Option<Status> {
    vault.scan().unwrap().into_iter().find(|e| e.path == path).map(|e| e.status)
}

const CASE: &str = "enclosure/case.solidcraft";

#[test]
fn designs_are_sc_solidcraft_or_solvecraft_files() {
    let (dir, mut vault) = setup();
    fs::write(dir.path().join("enclosure/lid.sc"), design("P-2", 1)).unwrap();
    fs::write(dir.path().join("enclosure/old.SolveCraft"), design("P-3", 1)).unwrap();
    fs::write(dir.path().join("enclosure/script.scala"), "not a design").unwrap();
    let paths: Vec<String> = vault.scan().unwrap().into_iter().map(|e| e.path).collect();
    assert_eq!(paths, ["enclosure/case.solidcraft", "enclosure/lid.sc", "enclosure/old.SolveCraft"]);
    assert_eq!(vault.check_in("enclosure/lid.sc", "v1").unwrap().number, 1);
    assert_eq!(vault::design_stem("lid.sc"), "lid");
    assert_eq!(vault::design_stem("case.solidcraft"), "case");
    assert_eq!(vault::design_stem("photo.png"), "photo.png");
    assert_eq!(vault::design_stem(".sc"), ".sc");
    assert_eq!(vault::new_design_name("bracket"), "bracket.sc");
    assert_eq!(vault::new_design_name("bracket.solidcraft"), "bracket.solidcraft");
    assert_eq!(vault::new_design_name("v1.2"), "v1.2.sc");
}

#[test]
fn scan_lists_designs_only() {
    let (_dir, mut vault) = setup();
    let entries = vault.scan().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, CASE);
    assert_eq!(entries[0].status, Status::Untracked);
    assert_eq!(vault::design_folders(&entries), ["enclosure"]);
}

#[test]
fn check_in_tracks_versions_and_properties() {
    let (dir, mut vault) = setup();
    let v1 = vault.check_in(CASE, "first").unwrap();
    assert_eq!(v1.number, 1);
    assert_eq!(v1.part_number.as_deref(), Some("P-1"));
    assert_eq!(v1.revision.as_deref(), Some("A"));
    assert_eq!(status(&mut vault, CASE), Some(Status::Current));

    assert!(matches!(vault.check_in(CASE, "again"), Err(Error::Unchanged(_))));

    fs::write(dir.path().join(CASE), design("P-2", 2)).unwrap();
    assert_eq!(status(&mut vault, CASE), Some(Status::Modified));
    let v2 = vault.check_in(CASE, "  second \n").unwrap();
    assert_eq!((v2.number, v2.comment.as_str()), (2, "second"));

    let history = vault.history(CASE).unwrap();
    assert_eq!(history.iter().map(|v| v.number).collect::<Vec<_>>(), [2, 1]);
}

#[test]
fn restore_records_a_new_version_and_keeps_unsaved_work() {
    let (dir, mut vault) = setup();
    let file = dir.path().join(CASE);
    vault.check_in(CASE, "v1").unwrap();
    fs::write(&file, design("P-2", 2)).unwrap();
    vault.check_in(CASE, "v2").unwrap();
    fs::write(&file, design("P-3", 3)).unwrap(); // not checked in

    let restored = vault.restore(CASE, 1).unwrap();
    assert_eq!(restored.number, 4);
    assert_eq!(restored.comment, "Restored v1");
    assert_eq!(fs::read_to_string(&file).unwrap(), design("P-1", 1));

    let history = vault.history(CASE).unwrap();
    assert_eq!(history[1].comment, "Automatic check-in before restoring v1");
    assert_eq!(vault.version_bytes(&history[1]).unwrap(), design("P-3", 3).as_bytes());
    assert_eq!(status(&mut vault, CASE), Some(Status::Current));
}

#[test]
fn restore_brings_back_a_deleted_file() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    fs::remove_file(dir.path().join(CASE)).unwrap();
    assert_eq!(status(&mut vault, CASE), Some(Status::Missing));
    vault.restore(CASE, 1).unwrap();
    assert_eq!(status(&mut vault, CASE), Some(Status::Current));
}

#[test]
fn rename_keeps_history() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    vault.rename(CASE, "archive/old-case.solidcraft").unwrap();
    assert!(dir.path().join("archive/old-case.solidcraft").is_file());
    assert_eq!(vault.history("archive/old-case.solidcraft").unwrap().len(), 1);
    assert!(matches!(vault.history(CASE), Err(Error::NotTracked(_))));
}

#[test]
fn a_file_moved_outside_the_tool_is_recognised_and_relinked() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    fs::rename(dir.path().join(CASE), dir.path().join("moved.solidcraft")).unwrap();

    let entries = vault.scan().unwrap();
    let moved = entries.iter().find(|e| e.path == "moved.solidcraft").unwrap();
    assert_eq!(moved.status, Status::Untracked);
    assert_eq!(moved.moved_from.as_deref(), Some(CASE));

    vault.relink(CASE, "moved.solidcraft").unwrap();
    assert_eq!(status(&mut vault, "moved.solidcraft"), Some(Status::Current));
    assert_eq!(status(&mut vault, CASE), None);
}

#[test]
fn thumbnails_are_stored_per_version() {
    let (dir, mut vault) = setup();
    let png = b"\x89PNG\r\n\x1a\nfake";
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("container.json", &br#"{"format":"solidcraft-container/1"}"#[..]),
        ("document.json", design("P-9", 1).as_bytes()),
        ("cache/thumbnail.png", &png[..]),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, bytes).unwrap();
    }
    fs::write(dir.path().join("boxed.solidcraft"), zip.finish().unwrap().into_inner()).unwrap();

    let v = vault.check_in("boxed.solidcraft", "").unwrap();
    assert_eq!(v.part_number.as_deref(), Some("P-9"));
    assert_eq!(vault.thumbnail(&v).unwrap().as_deref(), Some(&png[..]));
}

#[test]
fn paths_resolve_inside_the_vault_only() {
    let (dir, vault) = setup();
    assert_eq!(vault.relative(dir.path().join("enclosure/../enclosure/case.solidcraft")).unwrap(), CASE);
    assert!(matches!(vault.relative(dir.path().join(".pdm/vault.db")), Err(Error::OutsideVault(_))));
    assert!(matches!(vault.relative(Path::new("/etc/passwd")), Err(Error::OutsideVault(_))));
}

#[test]
fn discover_finds_the_vault_from_a_subfolder() {
    let (dir, _vault) = setup();
    let found = Vault::discover(dir.path().join("enclosure")).unwrap();
    assert_eq!(found.root(), dir.path().canonicalize().unwrap());
    assert!(matches!(Vault::init(dir.path()), Err(Error::AlreadyAVault(_))));
}

#[test]
fn stored_objects_are_verified() {
    let (dir, mut vault) = setup();
    let v = vault.check_in(CASE, "").unwrap();
    let object = dir.path().join(".pdm/objects").join(&v.hash[..2]).join(&v.hash[2..]);
    let mut perms = fs::metadata(&object).unwrap().permissions();
    assert!(perms.readonly());
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&object, perms).unwrap();
    fs::write(&object, "tampered").unwrap();
    assert!(matches!(vault.version_bytes(&v), Err(Error::Corrupt(_))));
}

#[test]
fn folders_can_be_created_listed_and_removed() {
    let (dir, mut vault) = setup();
    vault.create_folder("archive/2026").unwrap();
    assert!(dir.path().join("archive/2026").is_dir());
    assert_eq!(vault.folders().unwrap(), ["archive", "archive/2026", "enclosure"]);
    assert!(matches!(vault.create_folder("archive"), Err(Error::Exists(_))));

    let moved = vault.move_to_folder(CASE, "archive/2026").unwrap().to;
    assert_eq!(moved, "archive/2026/case.solidcraft");
    assert!(matches!(vault.remove_folder("archive/2026"), Err(Error::FolderNotEmpty(_))));
    assert_eq!(vault.move_to_folder(&moved, "").unwrap().to, "case.solidcraft");
    vault.remove_folder("archive/2026").unwrap();
    assert_eq!(vault.folders().unwrap(), ["archive", "enclosure"]);
}

#[test]
fn paths_cannot_leave_the_vault_or_hide() {
    let (_dir, mut vault) = setup();
    for bad in ["../outside.solidcraft", "a/../../x.solidcraft", ".pdm/x.solidcraft", "/abs.solidcraft", "a//b.solidcraft", ""] {
        assert!(matches!(vault.rename(CASE, bad), Err(Error::InvalidPath(_))), "{bad}");
    }
    for bad in ["..", ".hidden", "a/./b"] {
        assert!(matches!(vault.create_folder(bad), Err(Error::InvalidPath(_))), "{bad}");
    }
    // Nothing was moved.
    assert_eq!(vault.scan().unwrap()[0].path, CASE);
}

#[test]
fn new_designs_are_added_as_v1_and_never_overwrite() {
    let (dir, mut vault) = setup();
    let v = vault.add_new("drafts/bracket.solidcraft", &design("BR-1", 0).into_bytes(), "New design").unwrap();
    assert_eq!((v.number, v.part_number.as_deref()), (1, Some("BR-1")));
    assert!(dir.path().join("drafts/bracket.solidcraft").is_file());
    assert!(matches!(vault.add_new(CASE, b"{}", ""), Err(Error::Exists(_))));
    assert_eq!(fs::read_to_string(dir.path().join(CASE)).unwrap(), design("P-1", 1), "untouched");
    assert!(matches!(vault.add_new("../x.solidcraft", b"{}", ""), Err(Error::InvalidPath(_))));
}

#[test]
fn reference_images_are_listed_but_not_versioned() {
    let (dir, mut vault) = setup();
    fs::write(dir.path().join("enclosure/case-ref.JPG"), b"jpeg").unwrap();
    fs::write(dir.path().join("sketch.webp"), b"webp").unwrap();
    fs::write(dir.path().join("enclosure/notes.pdf"), b"pdf").unwrap();
    let images: Vec<String> = vault.images().unwrap().into_iter().map(|i| i.path).collect();
    assert_eq!(images, ["enclosure/case-ref.JPG", "sketch.webp"]);
    assert_eq!(vault.scan().unwrap().len(), 1, "scan lists designs only");
    // They move like designs.
    assert_eq!(vault.move_to_folder("sketch.webp", "enclosure").unwrap().to, "enclosure/sketch.webp");
    assert!(dir.path().join("enclosure/sketch.webp").is_file());
}

/// A design linking components 2 and 5 to other design files.
fn assembly(links: &[(u64, &str)]) -> String {
    let links: Vec<String> = links.iter().map(|(c, p)| format!(r#""{c}": {{"path": "{p}", "feature": 1}}"#)).collect();
    format!(
        r#"{{"format": "solidcraft/29", "name": "asm", "units": "mm", "features": [{{"id": 1, "w": 0.1}}],
            "components": [{{"id": 2, "name": "Lid", "parent": 0}}, {{"id": 5, "name": "Base", "parent": 0}}],
            "links": {{{}}}}}"#,
        links.join(", ")
    )
}

fn links_of(dir: &Path, path: &str) -> Vec<(u64, String)> {
    scformat::read_file(dir.join(path)).unwrap().links.into_iter().map(|l| (l.component, l.path)).collect()
}

fn linked_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    for d in ["asm", "parts"] {
        fs::create_dir_all(dir.path().join(d)).unwrap();
    }
    fs::write(dir.path().join("parts/lid.solidcraft"), design("LID", 1)).unwrap();
    fs::write(dir.path().join("parts/base.solidcraft"), design("BASE", 1)).unwrap();
    fs::write(dir.path().join("asm/box.solidcraft"), assembly(&[(2, "../parts/lid.solidcraft"), (5, "../parts/base.solidcraft")])).unwrap();
    let mut vault = Vault::init(dir.path()).unwrap();
    for e in vault.scan().unwrap() {
        vault.check_in(&e.path, "v1").unwrap();
    }
    (dir, vault)
}

#[test]
fn moving_a_part_updates_the_assemblies_that_link_to_it() {
    let (dir, mut vault) = linked_vault();
    let report = vault.rename("parts/lid.solidcraft", "archive/2026/lid-old.solidcraft").unwrap();
    assert_eq!(report.updated, [vault::LinkUpdate { path: "asm/box.solidcraft".into(), version: Some(2) }]);
    assert!(report.failed.is_empty());
    assert_eq!(links_of(dir.path(), "asm/box.solidcraft"), [(2, "../archive/2026/lid-old.solidcraft".into()), (5, "../parts/base.solidcraft".into())]);
    let history = vault.history("asm/box.solidcraft").unwrap();
    assert_eq!(history[0].comment, "Link to archive/2026/lid-old.solidcraft updated (moved from parts/lid.solidcraft)");
    // The part itself has no links: moved, not changed.
    assert_eq!(vault.history("archive/2026/lid-old.solidcraft").unwrap().len(), 1);
    // Everything else in the assembly is as it was.
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(dir.path().join("asm/box.solidcraft")).unwrap()).unwrap();
    assert_eq!(doc["features"][0]["w"].as_f64(), Some(0.1));
    assert_eq!(doc["components"][1]["name"], "Base");
}

#[test]
fn a_moved_assembly_keeps_its_own_links_working() {
    let (dir, mut vault) = linked_vault();
    let report = vault.move_to_folder("asm/box.solidcraft", "").unwrap();
    assert_eq!(report.to, "box.solidcraft");
    assert_eq!(report.updated.len(), 1);
    assert_eq!(links_of(dir.path(), "box.solidcraft"), [(2, "parts/lid.solidcraft".into()), (5, "parts/base.solidcraft".into())]);
    assert_eq!(vault.history("box.solidcraft").unwrap()[0].comment, "Links updated after moving from asm/box.solidcraft");
    let statuses: Vec<_> = vault.scan().unwrap().into_iter().map(|e| e.status).collect();
    assert!(statuses.iter().all(|s| *s == Status::Current), "{statuses:?}");
}

#[test]
fn unsaved_changes_are_kept_and_not_checked_in() {
    let (dir, mut vault) = linked_vault();
    let asm = dir.path().join("asm/box.solidcraft");
    let edited = assembly(&[(2, "../parts/lid.solidcraft"), (5, "../parts/base.solidcraft")]).replace("\"asm\"", "\"asm-edited\"");
    fs::write(&asm, edited).unwrap();
    let report = vault.rename("parts/base.solidcraft", "parts/base-v2.solidcraft").unwrap();
    assert_eq!(report.updated, [vault::LinkUpdate { path: "asm/box.solidcraft".into(), version: None }]);
    assert_eq!(scformat::read_file(&asm).unwrap().name.as_deref(), Some("asm-edited"), "the user's change survives");
    assert_eq!(links_of(dir.path(), "asm/box.solidcraft")[1].1, "../parts/base-v2.solidcraft");
    assert_eq!(vault.history("asm/box.solidcraft").unwrap().len(), 1, "no version for the user's unsaved work");
}

#[test]
fn links_in_containers_are_updated_too() {
    let (dir, mut vault) = linked_vault();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let blob: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    for (name, bytes) in [
        ("container.json", &br#"{"format":"solidcraft-container/1"}"#[..]),
        ("document.json", assembly(&[(2, "../parts/lid.solidcraft")]).as_bytes()),
        ("blobs/aa.mesh", &blob[..]),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, bytes).unwrap();
    }
    fs::write(dir.path().join("asm/packed.solidcraft"), zip.finish().unwrap().into_inner()).unwrap();
    vault.check_in("asm/packed.solidcraft", "v1").unwrap();

    vault.rename("parts/lid.solidcraft", "lid.solidcraft").unwrap();
    assert_eq!(links_of(dir.path(), "asm/packed.solidcraft"), [(2, "../lid.solidcraft".into())]);
    let mut packed = zip::ZipArchive::new(fs::File::open(dir.path().join("asm/packed.solidcraft")).unwrap()).unwrap();
    let mut kept = Vec::new();
    std::io::Read::read_to_end(&mut packed.by_name("blobs/aa.mesh").unwrap(), &mut kept).unwrap();
    assert_eq!(kept, blob);
}

#[test]
fn renaming_in_place_updates_links_and_images_just_move() {
    let (dir, mut vault) = linked_vault();
    vault.rename("parts/lid.solidcraft", "parts/cover.solidcraft").unwrap();
    assert_eq!(links_of(dir.path(), "asm/box.solidcraft")[0].1, "../parts/cover.solidcraft");
    fs::write(dir.path().join("parts/ref.png"), b"png").unwrap();
    let report = vault.rename("parts/ref.png", "asm/ref.png").unwrap();
    assert!(report.updated.is_empty());
}

#[test]
fn releasing_assigns_revisions_and_records_them() {
    use vault::State;
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    assert_eq!(vault.lifecycle(CASE).unwrap().state, State::Wip);
    assert_eq!(vault.next_revision(CASE).unwrap(), "A");

    // The design says revision A already: v1 is revision A, no new version.
    let a = vault.release(CASE, "first batch").unwrap();
    assert_eq!((a.revision.as_str(), a.version, a.note.as_str()), ("A", 1, "first batch"));
    assert_eq!(scformat::read_file(dir.path().join(CASE)).unwrap().metadata.revision.as_deref(), Some("A"));
    assert_eq!(vault.history(CASE).unwrap().len(), 1);
    let entry = vault.scan().unwrap().into_iter().find(|e| e.path == CASE).unwrap();
    assert_eq!((entry.state, entry.release.map(|r| r.revision)), (Some(State::Released), Some("A".into())));
    assert!(matches!(vault.release(CASE, ""), Err(Error::AlreadyReleased(_, r)) if r == "A"));

    // Changed: must be checked in first; the check-in starts work on B.
    fs::write(dir.path().join(CASE), design("P-1", 2)).unwrap();
    assert!(matches!(vault.release(CASE, ""), Err(Error::NotCheckedIn(_))));
    vault.check_in(CASE, "more holes").unwrap();
    assert_eq!(vault.lifecycle(CASE).unwrap().state, State::Wip);
    let b = vault.release(CASE, "").unwrap();
    assert_eq!((b.revision.as_str(), b.version), ("B", 3));
    assert_eq!(vault.history(CASE).unwrap()[0].comment, "Released revision B");
    assert_eq!(scformat::read_file(dir.path().join(CASE)).unwrap().metadata.revision.as_deref(), Some("B"));
    let releases: Vec<String> = vault.lifecycle(CASE).unwrap().releases.into_iter().map(|r| r.revision).collect();
    assert_eq!(releases, ["B", "A"]);

    vault.revise(CASE).unwrap();
    assert_eq!(vault.lifecycle(CASE).unwrap().state, State::Wip);
    assert!(matches!(vault.revise(CASE), Err(Error::NotReleased(_))));
}

#[test]
fn obsolete_designs_cannot_be_released_until_revived() {
    use vault::State;
    let (_dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    vault.set_obsolete(CASE, true).unwrap();
    assert_eq!(vault.lifecycle(CASE).unwrap().state, State::Obsolete);
    assert!(matches!(vault.release(CASE, ""), Err(Error::Obsolete(_))));
    vault.set_obsolete(CASE, false).unwrap();
    assert_eq!(vault.lifecycle(CASE).unwrap().state, State::Wip);
}

#[test]
fn the_revision_scheme_can_be_numbers() {
    let (_dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    vault.set_revision_scheme(vault::RevisionScheme::Numbers).unwrap();
    assert_eq!(vault.release(CASE, "").unwrap().revision, "01");
    assert_eq!(vault::Vault::open(vault.root()).unwrap().revision_scheme().unwrap(), vault::RevisionScheme::Numbers);
}

#[test]
fn a_released_assembly_stays_released_when_only_its_links_are_updated() {
    let (_dir, mut vault) = linked_vault();
    vault.release("asm/box.solidcraft", "").unwrap();
    vault.rename("parts/lid.solidcraft", "parts/cover.solidcraft").unwrap();
    assert_eq!(vault.lifecycle("asm/box.solidcraft").unwrap().state, vault::State::Released);
}

#[test]
fn design_properties_are_written_into_the_file() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    vault
        .edit_properties(CASE, Some("Case, vented"), &[("part_number", Some("P-77")), ("description", Some("PETG")), ("revision", None)])
        .unwrap();
    let info = scformat::read_file(dir.path().join(CASE)).unwrap();
    assert_eq!(info.name.as_deref(), Some("Case, vented"));
    assert_eq!(info.metadata.part_number.as_deref(), Some("P-77"));
    assert_eq!(info.metadata.description.as_deref(), Some("PETG"));
    assert_eq!(info.metadata.revision, None);
    assert_eq!(vault.scan().unwrap()[0].status, Status::Modified, "not checked in by itself");

    // Removing every property leaves no metadata at all.
    vault.edit_properties(CASE, None, &[("part_number", None), ("description", Some("  "))]).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(dir.path().join(CASE)).unwrap()).unwrap();
    assert!(doc.get("metadata").is_none());
    assert!(matches!(vault.edit_properties(CASE, None, &[("description", Some(&"x".repeat(5000)))]), Err(Error::TooLong(_))));
}

#[test]
fn vaults_from_the_first_schema_are_upgraded() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    drop(vault);
    // As the first version of the tool left it: no state, no releases, no settings.
    let db = rusqlite::Connection::open(dir.path().join(".pdm/vault.db")).unwrap();
    db.execute_batch(
        "ALTER TABLE versions DROP COLUMN description; ALTER TABLE versions DROP COLUMN project; ALTER TABLE versions DROP COLUMN design_author; ALTER TABLE versions DROP COLUMN organization; ALTER TABLE versions DROP COLUMN license; ALTER TABLE versions DROP COLUMN materials; ALTER TABLE versions DROP COLUMN properties; DROP TABLE release_files; ALTER TABLE documents DROP COLUMN deleted_at; ALTER TABLE documents DROP COLUMN deleted_by; ALTER TABLE documents DROP COLUMN deleted_from; DROP TABLE locks; DROP TABLE releases; DROP TABLE settings; ALTER TABLE documents DROP COLUMN state; PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(db);
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.history(CASE).unwrap().len(), 1);
    assert_eq!(vault.lifecycle(CASE).unwrap().state, vault::State::Wip);
    assert_eq!(vault.release(CASE, "").unwrap().revision, "A");
}

#[test]
fn a_revision_set_by_hand_is_proposed_and_revisions_are_never_reused() {
    let (dir, mut vault) = setup();
    // The design says revision A already (set in SolidCraft before using the PDM).
    vault.check_in(CASE, "v1").unwrap();
    assert_eq!(vault.suggested_revision(CASE).unwrap(), "A");
    vault.edit_properties(CASE, None, &[("revision", Some("D"))]).unwrap();
    vault.check_in(CASE, "rev D by hand").unwrap();
    assert_eq!(vault.suggested_revision(CASE).unwrap(), "D");
    assert_eq!(vault.release_as(CASE, "D", "").unwrap().revision, "D");
    vault.revise(CASE).unwrap();
    assert_eq!(vault.suggested_revision(CASE).unwrap(), "E", "after a release: the next one");
    assert!(matches!(vault.release_as(CASE, "d", ""), Err(Error::RevisionTaken(_, _))));
    assert!(dir.path().join(CASE).is_file());
}

#[test]
fn check_outs_belong_to_one_user_and_follow_moves() {
    let (_dir, mut vault) = linked_vault();
    let part = "parts/lid.solidcraft";
    let lock = vault.lock(part, "anna").unwrap();
    assert_eq!(lock.user, "anna");
    assert_eq!(vault.lock(part, "anna").unwrap(), lock, "again by the same user: fine");
    assert!(matches!(vault.lock(part, "ben"), Err(Error::Locked(_, by)) if by == "anna"));
    assert!(matches!(vault.unlock(part, "ben", false), Err(Error::Locked(_, _))));

    vault.rename(part, "parts/cover.solidcraft").unwrap();
    assert_eq!(vault.lock_of("parts/cover.solidcraft").unwrap().map(|l| l.user), Some("anna".into()));
    assert_eq!(vault.locks().unwrap().len(), 1);

    vault.unlock("parts/cover.solidcraft", "ben", true).unwrap(); // an administrator
    assert_eq!(vault.lock_of("parts/cover.solidcraft").unwrap(), None);
    assert!(matches!(vault.lock("parts/nothing.solidcraft", "anna"), Err(Error::NotTracked(_))));
}

#[test]
fn a_server_vault_checks_in_bytes_and_serves_objects() {
    let (dir, mut vault) = setup();
    let v = vault.check_in_bytes("new/part.solidcraft", design("NEW", 1).as_bytes(), "from a workspace").unwrap();
    assert_eq!(v.number, 1);
    assert_eq!(fs::read_to_string(dir.path().join("new/part.solidcraft")).unwrap(), design("NEW", 1));
    assert_eq!(vault.object(&v.hash).unwrap(), design("NEW", 1).as_bytes());

    let hash = vault.put_object(b"uploaded").unwrap();
    assert!(vault.has_object(&hash));
    assert!(!vault.has_object("../../etc/passwd"));
    assert!(matches!(vault.object("../../etc/passwd"), Err(Error::Corrupt(_))));
    assert!(vault::is_hash(&hash) && !vault::is_hash(&hash.to_uppercase()));

    let ids = vault.document_ids().unwrap();
    vault.rename("new/part.solidcraft", "part.solidcraft").unwrap();
    assert_eq!(vault.document_ids().unwrap()["part.solidcraft"], ids["new/part.solidcraft"], "ids survive moves");
}

#[test]
fn a_move_tells_which_designs_it_would_change() {
    let (_dir, vault) = linked_vault();
    assert_eq!(vault.move_affects("parts/lid.solidcraft", "lid.solidcraft").unwrap(), ["asm/box.solidcraft"]);
    assert!(vault.move_affects("asm/box.solidcraft", "box.solidcraft").unwrap().is_empty(), "only its own links");
}

#[test]
fn vaults_from_the_second_schema_get_locks() {
    let (dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    drop(vault);
    let db = rusqlite::Connection::open(dir.path().join(".pdm/vault.db")).unwrap();
    db.execute_batch("ALTER TABLE versions DROP COLUMN description; ALTER TABLE versions DROP COLUMN project; ALTER TABLE versions DROP COLUMN design_author; ALTER TABLE versions DROP COLUMN organization; ALTER TABLE versions DROP COLUMN license; ALTER TABLE versions DROP COLUMN materials; ALTER TABLE versions DROP COLUMN properties; DROP TABLE release_files; ALTER TABLE documents DROP COLUMN deleted_at; ALTER TABLE documents DROP COLUMN deleted_by; ALTER TABLE documents DROP COLUMN deleted_from; DROP TABLE locks; PRAGMA user_version = 2;").unwrap();
    drop(db);
    let mut vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.lock(CASE, "anna").unwrap().user, "anna");
}

#[test]
fn versions_can_be_by_another_author() {
    let (_dir, mut vault) = setup();
    vault.set_author(Some("anna".into()));
    assert_eq!(vault.check_in(CASE, "").unwrap().author, "anna");
}

#[test]
fn deleted_designs_are_kept_until_purged_and_can_come_back() {
    let (dir, mut vault) = setup();
    let path = "parts/lid.solidcraft";
    fs::create_dir_all(dir.path().join("parts")).unwrap();
    fs::write(dir.path().join(path), design("LID-1", 1)).unwrap();
    vault.check_in(path, "first").unwrap();
    // Changed and not checked in: kept as a version before it goes.
    fs::write(dir.path().join(path), design("LID-2", 2)).unwrap();
    vault.delete(path, Some("anna")).unwrap();
    assert!(!dir.path().join(path).exists());
    assert_eq!(status(&mut vault, path), None, "gone from the vault's list");
    assert!(vault.history(path).is_err());
    let deleted = vault.deleted().unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!((deleted[0].path.as_str(), deleted[0].deleted_by.as_str()), (path, "anna"));
    assert_eq!(deleted[0].latest.as_ref().unwrap().comment, "Before deleting");

    // The name is free for a new design meanwhile.
    fs::write(dir.path().join(path), design("NEW", 1)).unwrap();
    vault.check_in(path, "another lid").unwrap();
    let restored = vault.restore_deleted(deleted[0].id).unwrap();
    assert_eq!(restored, "parts/lid (restored).solidcraft");
    assert_eq!(fs::read_to_string(dir.path().join(&restored)).unwrap(), design("LID-2", 2), "as it was deleted");
    assert_eq!(vault.history(&restored).unwrap().len(), 2, "with its history");
    assert_eq!(status(&mut vault, &restored), Some(Status::Current));
    assert!(vault.deleted().unwrap().is_empty());

    // Purged: gone for good.
    vault.delete(&restored, None).unwrap();
    let an_hour_ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - 3600;
    assert_eq!(vault.purge_deleted(an_hour_ago).unwrap(), 0, "not old enough");
    assert_eq!(vault.purge_deleted(i64::MAX).unwrap(), 1);
    assert!(vault.deleted().unwrap().is_empty());
    assert_eq!(status(&mut vault, path), Some(Status::Current), "the other lid is untouched");
}

#[test]
fn a_new_design_is_checked_in_before_it_is_deleted() {
    let (dir, mut vault) = setup();
    fs::write(dir.path().join("sketch.solidcraft"), design("S", 1)).unwrap();
    vault.delete("sketch.solidcraft", None).unwrap();
    let deleted = vault.deleted().unwrap();
    assert_eq!(deleted[0].latest.as_ref().unwrap().number, 1);
    assert_eq!(vault.restore_deleted(deleted[0].id).unwrap(), "sketch.solidcraft");
    assert!(matches!(vault.delete("nothing.solidcraft", None), Err(Error::NotTracked(_))));
}

#[test]
fn releases_keep_their_production_files() {
    let (_dir, mut vault) = setup();
    vault.check_in(CASE, "v1").unwrap();
    assert!(matches!(vault.add_release_file(CASE, 1, "case-A.step", b"ISO-10303-21;"), Err(Error::NotReleased(_))));
    let release = vault.release(CASE, "").unwrap();
    let step = vault.add_release_file(CASE, release.version, "case-A.step", b"ISO-10303-21;").unwrap();
    vault.add_release_file(CASE, release.version, "case-A.stl", b"solid case").unwrap();
    assert!(matches!(vault.add_release_file(CASE, release.version, "../case.step", b"x"), Err(Error::InvalidPath(_))));
    // A file of the same name is replaced.
    vault.add_release_file(CASE, release.version, "case-A.stl", b"solid case, again").unwrap();

    let files = &vault.lifecycle(CASE).unwrap().releases[0].files;
    assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["case-A.step", "case-A.stl"]);
    assert_eq!(files[1].size, 17);
    assert_eq!(vault.release_file_bytes(&step).unwrap(), b"ISO-10303-21;");
    let entry = vault.scan().unwrap().into_iter().find(|e| e.path == CASE).unwrap();
    assert_eq!(entry.release.unwrap().files.len(), 2, "the scan has them too");

    // Gone with the design when it is purged.
    vault.delete(CASE, None).unwrap();
    let id = vault.deleted().unwrap()[0].id;
    vault.purge_one(id).unwrap();
    assert!(vault.has_object(&step.hash), "younger than a day: kept for now");
}

/// A SolidCraft 0.41 drawing (plain JSON) drawing the given designs.
fn drawing(sources: &[(&str, &str)]) -> String {
    let sources: Vec<String> = sources.iter().map(|(id, p)| format!(r#"{{"id": "{id}", "path": "{p}"}}"#)).collect();
    format!(
        r#"{{
  "format": "solidcraft-drawing/1",
  "name": "Box drawing",
  "sources": [{}],
  "properties": {{"part_number": "DWG-1"}},
  "language": "en-GB",
  "sheets": [{{"id": "0sheet0000000", "documents": {{"source": "0lid000000000", "component": 0}}}}]
}}
"#,
        sources.join(", ")
    )
}

fn sources_of(dir: &Path, path: &str) -> Vec<String> {
    scformat::read_file(dir.join(path)).unwrap().links.into_iter().map(|l| l.path).collect()
}

fn vault_with_drawing() -> (tempfile::TempDir, Vault) {
    let (dir, mut vault) = linked_vault();
    fs::create_dir_all(dir.path().join("drawings")).unwrap();
    fs::write(dir.path().join("drawings/box.scdwg"), drawing(&[("0lid000000000", "../parts/lid.solidcraft"), ("0asm000000000", "../asm/box.solidcraft")])).unwrap();
    vault.check_in("drawings/box.scdwg", "v1").unwrap();
    (dir, vault)
}

#[test]
fn drawings_are_kept_like_designs() {
    let (_dir, mut vault) = vault_with_drawing();
    assert!(vault::is_design(Path::new("a/b.SCDWG")) && vault::is_drawing(Path::new("b.scdwg")));
    assert!(!vault::is_drawing(Path::new("b.sc")));
    assert_eq!(vault::new_design_name("b.scdwg"), "b.scdwg.sc", "a new design is never a drawing");
    assert_eq!(vault::design_stem("b.scdwg"), "b.scdwg");
    let entry = vault.scan().unwrap().into_iter().find(|e| e.path == "drawings/box.scdwg").unwrap();
    assert_eq!(entry.status, Status::Current);
    assert_eq!(vault.history("drawings/box.scdwg").unwrap().len(), 1);
}

#[test]
fn moving_a_design_updates_the_drawings_that_draw_it_and_a_moved_drawing_keeps_its_sources() {
    let (dir, mut vault) = vault_with_drawing();
    let report = vault.rename("parts/lid.solidcraft", "parts/old/lid.solidcraft").unwrap();
    let mut updated: Vec<&str> = report.updated.iter().map(|u| u.path.as_str()).collect();
    updated.sort();
    assert_eq!(updated, ["asm/box.solidcraft", "drawings/box.scdwg"]);
    assert_eq!(sources_of(dir.path(), "drawings/box.scdwg"), ["../parts/old/lid.solidcraft", "../asm/box.solidcraft"]);
    assert_eq!(vault.history("drawings/box.scdwg").unwrap().len(), 2);

    let report = vault.move_to_folder("drawings/box.scdwg", "").unwrap();
    assert_eq!(report.updated.len(), 1);
    assert_eq!(sources_of(dir.path(), "box.scdwg"), ["parts/old/lid.solidcraft", "asm/box.solidcraft"]);
    // The sheets still point at their sources by id.
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(dir.path().join("box.scdwg")).unwrap()).unwrap();
    assert_eq!(doc["sheets"][0]["documents"]["source"], "0lid000000000");
    assert!(vault.scan().unwrap().into_iter().all(|e| e.status == Status::Current));
}

/// A `.scdwg` file is a drawing template since SolidCraft 0.51: a drawing made from it copies its
/// properties, so releasing it writes no revision there.
#[test]
fn releasing_a_drawing_template_leaves_its_properties_as_they_are() {
    let (dir, mut vault) = vault_with_drawing();
    let before = fs::read(dir.path().join("drawings/box.scdwg")).unwrap();
    let release = vault.release("drawings/box.scdwg", "").unwrap();
    assert_eq!((release.revision.as_str(), release.version), ("A", 1));
    assert_eq!(fs::read(dir.path().join("drawings/box.scdwg")).unwrap(), before);
    assert_eq!(vault.lifecycle("drawings/box.scdwg").unwrap().state, vault::State::Released);
}

/// A vault holding the designs SolidCraft 0.41 saved (scformat's `tests/fixtures/sc041`), checked in.
fn solidcraft_041_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc041");
    for file in ["parts/plate.sc", "parts/bracket.sc", "asm/pair.sc", "asm/bench.sc"] {
        let to = dir.path().join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixtures.join(file), to).unwrap();
    }
    let mut vault = Vault::init(dir.path()).unwrap();
    for e in vault.scan().unwrap() {
        vault.check_in(&e.path, "v1").unwrap();
    }
    (dir, vault)
}

/// Each link's fingerprint, and whether it is the linked file's own (SolidCraft: not changed), in
/// the form the link keeps it (whole file, or `content-v1:` since SolidCraft 0.54).
fn fingerprints(dir: &Path, path: &str) -> Vec<(String, bool)> {
    let file = dir.join(path);
    let info = scformat::read_file(&file).unwrap();
    info.links
        .into_iter()
        .map(|l| {
            let target = fs::read(file.parent().unwrap().join(&l.path)).unwrap();
            let current = l.file_sha256.as_deref().is_some_and(|f| scformat::Fingerprints::of(&target).matches(f));
            (l.path, current)
        })
        .collect()
}

#[test]
fn solidcraft_041_links_start_up_to_date() {
    let (dir, _vault) = solidcraft_041_vault();
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("pair.sc".into(), true)]);
    assert_eq!(fingerprints(dir.path(), "asm/pair.sc"), [("../parts/bracket.sc".into(), true)]);
}

#[test]
fn editing_a_parts_properties_brings_the_assemblies_fingerprints_up_to_date() {
    let (dir, mut vault) = solidcraft_041_vault();
    vault.release("asm/bench.sc", "").unwrap();
    let before = scformat::read_document(&fs::read(dir.path().join("asm/bench.sc")).unwrap()).unwrap();
    vault.edit_properties("parts/plate.sc", None, &[("description", Some("Base plate, 5 mm"))]).unwrap();
    let updates = vault.take_link_updates();
    // v2 is the release, which wrote revision A into it.
    assert_eq!(updates, [vault::LinkUpdate { path: "asm/bench.sc".into(), version: Some(3) }]);
    assert!(vault.take_link_updates().is_empty(), "taken");
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("pair.sc".into(), true)]);
    let history = vault.history("asm/bench.sc").unwrap();
    assert_eq!(history[0].comment, "Link to parts/plate.sc brought up to date (only its properties changed)");
    assert_eq!(vault.lifecycle("asm/bench.sc").unwrap().state, vault::State::Released, "bookkeeping keeps the release");
    // Only the fingerprint changed in the assembly.
    let mut after = scformat::read_document(&fs::read(dir.path().join("asm/bench.sc")).unwrap()).unwrap();
    after["links"]["1"]["file_sha256"] = before["links"]["1"]["file_sha256"].clone();
    assert_eq!(after, before);
}

#[test]
fn releasing_a_part_brings_fingerprints_up_to_date_through_sub_assemblies() {
    let (dir, mut vault) = solidcraft_041_vault();
    // The bracket says revision A already: releasing B writes it.
    vault.release_as("parts/bracket.sc", "B", "").unwrap();
    let mut updated: Vec<String> = vault.take_link_updates().into_iter().map(|u| u.path).collect();
    updated.sort();
    assert_eq!(updated, ["asm/bench.sc", "asm/pair.sc"]);
    assert_eq!(fingerprints(dir.path(), "asm/pair.sc"), [("../parts/bracket.sc".into(), true)]);
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("pair.sc".into(), true)]);
    assert!(vault.scan().unwrap().into_iter().all(|e| e.status == Status::Current));
}

#[test]
fn a_move_brings_the_fingerprints_of_the_rewritten_designs_up_to_date() {
    let (dir, mut vault) = solidcraft_041_vault();
    let report = vault.rename("parts/bracket.sc", "parts/old/bracket.sc").unwrap();
    let mut updated: Vec<&str> = report.updated.iter().map(|u| u.path.as_str()).collect();
    updated.sort();
    assert_eq!(updated, ["asm/bench.sc", "asm/pair.sc"]);
    assert_eq!(fingerprints(dir.path(), "asm/pair.sc"), [("../parts/old/bracket.sc".into(), true)]);
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("pair.sc".into(), true)]);
}

#[test]
fn a_link_that_shows_a_real_change_keeps_showing_it() {
    let (dir, mut vault) = solidcraft_041_vault();
    // Changed outside the PDM (in SolidCraft, say): the bench's link shows the change.
    let plate = dir.path().join("parts/plate.sc");
    let changed = scformat::edit_document(&fs::read(&plate).unwrap(), |doc| doc["features"][0]["length"] = "70".into()).unwrap();
    fs::write(&plate, changed).unwrap();
    vault.check_in("parts/plate.sc", "longer").unwrap();
    vault.edit_properties("parts/plate.sc", None, &[("revision", Some("B"))]).unwrap();
    assert!(vault.take_link_updates().is_empty());
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc")[0], ("../parts/plate.sc".into(), false));
}

#[test]
fn an_assembly_checked_out_by_someone_is_left_alone() {
    let (dir, mut vault) = solidcraft_041_vault();
    vault.lock("asm/bench.sc", "alice").unwrap();
    let before = fs::read(dir.path().join("asm/bench.sc")).unwrap();
    vault.edit_properties("parts/plate.sc", None, &[("description", Some("Base plate, 5 mm"))]).unwrap();
    assert!(vault.take_link_updates().is_empty());
    assert_eq!(fs::read(dir.path().join("asm/bench.sc")).unwrap(), before);
}

/// A vault holding the designs SolidCraft 0.51 saved (scformat's `tests/fixtures/sc051`), checked in.
fn solidcraft_051_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc051");
    for file in ["parts/plate.sc", "parts/bracket.sc", "asm/bench.sc", "drawings/parts-dwg.sc", "drawings/bracket-dwg.sc", "templates/company.scdwg"] {
        let to = dir.path().join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixtures.join(file), to).unwrap();
    }
    let mut vault = Vault::init(dir.path()).unwrap();
    for e in vault.scan().unwrap() {
        vault.check_in(&e.path, "v1").unwrap();
    }
    (dir, vault)
}

/// The part properties of an assembly's component, and what its link took from the design.
fn component_properties(dir: &Path, path: &str, component: u64) -> (serde_json::Value, serde_json::Value) {
    let doc = scformat::read_document(&fs::read(dir.join(path)).unwrap()).unwrap();
    let c = doc["components"].as_array().unwrap().iter().find(|c| c["id"] == component).unwrap().clone();
    (c["metadata"].clone(), doc["links"][component.to_string()]["inherited_metadata"].clone())
}

/// SolidCraft 0.51's Update Links brings a linked component's part properties along with the
/// design's. The PDM, bringing the fingerprint up to date after a release, does the same: else
/// SolidCraft would see nothing to update and the assembly would keep showing revision A.
#[test]
fn releasing_a_part_gives_the_assemblies_its_new_revision_as_update_links_would() {
    let (dir, mut vault) = solidcraft_051_vault();
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("../parts/bracket.sc".into(), true)]);
    // The assembly calls the bracket something of its own.
    let (bracket, _) = component_properties(dir.path(), "asm/bench.sc", 6);
    assert_eq!(bracket["description"], "Bracket");
    let bytes = fs::read(dir.path().join("asm/bench.sc")).unwrap();
    let own = scformat::edit_document(&bytes, |doc| {
        let c = doc["components"].as_array_mut().unwrap().iter_mut().find(|c| c["id"] == 6).unwrap();
        c["metadata"]["description"] = "Bracket, left".into();
    })
    .unwrap();
    fs::write(dir.path().join("asm/bench.sc"), own).unwrap();
    vault.check_in("asm/bench.sc", "Own description").unwrap();

    vault.release_as("parts/plate.sc", "B", "").unwrap();
    vault.edit_properties("parts/bracket.sc", None, &[("description", Some("Bracket, 3 mm")), ("revision", Some("B"))]).unwrap();
    let updated: Vec<String> = vault.take_link_updates().into_iter().map(|u| u.path).collect();
    assert_eq!(updated, ["asm/bench.sc", "asm/bench.sc"], "once for each part");
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc"), [("../parts/plate.sc".into(), true), ("../parts/bracket.sc".into(), true)]);

    let (plate, took) = component_properties(dir.path(), "asm/bench.sc", 1);
    assert_eq!(plate, serde_json::json!({"description": "Base plate", "finish": "anodised, black", "part_number": "PL-100", "revision": "B"}));
    assert_eq!(took, plate, "the link took them as they are now");
    let (bracket, took) = component_properties(dir.path(), "asm/bench.sc", 6);
    assert_eq!(bracket["revision"], "B");
    assert_eq!(bracket["description"], "Bracket, left", "set in the assembly: it stays");
    assert_eq!(took["description"], "Bracket, 3 mm");
}

/// Drawings live in designs since SolidCraft 0.51; a drawing's source names a design file
/// relative to the folder of the design holding it.
#[test]
fn moving_a_design_updates_the_drawings_in_other_designs_that_draw_it() {
    let (dir, mut vault) = solidcraft_051_vault();
    let report = vault.move_to_folder("parts/bracket.sc", "parts/old").unwrap();
    let mut updated: Vec<&str> = report.updated.iter().map(|u| u.path.as_str()).collect();
    updated.sort();
    assert_eq!(updated, ["asm/bench.sc", "drawings/bracket-dwg.sc", "drawings/parts-dwg.sc"]);
    assert!(report.failed.is_empty());
    let drawn = |path: &str| -> Vec<String> {
        scformat::read_file(dir.path().join(path)).unwrap().drawing_sources().map(|s| s.path.clone()).collect()
    };
    assert_eq!(drawn("drawings/parts-dwg.sc"), ["../parts/old/bracket.sc", "../parts/plate.sc"]);
    assert_eq!(drawn("drawings/bracket-dwg.sc"), ["../parts/old/bracket.sc"]);
    assert_eq!(vault.history("drawings/parts-dwg.sc").unwrap()[0].comment, "Link to parts/old/bracket.sc updated (moved from parts/bracket.sc)");

    // A design holding drawings, moved: its sources start from its new folder.
    vault.move_to_folder("drawings/parts-dwg.sc", "").unwrap();
    assert_eq!(drawn("parts-dwg.sc"), ["parts/old/bracket.sc", "parts/plate.sc"]);
    assert!(vault.scan().unwrap().into_iter().all(|e| e.status == Status::Current), "every edit is checked in");
}

/// The 0.51 vault with the assembly signed in SolidCraft (`asm/bench-signed.sc` as `asm/bench.sc`).
fn signed_vault() -> (tempfile::TempDir, Vault) {
    let (dir, mut vault) = solidcraft_051_vault();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc051");
    fs::copy(fixtures.join("asm/bench-signed.sc"), dir.path().join("asm/bench.sc")).unwrap();
    vault.check_in("asm/bench.sc", "Signed in SolidCraft").unwrap();
    assert!(vault.signed_as_is("asm/bench.sc"));
    (dir, vault)
}

/// The PDM can't sign: a change to a design signed as it is would leave the signature covering
/// only the version before, so it is refused unless asked for.
#[test]
fn a_signed_designs_properties_change_only_when_asked_to() {
    let (dir, mut vault) = signed_vault();
    let before = fs::read(dir.path().join("asm/bench.sc")).unwrap();
    let error = vault.edit_properties("asm/bench.sc", None, &[("description", Some("Bench, 2 m"))]).unwrap_err();
    assert!(matches!(&error, vault::Error::Signed(p) if p == &["asm/bench.sc"]), "{error}");
    assert!(error.to_string().starts_with("asm/bench.sc is signed in SolidCraft, and the PDM can't sign"), "{error}");
    assert_eq!(fs::read(dir.path().join("asm/bench.sc")).unwrap(), before, "untouched");
    // Nothing to change: no harm to the signature, no refusal.
    vault.edit_properties("asm/bench.sc", None, &[("description", Some("Bench"))]).unwrap();
    assert!(vault.signed_as_is("asm/bench.sc"));

    vault.edit_properties_with("asm/bench.sc", None, &[("description", Some("Bench, 2 m"))], vault::Signed::Unsign).unwrap();
    let signature = scformat::read_file(dir.path().join("asm/bench.sc")).unwrap().signature.unwrap();
    assert_eq!((signature.records, signature.covers), (1, false), "signed before, not covering this");
    // Not covering any more: nothing left to protect.
    vault.edit_properties("asm/bench.sc", None, &[("description", Some("Bench, 3 m"))]).unwrap();
}

#[test]
fn releasing_a_signed_design_keeps_its_signature_or_writes_the_revision_as_asked() {
    let (dir, mut vault) = signed_vault();
    // It says revision A already (set in SolidCraft before signing): releasing A changes nothing.
    let a = vault.release_as("asm/bench.sc", "A", "").unwrap();
    assert!(vault.signed_as_is("asm/bench.sc"));
    vault.revise("asm/bench.sc").unwrap();

    let before = fs::read(dir.path().join("asm/bench.sc")).unwrap();
    assert!(matches!(vault.release_as("asm/bench.sc", "B", ""), Err(vault::Error::Signed(_))));
    assert_eq!(vault.lifecycle("asm/bench.sc").unwrap().releases.len(), 1, "no release recorded");
    let b = vault.release_with("asm/bench.sc", "B", "", vault::Signed::Keep).unwrap();
    assert_eq!((b.revision.as_str(), b.version), ("B", a.version), "the same version, released as B");
    assert_eq!(fs::read(dir.path().join("asm/bench.sc")).unwrap(), before, "the file keeps its signature");

    vault.revise("asm/bench.sc").unwrap();
    let c = vault.release_with("asm/bench.sc", "C", "", vault::Signed::Unsign).unwrap();
    assert_eq!(scformat::read_file(dir.path().join("asm/bench.sc")).unwrap().metadata.revision.as_deref(), Some("C"));
    assert!(!vault.signed_as_is("asm/bench.sc"));
    assert_eq!(c.version, b.version + 1);
}

/// Bringing link fingerprints up to date is the PDM's own idea: a signed assembly is left as it
/// is, and named, for Update Links in SolidCraft.
#[test]
fn a_signed_assembly_keeps_its_links_as_signed_when_a_part_changes() {
    let (dir, mut vault) = signed_vault();
    let before = fs::read(dir.path().join("asm/bench.sc")).unwrap();
    vault.release_as("parts/plate.sc", "B", "").unwrap();
    assert!(vault.take_link_updates().is_empty());
    assert_eq!(vault.take_left_signed(), ["asm/bench.sc"]);
    assert!(vault.take_left_signed().is_empty(), "taken");
    assert_eq!(fs::read(dir.path().join("asm/bench.sc")).unwrap(), before);
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc")[0], ("../parts/plate.sc".into(), false), "SolidCraft shows it changed");
}

#[test]
fn a_move_that_would_change_a_signed_design_asks_first() {
    let (dir, mut vault) = signed_vault();
    let error = vault.move_to_folder("parts/plate.sc", "parts/old").unwrap_err();
    assert!(matches!(&error, vault::Error::Signed(p) if p == &["asm/bench.sc"]), "{error}");
    assert!(dir.path().join("parts/plate.sc").exists(), "nothing moved");

    let report = vault.move_to_folder_with("parts/plate.sc", "parts/old", vault::Signed::Unsign).unwrap();
    assert!(report.updated.iter().any(|u| u.path == "asm/bench.sc"));
    assert_eq!(fingerprints(dir.path(), "asm/bench.sc")[0], ("../parts/old/plate.sc".into(), true));
    assert!(!vault.signed_as_is("asm/bench.sc"));
}

/// A vault holding the designs SolidCraft 0.65 saved (scformat's `tests/fixtures/sc065`), checked in.
fn solidcraft_065_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scformat/tests/fixtures/sc065");
    for file in ["parts/plate.sc", "parts/bracket.sc", "parts/pin.sc", "asm/unit.sc", "asm/line.sc", "asm/fixture.sc"] {
        let to = dir.path().join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixtures.join(file), to).unwrap();
    }
    let mut vault = Vault::init(dir.path()).unwrap();
    for e in vault.scan().unwrap() {
        vault.check_in(&e.path, "v1").unwrap();
    }
    (dir, vault)
}

/// SolidCraft 0.54 and later keep a link's fingerprint as `content-v1:`; the PDM brings those up to
/// date as it does whole-file ones, in their form, through a linked subassembly too.
#[test]
fn content_fingerprints_are_brought_up_to_date_through_linked_subassemblies() {
    let (dir, mut vault) = solidcraft_065_vault();
    let fresh = |path: &str| fingerprints(dir.path(), path).into_iter().all(|(_, current)| current);
    assert!(fresh("asm/unit.sc") && fresh("asm/line.sc") && fresh("asm/fixture.sc"), "SolidCraft saved them up to date");
    vault.edit_properties("parts/bracket.sc", None, &[("description", Some("Bracket, galvanised"))]).unwrap();
    let mut updated: Vec<String> = vault.take_link_updates().into_iter().map(|u| u.path).collect();
    updated.sort();
    assert_eq!(updated, ["asm/fixture.sc", "asm/line.sc", "asm/unit.sc"]);
    assert!(fresh("asm/unit.sc") && fresh("asm/line.sc") && fresh("asm/fixture.sc"));
    for path in ["asm/unit.sc", "asm/line.sc", "asm/fixture.sc"] {
        let info = scformat::read_file(dir.path().join(path)).unwrap();
        assert!(info.links.iter().all(|l| l.file_sha256.as_deref().is_some_and(|f| f.starts_with("content-v1:"))), "{path} keeps the form");
    }
    // The unit's bracket took the new description, as Update Links would.
    let unit = scformat::read_file(dir.path().join("asm/unit.sc")).unwrap();
    let bracket = unit.components.iter().find(|c| c.name == "bracket").unwrap();
    assert_eq!(bracket.metadata.description.as_deref(), Some("Bracket, galvanised"));
}

/// A part number typed in the PDM ends the expression it followed (SolidCraft 0.55), as typing one
/// in SolidCraft does; other edits keep it.
#[test]
fn typing_a_part_number_ends_its_expression() {
    let (dir, mut vault) = solidcraft_065_vault();
    let read = || scformat::read_file(dir.path().join("parts/bracket.sc")).unwrap().metadata;
    assert_eq!(read().part_number_expression.as_deref(), Some("'BR-' + number(k, 0)"));
    vault.edit_properties("parts/bracket.sc", None, &[("part_number", Some("BR-200")), ("description", Some("Bracket, galvanised"))]).unwrap();
    assert!(read().part_number_expression.is_some(), "the same part number changes nothing");
    vault.edit_properties("parts/bracket.sc", None, &[("part_number", Some("BR-300"))]).unwrap();
    let m = read();
    assert_eq!((m.part_number.as_deref(), m.part_number_expression), (Some("BR-300"), None));
}

/// Moving a design takes the files its saves also write (SolidCraft 0.62's Also save as) along.
#[test]
fn moving_a_design_takes_its_also_save_as_files_along() {
    let (dir, mut vault) = solidcraft_065_vault();
    // plate.sc saves an STL beside it; a 3MF of the same name isn't one of its exports.
    fs::write(dir.path().join("parts/plate.stl"), b"solid plate").unwrap();
    fs::write(dir.path().join("parts/plate.3mf"), b"not ours").unwrap();
    vault.rename("parts/plate.sc", "parts/base.sc").unwrap();
    assert_eq!(fs::read(dir.path().join("parts/base.stl")).unwrap(), b"solid plate");
    assert!(!dir.path().join("parts/plate.stl").exists());
    assert!(dir.path().join("parts/plate.3mf").exists() && !dir.path().join("parts/base.3mf").exists());
    // Into a folder where the name is taken: that one stays.
    fs::create_dir_all(dir.path().join("old")).unwrap();
    fs::write(dir.path().join("old/base.stl"), b"someone else's").unwrap();
    vault.move_to_folder("parts/base.sc", "old").unwrap();
    assert_eq!(fs::read(dir.path().join("old/base.stl")).unwrap(), b"someone else's");
    assert_eq!(fs::read(dir.path().join("parts/base.stl")).unwrap(), b"solid plate");
}

/// What the PDM writes into assemblies after editing their parts is what SolidCraft's own Update
/// Links would write: SolidCraft 0.65 finds every link current and Update Links changes nothing,
/// through a linked subassembly and a plain JSON part. Runs only when `SOLIDCRAFT_CLI` names
/// SolidCraft's command line program (0.65 or later).
#[test]
fn solidcraft_065_finds_the_links_the_pdm_brought_up_to_date_current() {
    let Ok(cli) = std::env::var("SOLIDCRAFT_CLI") else {
        eprintln!("SOLIDCRAFT_CLI not set: skipped");
        return;
    };
    let (dir, mut vault) = solidcraft_065_vault();
    vault.edit_properties("parts/bracket.sc", None, &[("description", Some("Bracket, galvanised"))]).unwrap();
    vault.edit_properties("parts/pin.sc", None, &[("revision", Some("C"))]).unwrap();
    vault.rename("parts/pin.sc", "parts/pins/pin.sc").unwrap();
    for design in ["asm/unit.sc", "asm/line.sc", "asm/fixture.sc"] {
        let file = dir.path().join(design);
        let script = dir.path().join("links.json");
        let results = dir.path().join("results.json");
        let commands = serde_json::json!({"commands": [
            {"command": "component.links", "params": {}},
            {"command": "component.update_links", "params": {}},
        ]});
        fs::write(&script, commands.to_string()).unwrap();
        let out = std::process::Command::new(&cli)
            .arg("run")
            .arg(&script)
            .arg("--in")
            .arg(&file)
            .arg("--results")
            .arg("--json-out")
            .arg(&results)
            .arg("--quiet")
            .output()
            .unwrap();
        assert!(out.status.success(), "{design}: {}", String::from_utf8_lossy(&out.stderr));
        let report: serde_json::Value = serde_json::from_slice(&fs::read(&results).unwrap()).unwrap();
        let changed: Vec<&serde_json::Value> = report[0]["links"].as_array().unwrap().iter().filter(|l| l["changed"] != false).collect();
        assert!(changed.is_empty(), "{design}: SolidCraft shows {changed:?} as changed");
        assert_eq!(report[1]["updated"], serde_json::json!([]), "{design}: Update Links still had work: {}", report[1]);
    }
}

#[test]
fn check_in_indexes_and_updates_extended_metadata() {
    let (dir, mut vault) = setup();
    let v1_json = r#"{
        "format": "solidcraft/92",
        "name": "Bracket",
        "metadata": {
            "part_number": "BRK-1",
            "revision": "A",
            "description": "Wall mounting bracket",
            "project": "Frame",
            "author": "Ada",
            "organization": "Acme",
            "license": "MIT",
            "step.properties": {
                "material": "6061-T6",
                "finish": "Anodized"
            }
        },
        "materials": {
            "Body1": "Aluminum 6061"
        }
    }"#;
    fs::write(dir.path().join("enclosure/bracket.sc"), v1_json).unwrap();
    let v1 = vault.check_in("enclosure/bracket.sc", "v1").unwrap();
    assert_eq!(v1.description.as_deref(), Some("Wall mounting bracket"));
    assert_eq!(v1.project.as_deref(), Some("Frame"));
    assert_eq!(v1.design_author.as_deref(), Some("Ada"));
    assert_eq!(v1.organization.as_deref(), Some("Acme"));
    assert_eq!(v1.license.as_deref(), Some("MIT"));
    assert_eq!(v1.materials, ["Aluminum 6061"]);
    assert_eq!(v1.properties.get("material").map(String::as_str), Some("6061-T6"));
    assert_eq!(v1.properties.get("finish").map(String::as_str), Some("Anodized"));

    let v2_json = r#"{
        "format": "solidcraft/92",
        "name": "Bracket",
        "metadata": {
            "part_number": "BRK-1",
            "revision": "B",
            "description": "Heavy duty steel bracket",
            "project": "Frame v2",
            "step.properties": {
                "material": "304 Stainless"
            }
        },
        "materials": {
            "Body1": "Steel 304"
        }
    }"#;
    fs::write(dir.path().join("enclosure/bracket.sc"), v2_json).unwrap();
    vault.check_in("enclosure/bracket.sc", "v2").unwrap();

    let history = vault.history("enclosure/bracket.sc").unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].description.as_deref(), Some("Heavy duty steel bracket"));
    assert_eq!(history[0].project.as_deref(), Some("Frame v2"));
    assert_eq!(history[0].design_author, None);
    assert_eq!(history[0].materials, ["Steel 304"]);
    assert_eq!(history[0].properties.get("material").map(String::as_str), Some("304 Stainless"));
    assert_eq!(history[1].materials, ["Aluminum 6061"]);

    // Schema 5 vaults upgrade cleanly and keep older rows readable with empty extended metadata.
    drop(vault);
    let db = rusqlite::Connection::open(dir.path().join(".pdm/vault.db")).unwrap();
    db.execute_batch(
        "ALTER TABLE versions DROP COLUMN description; ALTER TABLE versions DROP COLUMN project; ALTER TABLE versions DROP COLUMN design_author; ALTER TABLE versions DROP COLUMN organization; ALTER TABLE versions DROP COLUMN license; ALTER TABLE versions DROP COLUMN materials; ALTER TABLE versions DROP COLUMN properties; PRAGMA user_version = 5;",
    )
    .unwrap();
    drop(db);
    let vault = Vault::open(dir.path()).unwrap();
    let upgraded = vault.history("enclosure/bracket.sc").unwrap();
    assert_eq!(upgraded.len(), 2);
    assert!(upgraded[0].materials.is_empty());
    assert!(upgraded[0].properties.is_empty());
}
