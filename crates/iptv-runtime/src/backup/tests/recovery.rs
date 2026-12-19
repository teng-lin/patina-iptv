//! What the backup code does when a restore or a recovery was interrupted or
//! cannot proceed: every state a crash can leave on disk, the rules about what
//! is kept, and the small rules that decide them. Synthetic data only.

use super::*;

fn ports_at(root: &Path) -> crate::Ports {
    let mut ports = crate::Ports::for_tests();
    ports.directory = root.to_owned();
    ports
}

fn activate_at(root: &Path) -> Result<()> {
    crate::backup::activate(&ports_at(root), root)
}

/// A library under `root` holding one playlist called `name`.
fn library(root: &Path, name: &str) {
    fs::create_dir_all(root).unwrap();
    let mut store = Store::open(root.join("iptv.sqlite")).unwrap();
    store
        .add_source(&Source {
            name: name.into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new("http://example.test/generated.m3u"),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
}

fn database_bytes(root: &Path) -> Vec<u8> {
    fs::read(root.join("iptv.sqlite")).unwrap()
}

fn first_source(root: &Path) -> String {
    Store::open(root.join("iptv.sqlite"))
        .unwrap()
        .sources()
        .unwrap()[0]
        .name
        .clone()
}

/// `root` with a library and a valid restore staged for it, whose own library
/// holds a playlist called `restored`.
fn with_pending(directory: &Path, current: &str, restored: &str) -> PathBuf {
    let root = directory.join("live");
    seed(&root, current);
    let other = directory.join("other");
    seed(&other, restored);
    let archive = directory.join("generated.ptn");
    export(&other, &archive, &Settings::new().to_json_string()).unwrap();
    stage(&root, &mut File::open(archive).unwrap()).unwrap();
    root
}

/// A set-aside library as `recovered/<name>` holds it.
fn slot(root: &Path, name: &str, library_name: &str) -> PathBuf {
    let slot = root.join("recovered").join(name);
    library(&slot, library_name);
    slot
}

#[test]
fn generated_staging_names_need_the_prefix_a_known_extension_and_a_numeric_id() {
    let named = |name| is_generated_document_name(name, "backup-export-");
    assert!(named("backup-export-12.ptn"));
    assert!(named("backup-export-0.patinabackup"));
    assert!(!named("backup-export-.ptn"), "an id is required");
    assert!(!named("backup-export-1a.ptn"), "the id is digits only");
    assert!(!named("backup-export-1.zip"), "an unknown extension");
    assert!(!named("backup-import-1.ptn"), "another prefix");
    assert!(!named("export-1.ptn"));
}

#[test]
fn a_report_gives_the_user_the_message_and_none_of_the_cause() {
    let error = Error::new(
        "Could not read backup files",
        std::io::Error::from(io::ErrorKind::NotFound),
    );
    assert_eq!(report("export", error), "Could not read backup files");
}

#[test]
fn startup_removes_abandoned_backup_work_of_this_root_whatever_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("synthetic");
    fs::create_dir(&root).unwrap();
    let stale_file = sibling(&root, "backup-work-9-1");
    fs::write(&stale_file, b"synthetic").unwrap();
    let longer_name = dir.path().join("synthetic.backup-workshop");
    fs::write(&longer_name, b"synthetic").unwrap();
    activate_at(&root).unwrap();
    assert!(!stale_file.exists(), "a file is abandoned work too");
    assert!(longer_name.exists(), "another root's work is not ours");
}

#[cfg(unix)]
#[test]
fn an_export_refuses_a_linked_application_file_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated");
    let outside = dir.path().join("outside.json");
    fs::write(&outside, b"[]").unwrap();
    let history = root.join("search-history.json");
    fs::remove_file(&history).unwrap();
    std::os::unix::fs::symlink(&outside, &history).unwrap();
    let archive = dir.path().join("saved.ptn");
    let error = export(&root, &archive, &Settings::new().to_json_string()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Linked application files cannot be backed up"
    );
    assert!(!archive.exists());
}

#[test]
fn a_failed_export_leaves_neither_a_partial_file_nor_the_file_it_would_replace() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated");
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    // The destination is a directory: the file is written, then cannot be
    // moved into place.
    let taken = out.join("taken");
    fs::create_dir(&taken).unwrap();
    let error = export(&root, &taken, &Settings::new().to_json_string()).unwrap_err();
    assert_eq!(error.message(), "Could not save the backup file");
    let left: Vec<_> = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["taken"], "the half-written file is removed");
    assert!(taken.is_dir());
}

#[test]
fn an_archive_with_bytes_after_its_last_file_is_damaged_and_keeps_the_pending_restore() {
    let dir = tempfile::tempdir().unwrap();
    let root = with_pending(dir.path(), "Generated current", "Generated restored");
    let pending = sibling(&root, "restore-pending").join("iptv.sqlite");
    let before = fs::read(&pending).unwrap();
    let archive = dir.path().join("again.ptn");
    export(&root, &archive, &Settings::new().to_json_string()).unwrap();
    let mut bytes = fs::read(archive).unwrap();
    bytes.push(0);
    let error = stage(&root, &mut bytes.as_slice()).unwrap_err();
    assert_eq!(error.message(), "Backup has unexpected trailing data");
    assert_eq!(error.rejection(), Some(Rejection::Damaged));
    assert_eq!(fs::read(pending).unwrap(), before);
}

#[test]
fn an_archive_library_naming_a_playlist_file_outside_its_root_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated");
    let crafted = dir.path().join("crafted");
    library(&crafted, "Generated crafted");
    {
        let mut store = Store::open(crafted.join("iptv.sqlite")).unwrap();
        let id = store.sources().unwrap()[0].id;
        let mut source = store.source(id).unwrap().unwrap().source;
        let SourceConfig::M3u(config) = &mut source.config else {
            unreachable!()
        };
        config.location = SecretUrl::new("/elsewhere/list.m3u");
        store.update_source(id, &source).unwrap();
    }
    let snapshot = dir.path().join("crafted.sqlite");
    Store::open(crafted.join("iptv.sqlite"))
        .unwrap()
        .snapshot_to(&snapshot)
        .unwrap();
    let archive = packed(vec![
        ("iptv.sqlite", fs::read(snapshot).unwrap()),
        (
            "settings.json",
            Settings::new().to_json_string().into_bytes(),
        ),
    ]);
    let error = stage(&root, &mut archive.as_slice()).unwrap_err();
    assert_eq!(
        error.message(),
        "Backup contains unavailable local playlist files"
    );
    assert_eq!(error.rejection(), Some(Rejection::Damaged));
    assert!(!sibling(&root, "restore-pending").exists());
}

#[test]
fn a_structured_file_must_be_a_regular_readable_text_file_within_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let small = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let channel = small("last_channel", b"generated-key");
    assert_eq!(
        read_small_file(&channel, "last_channel").unwrap(),
        "generated-key"
    );
    let big = small("big", &vec![b'a'; (64 << 10) + 1]);
    let error = read_small_file(&big, "last_channel").unwrap_err();
    assert_eq!(error.message(), "Backup structured entry is too large");
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let error = read_small_file(&folder, "settings.json").unwrap_err();
    assert_eq!(
        error.message(),
        "Backup structured entry is not a regular file"
    );
    let binary = small("binary", &[0xff, 0xfe, 0x00]);
    let error = read_small_file(&binary, "settings.json").unwrap_err();
    assert_eq!(error.message(), "Could not read backup settings");
    assert_eq!(error.rejection(), Some(Rejection::Damaged));
}

#[test]
fn a_restore_that_cannot_be_scheduled_puts_the_older_pending_restore_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = with_pending(dir.path(), "Generated current", "Generated older");
    let pending = sibling(&root, "restore-pending");
    let before = fs::read(pending.join("iptv.sqlite")).unwrap();
    let error = publish_staged_path(&root, &dir.path().join("not-staged")).unwrap_err();
    assert_eq!(error.message(), "Could not schedule the restore");
    assert_eq!(fs::read(pending.join("iptv.sqlite")).unwrap(), before);
    assert!(!sibling(&root, "restore-replaced").exists());
}

#[test]
fn a_replaced_restore_is_dropped_when_the_newer_pending_one_exists() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    let pending = sibling(&root, "restore-pending");
    let replaced = sibling(&root, "restore-replaced");
    for (tree, text) in [(&pending, "newer"), (&replaced, "older")] {
        fs::create_dir(tree).unwrap();
        fs::write(tree.join("marker"), text).unwrap();
    }
    recover_replacement(&root).unwrap();
    assert!(!replaced.exists(), "the older one cannot come back");
    assert_eq!(fs::read_to_string(pending.join("marker")).unwrap(), "newer");
}

#[cfg(unix)]
#[test]
fn locking_storage_reports_a_lock_it_cannot_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir(&root).unwrap();
    // The lock is never followed to somewhere else.
    std::os::unix::fs::symlink(
        dir.path().join("elsewhere"),
        sibling(&root, "instance-lock"),
    )
    .unwrap();
    let error = lock(&root).unwrap_err();
    assert_eq!(
        error.message(),
        "Could not open the application storage lock"
    );
}

#[test]
fn only_a_complete_marker_names_what_an_interrupted_recovery_was_doing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    slot(&root, "20260101-000000Z", "Generated kept");
    fs::create_dir_all(root.join("recovered/empty-slot")).unwrap();
    let marker = sibling(&root, "restore-corrupt-active");
    let read = |text: &str| {
        fs::write(&marker, text).unwrap();
        read_active_marker(&root, &marker)
    };
    assert!(read("").is_none());
    assert!(read("  \n").is_none());
    assert!(read("rollback:").is_none(), "a rollback names its slot");
    assert!(matches!(
        read("rollback:20260101-000000Z\n"),
        Some(ActiveMarker::Rollback(path)) if path == root.join("recovered/20260101-000000Z")
    ));
    assert!(matches!(
        read("20260101-000000Z"),
        Some(ActiveMarker::Commit(path)) if path == root.join("recovered/20260101-000000Z")
    ));
    assert!(
        read("empty-slot").is_none(),
        "a slot without its library is no commit"
    );
    fs::remove_file(&marker).unwrap();
    assert!(read_active_marker(&root, &marker).is_none());
}

#[test]
fn the_latest_set_aside_library_is_the_marked_one_else_the_newest_that_has_a_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    let recovered = root.join("recovered");
    assert_eq!(latest_recovered_slot(&root), None);
    slot(&root, "20260101-000000Z", "older");
    let newest = slot(&root, "20260301-000000Z", "newest");
    fs::create_dir_all(recovered.join("20260401-000000Z")).unwrap();
    fs::write(recovered.join("20260501-000000Z"), b"a file").unwrap();
    assert_eq!(
        latest_recovered_slot(&root),
        Some(newest.clone()),
        "neither a folder without a library nor a file counts"
    );
    let marked = recovered.join("20260101-000000Z");
    fs::write(recovered.join(".latest"), "20260101-000000Z\n").unwrap();
    assert_eq!(latest_recovered_slot(&root), Some(marked));
    fs::write(recovered.join(".latest"), "20260401-000000Z").unwrap();
    assert_eq!(
        latest_recovered_slot(&root),
        Some(newest),
        "a marker naming a slot without a library is ignored"
    );
}

#[test]
fn a_new_set_aside_folder_never_reuses_a_name_taken_in_the_same_second() {
    let dir = tempfile::tempdir().unwrap();
    let recovered = dir.path().join("recovered");
    assert_eq!(next_slot_attempt_for_prefix(&recovered, "20260101"), 0);
    fs::create_dir(&recovered).unwrap();
    assert_eq!(next_slot_attempt_for_prefix(&recovered, "20260101"), 0);
    fs::create_dir(recovered.join("20260101")).unwrap();
    assert_eq!(next_slot_attempt_for_prefix(&recovered, "20260101"), 1);
    fs::create_dir(recovered.join("20260101-0003")).unwrap();
    fs::create_dir(recovered.join("20260101-note")).unwrap();
    fs::create_dir(recovered.join("20260202-0009")).unwrap();
    assert_eq!(next_slot_attempt_for_prefix(&recovered, "20260101"), 4);
}

#[test]
fn pruning_keeps_the_newest_copies_counts_the_kept_one_and_clears_an_emptied_slot() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    let recovered = root.join("recovered");
    let names = ["20260101", "20260102", "20260103", "20260104"];
    for name in names {
        slot(&root, name, name);
    }
    // A crash after the folder was made and before its library moved.
    let hollow = recovered.join("20260105");
    fs::create_dir_all(&hollow).unwrap();
    fs::write(hollow.join("README.txt"), b"generated").unwrap();
    // Not a folder of ours: left alone.
    fs::write(recovered.join("note.txt"), b"generated").unwrap();
    prune_recovered_copies(&recovered, 3, None);
    assert!(!hollow.exists(), "the empty folder is cleared");
    assert!(recovered.join("note.txt").exists());
    assert!(!recovered.join("20260101").exists());
    for kept in &names[1..] {
        assert!(recovered.join(kept).exists(), "{kept}");
    }
    // The one just set aside counts toward the limit.
    let preserved = recovered.join("20260102");
    prune_recovered_copies(&recovered, 2, Some(&preserved));
    assert!(preserved.exists());
    assert!(!recovered.join("20260103").exists());
    assert!(recovered.join("20260104").exists());
    // A folder that cannot be listed is not an error.
    prune_recovered_copies(&dir.path().join("none"), 3, None);
}

#[test]
fn rolling_a_set_aside_back_restores_the_companions_before_the_library_and_never_replaces_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir_all(&root).unwrap();
    let aside = slot(&root, "20260101", "Generated aside");
    for suffix in ["-wal", "-shm", "-journal"] {
        fs::write(aside.join(format!("iptv.sqlite{suffix}")), suffix).unwrap();
    }
    fs::create_dir(aside.join("playlists")).unwrap();
    fs::write(aside.join("README.txt"), b"generated").unwrap();
    // A sidecar that is already there stays; the library is back by name.
    fs::write(root.join("iptv.sqlite-shm"), b"current").unwrap();
    let database = root.join("iptv.sqlite");
    let original = database_bytes(&aside);
    rollback_set_aside(&database, &aside).unwrap();
    assert_eq!(database_bytes(&root), original);
    assert_eq!(fs::read(root.join("iptv.sqlite-wal")).unwrap(), b"-wal");
    assert_eq!(fs::read(root.join("iptv.sqlite-shm")).unwrap(), b"current");
    assert_eq!(
        fs::read(root.join("iptv.sqlite-journal")).unwrap(),
        b"-journal"
    );
    assert!(root.join("playlists").is_dir());
    assert!(!aside.join("iptv.sqlite").exists());
    assert!(
        aside.join("iptv.sqlite-shm").exists(),
        "what could not move stays, and so does its folder"
    );

    // With a live library there, nothing moves.
    let other = slot(&root, "20260102", "Generated other");
    rollback_set_aside(&database, &other).unwrap();
    assert_eq!(database_bytes(&root), original);
    assert!(other.join("iptv.sqlite").is_file());
}

#[test]
fn a_set_aside_that_fails_before_the_move_leaves_the_library_and_no_marker() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    library(&root, "Generated damaged");
    let ports = ports_at(&root);
    let database = root.join("iptv.sqlite");
    let original = database_bytes(&root);
    // The folder it was to move into was never made.
    let missing = root.join("recovered/20260101");
    assert!(move_corrupt_files_into_slot(&ports, &database, &missing, true).is_err());
    assert_eq!(database_bytes(&root), original);
    assert!(!root.join("recovered/.latest").exists());
    assert!(!missing.exists());

    // The library cannot be moved, after the notes about it were written.
    let aside = root.join("recovered/20260102");
    fs::create_dir_all(&aside).unwrap();
    let absent = root.join("absent.sqlite");
    assert!(move_corrupt_files_into_slot(&ports, &absent, &aside, true).is_err());
    assert!(!root.join("recovered/.latest").exists(), "no marker");
    assert!(!aside.join("README.txt").exists(), "no note");
    assert!(!aside.exists(), "the folder made for it goes");
    assert_eq!(database_bytes(&root), original);
}

#[cfg(unix)]
#[test]
fn a_set_aside_that_cannot_move_a_companion_puts_the_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    library(&root, "Generated damaged");
    fs::write(root.join("iptv.sqlite-wal"), b"damaged-wal").unwrap();
    let original = database_bytes(&root);
    let ports = ports_at(&root);
    let aside = root.join("recovered/20260101");
    fs::create_dir_all(&aside).unwrap();
    // A folder where the log is to go: the move fails.
    fs::create_dir_all(aside.join("iptv.sqlite-wal/occupied")).unwrap();
    let database = root.join("iptv.sqlite");
    assert!(move_corrupt_files_into_slot(&ports, &database, &aside, true).is_err());
    assert_eq!(database_bytes(&root), original);
    assert_eq!(
        fs::read(root.join("iptv.sqlite-wal")).unwrap(),
        b"damaged-wal"
    );
    assert!(
        !root.join("recovered/.latest").exists(),
        "no marker is left"
    );
}

#[cfg(unix)]
#[test]
fn a_set_aside_that_cannot_move_the_documents_puts_the_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    library(&root, "Generated damaged");
    fs::create_dir_all(root.join("playlists")).unwrap();
    fs::write(root.join("playlists/list.m3u"), b"#EXTM3U\n").unwrap();
    let original = database_bytes(&root);
    let ports = ports_at(&root);
    let aside = root.join("recovered/20260101");
    fs::create_dir_all(aside.join("playlists/occupied")).unwrap();
    let database = root.join("iptv.sqlite");
    assert!(move_corrupt_files_into_slot(&ports, &database, &aside, true).is_err());
    assert_eq!(database_bytes(&root), original);
    assert!(root.join("playlists/list.m3u").is_file());
    assert!(!root.join("recovered/.latest").exists());
}

#[test]
fn an_interrupted_set_aside_finishes_moving_the_documents_and_never_overwrites_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir_all(root.join("playlists")).unwrap();
    fs::write(root.join("playlists/list.m3u"), b"left behind").unwrap();
    fs::write(root.join("iptv.sqlite-wal"), b"left behind wal").unwrap();
    let aside = slot(&root, "20260101", "Generated aside");
    fs::write(aside.join("iptv.sqlite-wal"), b"first wal").unwrap();
    let database = root.join("iptv.sqlite");
    finish_interrupted_sidecar_recovery(&root, &database).unwrap();
    assert!(!root.join("playlists").exists());
    assert_eq!(
        fs::read(aside.join("playlists/list.m3u")).unwrap(),
        b"left behind"
    );
    assert_eq!(
        fs::read(aside.join("iptv.sqlite-wal")).unwrap(),
        b"first wal"
    );
    assert_eq!(
        fs::read(aside.join("iptv.sqlite.orphan-wal")).unwrap(),
        b"left behind wal"
    );

    // A second leftover meets the documents already moved.
    fs::create_dir_all(root.join("playlists")).unwrap();
    fs::write(root.join("playlists/more.m3u"), b"second").unwrap();
    finish_interrupted_sidecar_recovery(&root, &database).unwrap();
    assert_eq!(
        fs::read(aside.join("playlists.orphan/more.m3u")).unwrap(),
        b"second"
    );
    assert!(aside.join("playlists/list.m3u").is_file());
}

#[test]
fn an_interrupted_recovery_marker_goes_once_its_slot_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir_all(&root).unwrap();
    let aside = slot(&root, "20260101", "Generated aside");
    let marker = root.join("recovered/.latest");
    fs::write(&marker, "20260101").unwrap();
    finish_interrupted_sidecar_recovery(&root, &root.join("iptv.sqlite")).unwrap();
    assert!(!marker.exists());
    assert!(aside.join("iptv.sqlite").is_file());
}

/// A restore that was published for a recovery whose own set-aside still stands:
/// `restore-corrupt-active` names the slot, the root has no library.
fn interrupted_recovery(directory: &Path) -> (PathBuf, PathBuf) {
    let root = with_pending(directory, "Generated damaged", "Generated restored");
    let aside = slot(&root, "20260101", "Generated damaged");
    fs::remove_file(root.join("iptv.sqlite")).unwrap();
    fs::write(sibling(&root, "restore-corrupt-active"), "20260101").unwrap();
    (root, aside)
}

#[test]
fn a_recovery_interrupted_before_its_restore_is_scheduled_gives_the_damaged_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let (root, aside) = interrupted_recovery(dir.path());
    let marker = sibling(&root, "restore-corrupt-active");
    let pending = sibling(&root, "restore-pending");
    let prior = sibling(&root, "restore-prior");
    let original = database_bytes(&aside);
    // An earlier pending restore was set aside for it.
    fs::rename(&pending, &prior).unwrap();
    activate_at(&root).unwrap();
    assert_eq!(database_bytes(&root), original);
    assert!(!aside.exists());
    assert!(!marker.exists());
    assert!(pending.exists(), "the earlier pending restore is back");
    assert!(!prior.exists());
}

#[test]
fn a_recovery_that_names_no_library_to_give_back_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir_all(&root).unwrap();
    let marker = sibling(&root, "restore-corrupt-active");
    fs::write(&marker, "20260101").unwrap();
    let error = activate_at(&root).unwrap_err();
    assert_eq!(error.message(), "Could not move the damaged library aside");
    assert!(marker.exists());
}

#[test]
fn a_rolled_back_recovery_with_a_live_library_hands_the_earlier_pending_restore_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated live");
    let marker = sibling(&root, "restore-corrupt-active");
    let prior = sibling(&root, "restore-prior");
    let staged = sibling(&root, "restore-corrupt-staged");
    let pending = sibling(&root, "restore-pending");
    for tree in [&prior, &staged] {
        fs::create_dir(tree).unwrap();
        fs::write(tree.join("marker"), "generated").unwrap();
    }
    fs::write(&marker, "rollback:20260101").unwrap();
    activate_at(&root).unwrap();
    assert!(!marker.exists());
    assert!(!staged.exists(), "the staged copy is dropped");
    assert!(!prior.exists());
    assert_eq!(
        fs::read_to_string(pending.join("marker")).unwrap(),
        "generated"
    );
    assert_eq!(first_source(&root), "Generated live");
}

#[test]
fn a_rolled_back_recovery_with_no_library_restores_the_set_aside_one_and_the_earlier_restore() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    fs::create_dir_all(&root).unwrap();
    let aside = slot(&root, "20260101", "Generated aside");
    fs::write(aside.join("iptv.sqlite-wal"), b"aside wal").unwrap();
    let original = database_bytes(&aside);
    let marker = sibling(&root, "restore-corrupt-active");
    let prior = sibling(&root, "restore-prior");
    let staged = sibling(&root, "restore-corrupt-staged");
    let pending = sibling(&root, "restore-pending");
    for tree in [&prior, &staged, &pending] {
        fs::create_dir(tree).unwrap();
    }
    fs::write(prior.join("marker"), "earlier").unwrap();
    fs::write(pending.join("marker"), "failed attempt").unwrap();
    fs::write(&marker, "rollback:20260101").unwrap();
    activate_at(&root).unwrap();
    assert_eq!(database_bytes(&root), original);
    assert_eq!(
        fs::read(root.join("iptv.sqlite-wal")).unwrap(),
        b"aside wal"
    );
    assert!(!staged.exists());
    assert!(!marker.exists());
    assert_eq!(
        fs::read_to_string(pending.join("marker")).unwrap(),
        "earlier",
        "the failed attempt is dropped for the earlier restore"
    );
}

#[test]
fn an_earlier_pending_restore_resumes_when_the_storage_has_no_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = with_pending(dir.path(), "Generated damaged", "Generated restored");
    fs::remove_file(root.join("iptv.sqlite")).unwrap();
    let pending = sibling(&root, "restore-pending");
    fs::rename(&pending, sibling(&root, "restore-prior")).unwrap();
    activate_at(&root).unwrap();
    assert_eq!(first_source(&root), "Generated restored");
    assert!(!sibling(&root, "restore-prior").exists());
}

/// A restore a recovery published, rejected on resuming: the damaged library
/// comes back from its slot and the restore is dropped, so the owner can
/// choose again.
fn assert_resumed_restore_rolled_back(root: &Path, aside: &Path, original: &[u8]) {
    assert_eq!(database_bytes(root), original);
    assert!(!aside.exists(), "the slot is emptied into the root");
    assert!(!sibling(root, "restore-pending").exists());
    assert!(!sibling(root, "restore-corrupt-active").exists());
}

#[test]
fn a_resumed_restore_with_settings_this_version_refuses_gives_the_damaged_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let (root, aside) = interrupted_recovery(dir.path());
    let original = database_bytes(&aside);
    let pending = sibling(&root, "restore-pending");
    fs::write(
        pending.join("settings.json"),
        format!(
            r#"{{"format":"{}","version":9999}}"#,
            iptv_settings::backup::FORMAT
        ),
    )
    .unwrap();
    let error = activate_at(&root).unwrap_err();
    assert!(matches!(
        error.rejection(),
        Some(Rejection::Settings {
            found: Some(9999),
            ..
        })
    ));
    assert_resumed_restore_rolled_back(&root, &aside, &original);
}

#[test]
fn a_resumed_restore_with_unreadable_settings_gives_the_damaged_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let (root, aside) = interrupted_recovery(dir.path());
    let original = database_bytes(&aside);
    let pending = sibling(&root, "restore-pending");
    fs::write(pending.join("settings.json"), [0xff, 0xfe, 0x00]).unwrap();
    let error = activate_at(&root).unwrap_err();
    assert_eq!(error.message(), "Could not read backup settings");
    assert_eq!(error.rejection(), Some(Rejection::Damaged));
    assert_resumed_restore_rolled_back(&root, &aside, &original);
}

#[test]
fn a_resumed_restore_with_an_oversized_entry_gives_the_damaged_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let (root, aside) = interrupted_recovery(dir.path());
    let original = database_bytes(&aside);
    let pending = sibling(&root, "restore-pending");
    fs::write(
        pending.join("search-history.json"),
        vec![b'a'; (1 << 20) + 1],
    )
    .unwrap();
    let error = activate_at(&root).unwrap_err();
    assert_eq!(error.message(), "Backup structured entry is too large");
    assert_resumed_restore_rolled_back(&root, &aside, &original);
}

#[test]
fn a_resumed_restore_whose_library_is_from_a_newer_version_gives_the_damaged_library_back() {
    let dir = tempfile::tempdir().unwrap();
    let (root, aside) = interrupted_recovery(dir.path());
    let original = database_bytes(&aside);
    let pending = sibling(&root, "restore-pending");
    let conn = rusqlite::Connection::open(pending.join("iptv.sqlite")).unwrap();
    conn.pragma_update(None, "user_version", iptv_store_sqlite::SCHEMA_VERSION + 1)
        .unwrap();
    drop(conn);
    let error = activate_at(&root).unwrap_err();
    assert_eq!(
        error.message(),
        "The pending backup library is invalid; current data was kept"
    );
    assert_resumed_restore_rolled_back(&root, &aside, &original);
}

#[test]
fn a_restore_goes_ahead_when_this_devices_recordings_cannot_be_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = with_pending(dir.path(), "Generated current", "Generated restored");
    // The library being replaced cannot be read for its recordings.
    fs::write(root.join("iptv.sqlite"), b"not a database").unwrap();
    activate_at(&root).unwrap();
    assert_eq!(first_source(&root), "Generated restored");
    assert!(!sibling(&root, "restore-pending").exists());
}

#[test]
fn resuming_a_recovery_tells_a_library_problem_from_every_other_failure() {
    let dir = tempfile::tempdir().unwrap();
    let root = with_pending(dir.path(), "Generated damaged", "Generated restored");
    let ports = ports_at(&root);
    let pending = sibling(&root, "restore-pending");
    // The restore's library cannot be opened: the store's own error.
    let database = fs::read(pending.join("iptv.sqlite")).unwrap();
    fs::write(pending.join("iptv.sqlite"), b"not a database").unwrap();
    let error = resume_interrupted_corrupt_restore(&ports, &root).unwrap_err();
    assert!(
        !matches!(error, iptv_store_sqlite::StoreError::Unavailable(_)),
        "{error:?}"
    );
    // Anything else is one fixed message that names no cause.
    fs::write(pending.join("iptv.sqlite"), database).unwrap();
    fs::write(pending.join("settings.json"), b"invalid settings").unwrap();
    let error = resume_interrupted_corrupt_restore(&ports, &root).unwrap_err();
    assert!(
        matches!(error, iptv_store_sqlite::StoreError::Unavailable(_)),
        "{error:?}"
    );
    // And a restore that is whole goes through.
    fs::write(
        pending.join("settings.json"),
        Settings::new().to_json_string(),
    )
    .unwrap();
    resume_interrupted_corrupt_restore(&ports, &root).unwrap();
    assert_eq!(first_source(&root), "Generated restored");
}

#[test]
fn a_recovery_without_private_storage_is_refused_before_anything_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    library(&root, "Generated damaged");
    let mut ports = ports_at(&root);
    ports.file_storage = false;
    let error = set_aside_corrupt_library(&ports).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Private app storage is unavailable"),
        "{error}"
    );
    let archive = packed(vec![]);
    let error = restore_backup_into_empty_library(&ports, &mut archive.as_slice()).unwrap_err();
    assert_eq!(error.message(), "The saved library could not be opened");
    let error =
        restore_backup_file_into_empty_library(&ports, &dir.path().join("none.ptn")).unwrap_err();
    assert!(matches!(error, RecoveryRestoreError::Store(_)));
    assert_eq!(first_source(&root), "Generated damaged");
    assert!(!root.join("recovered").exists());
}

#[test]
fn an_export_refuses_a_referenced_playlist_that_is_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated");
    let folder = root.join("playlists/generated/folder");
    fs::create_dir_all(&folder).unwrap();
    let mut store = Store::open(root.join("iptv.sqlite")).unwrap();
    let id = store.sources().unwrap()[0].id;
    let mut source = store.source(id).unwrap().unwrap().source;
    let SourceConfig::M3u(config) = &mut source.config else {
        unreachable!()
    };
    config.location = SecretUrl::new(folder.to_str().unwrap());
    store.add_source(&source).unwrap();
    drop(store);
    let archive = dir.path().join("saved.ptn");
    let error = export(&root, &archive, &Settings::new().to_json_string()).unwrap_err();
    assert_eq!(error.to_string(), "Invalid local playlist path");
    assert!(!archive.exists());
}

#[test]
fn a_restore_staged_for_an_unreadable_library_is_sealed_under_the_devices_key_before_it_is_published()
 {
    const KEY: [u8; 32] = [7; 32];
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("live");
    seed(&root, "Generated damaged");
    let other = dir.path().join("other");
    seed(&other, "Generated restored");
    let archive = dir.path().join("generated.ptn");
    export(&other, &archive, &Settings::new().to_json_string()).unwrap();
    let bytes = fs::read(archive).unwrap();
    let plaintext = |work: &Scratch| {
        let mut header = [0; 16];
        File::open(work.0.join("iptv.sqlite"))
            .unwrap()
            .read_exact(&mut header)
            .unwrap();
        &header == b"SQLite format 3\0"
    };

    // With the key, the library the restore brings is encrypted under it.
    let mut ports = ports_at(&root);
    ports.database_key =
        std::sync::Arc::new(|_| Ok(iptv_store_sqlite::DatabaseKey::from_bytes(KEY)));
    let work = stage_into_scratch_without_live_store(&ports, &mut bytes.as_slice()).unwrap();
    assert!(!plaintext(&work), "sealed");
    let sealed = Store::open_encrypted(
        work.0.join("iptv.sqlite"),
        &iptv_store_sqlite::DatabaseKey::from_bytes(KEY),
    )
    .unwrap();
    assert_eq!(sealed.sources().unwrap()[0].name, "Generated restored");
    drop(sealed);
    drop(work);

    // Without one nothing can be sealed: it stays as the archive carried it.
    let work =
        stage_into_scratch_without_live_store(&ports_at(&root), &mut bytes.as_slice()).unwrap();
    assert!(plaintext(&work));
    // Staging publishes nothing; that is the caller's step.
    assert!(!sibling(&root, "restore-pending").exists());
}
