pub mod actions;
pub mod catalog_sync;
pub mod compatibility_dictionary;
pub mod fs_guard;
pub mod naming;
pub mod public_sources;
pub mod setup;
pub mod tryon_plan;
pub mod unity_lock;
pub mod unitypackage;

use actions::{
    approve_visual_review, archive_stopped_requests, cancel_pending, dismiss_generated,
    parse_create_avatar_request_args, propose_edit, record_writer_lock_busy_events,
    recover_active_attempt, resolve_cancelled_issues, run_create_avatar, run_propose,
    save_combination_rule, validate_create_avatar_selection_ids,
};
use catalog_sync::{refresh_locked, run_background_sync};
use fs_guard::{resolve_paths, safe_rel, WriterBusy, WriterLock};
use public_sources::PublicInputs;
use setup::{
    deploy, install_background_sync_task, install_vrc_get_via_winget, open_review,
    parse_open_review_selection_args, run_check_setup, run_check_setup_preinit,
};
use std::fs;
use std::path::Path;
use unity_lock::unity_project_is_open;

fn print_help() {
    println!(
        "Usage: kaihenfactory --task <command> [options]\n\
         Commands:\n\
         \x20 refresh-catalog                 Refresh the local catalog and Vault\n\
         \x20 background-sync                 Zero-token catalog/queue refresh (noop if Unity/GUI/lock is busy)\n\
         \x20 background-sync-install         Register Windows Task Scheduler periodic background-sync task\n\
         \x20 reconcile-uploads               Re-reconcile VRChat upload results with saved selections (no upload, no Unity launch)\n\
         \x20 check-setup [--fix]             Verify (and optionally install/repair) VPM, Unity, and MochiFitter dependencies\n\
         \x20 install-vrc-get                 Install vrc-get via Windows package manager (winget)\n\
         \x20 recover-attempt                 Safely recover or roll back an interrupted avatar attempt\n\
         \x20 propose                         Generate deterministic outfit proposals from owned assets & history\n\
         \x20 propose-edit <id> <instruction> Local AI proposal for a saved outfit (no Unity execution)\n\
         \x20 create-avatar [--review] [--selection-id <id>] [--unity-only]  Create saved avatar modifications (all or selected IDs)\n\
         \x20 open-review --selection-id <id> [--selection-id <id> ...]  Open Unity Editor for the explicitly selected CAU-ready avatar(s)\n\
         \x20 cancel-avatar-request <id>      Cancel an unstarted avatar request\n\
         \x20 archive-stopped-requests       Cancel unstarted stopped reservations and keep them as history\n\
         \x20 dismiss-avatar-upload <id>      Exclude generated output from upload targets without deleting assets\n\
         \x20 approve-avatar-visual <id>      Approve 4-angle visual QA preview for an upload selection\n\
         \x20 save-combination-rule <id>      Save a selection's adjustments as a 0-token combination rule\n\
         Options:\n\
         \x20 -h, --help                      Show this help without changing local data"
    );
}

fn should_open_review_after_create(review: bool, ok: bool, mutated: bool) -> bool {
    review && ok && mutated
}

fn run_cli_task_inner(root: &Path, argv: &[String]) -> Result<i32, Result<WriterBusy, String>> {
    if argv.is_empty() || matches!(argv.last().map(String::as_str), Some("-h" | "--help")) {
        print_help();
        return Ok(0);
    }

    let mut args: Vec<String> = argv.to_vec();
    let cmd = args[0].as_str();

    if args == ["check-setup"] || args == ["check-setup", "--fix"] {
        let fix = args.iter().any(|a| a == "--fix");
        let paths = match resolve_paths(root, fix) {
            Ok(p) => p,
            Err(e) => {
                if fix {
                    return Err(Err(e));
                }
                let ok = run_check_setup_preinit(root).map_err(Err)?;
                return Ok(if ok { 0 } else { 2 });
            }
        };
        let data = safe_rel(&paths.unity, "Library/KaihenFactory").map_err(Err)?;
        fs::create_dir_all(&data).map_err(|e| Err(e.to_string()))?;
        let lock_path = safe_rel(&data, "writer.lock").map_err(Err)?;
        let _lock = WriterLock::acquire(&lock_path, &args.join(" ")).map_err(|busy| match busy {
            Ok(wb) => Ok(wb),
            Err(e) => Err(e),
        })?;
        let ok = run_check_setup(root, &paths.unity, &data, fix).map_err(Err)?;
        return Ok(if ok { 0 } else { 2 });
    }

    if cmd == "install-vrc-get" {
        if args != ["install-vrc-get"] {
            return Err(Err("Usage: kaihenfactory --task install-vrc-get".into()));
        }
        let bin = install_vrc_get_via_winget().map_err(Err)?;
        println!("KAIHEN_INSTALL_VRC_GET_OK: {}", bin.display());
        return Ok(0);
    }

    if cmd == "open-review" {
        let selection_ids = parse_open_review_selection_args(&args).map_err(Err)?;
        let paths = resolve_paths(root, false).map_err(Err)?;
        let data = safe_rel(&paths.unity, "Library/KaihenFactory").map_err(Err)?;
        fs::create_dir_all(&data).map_err(|e| Err(e.to_string()))?;
        let lock_path = safe_rel(&data, "writer.lock").map_err(Err)?;
        let _lock = WriterLock::acquire(&lock_path, "open-review").map_err(|busy| match busy {
            Ok(wb) => Ok(wb),
            Err(e) => Err(e),
        })?;
        let outcome = open_review(root, &paths.unity, &data, true, &selection_ids).map_err(Err)?;
        return Ok(if matches!(outcome, "launched" | "already_open") {
            0
        } else {
            2
        });
    }

    if cmd == "propose-edit" {
        if args.len() != 3 {
            return Err(Err(
                "Usage: kaihenfactory --task propose-edit <selection_id> <instruction>".into(),
            ));
        }
        let paths = resolve_paths(root, false).map_err(Err)?;
        let data = safe_rel(&paths.unity, "Library/KaihenFactory").map_err(Err)?;
        let lock_path = safe_rel(&data, "writer.lock").map_err(Err)?;
        let _lock = WriterLock::acquire(&lock_path, "propose-edit").map_err(|busy| match busy {
            Ok(wb) => Ok(wb),
            Err(e) => Err(e),
        })?;
        propose_edit(&paths.unity, &data, &args[1], &args[2]).map_err(Err)?;
        return Ok(0);
    }

    if cmd == "background-sync" {
        if args != ["background-sync"] {
            return Err(Err("Usage: kaihenfactory --task background-sync".into()));
        }
        return run_background_sync(root).map_err(Err);
    }

    if cmd == "background-sync-install" {
        if args != ["background-sync-install"] {
            return Err(Err("Usage: kaihenfactory --task background-sync-install".into()));
        }
        install_background_sync_task(root, 30).map_err(Err)?;
        return Ok(0);
    }

    if cmd == "reconcile-uploads" && args != ["reconcile-uploads"] {
        return Err(Err("Usage: kaihenfactory --task reconcile-uploads".into()));
    }

    if cmd == "unity-init" {
        if args != ["unity-init"] {
            return Err(Err("Usage: kaihenfactory --task unity-init".into()));
        }
        let paths = resolve_paths(root, true).map_err(Err)?;
        let data = safe_rel(&paths.unity, "Library/KaihenFactory").map_err(Err)?;
        fs::create_dir_all(&data).map_err(|e| Err(e.to_string()))?;
        let lock_path = safe_rel(&data, "writer.lock").map_err(Err)?;
        let _lock = WriterLock::acquire(&lock_path, "unity-init").map_err(|busy| match busy {
            Ok(wb) => Ok(wb),
            Err(e) => Err(e),
        })?;
        deploy(root, &paths.unity, &data, &[]).map_err(Err)?;
        return Ok(0);
    }

    let is_propose = cmd == "propose";
    if is_propose && args != ["propose"] {
        return Err(Err("Usage: kaihenfactory --task propose".into()));
    }

    let mut review = false;
    let mut selection_ids = Vec::new();
    let mut unity_only = false;
    let raw_command = args.join(" ");
    if cmd == "create-avatar" {
        let parsed = match parse_create_avatar_request_args(&args) {
            Ok(parsed) => parsed,
            Err(msg) => {
                eprintln!("stopped: {msg}");
                return Ok(2);
            }
        };
        review = parsed.0;
        selection_ids = parsed.1;
        unity_only = parsed.2;
        args = vec!["create-avatar".into()];
    }

    if args == ["refresh-catalog"] {
        println!("KAIHEN_PROGRESS: (1/5) 作業フォルダとUnity環境を準備中...");
    }

    let is_refresh = args == ["refresh-catalog"];
    let is_reconcile = args == ["reconcile-uploads"];
    let is_create = args == ["create-avatar"];
    let is_recover = args == ["recover-attempt"];
    if is_recover && args != ["recover-attempt"] {
        return Err(Err("Usage: kaihenfactory --task recover-attempt".into()));
    }
    let paths = resolve_paths(root, is_refresh).map_err(Err)?;
    if is_create && !selection_ids.is_empty() {
        if let Err(msg) = validate_create_avatar_selection_ids(&paths.unity, &selection_ids) {
            eprintln!("stopped: {msg}");
            return Ok(2);
        }
    }
    let data = safe_rel(&paths.unity, "Library/KaihenFactory").map_err(Err)?;
    fs::create_dir_all(&data).map_err(|e| Err(e.to_string()))?;
    let lock_path = safe_rel(&data, "writer.lock").map_err(Err)?;

    let mut ok = true;
    let mut mutated = false;
    let mut public_inputs: Option<PublicInputs> = None;

    {
        let _lock = match WriterLock::acquire(&lock_path, &raw_command) {
            Ok(lock) => lock,
            Err(Ok(busy)) => {
                if is_create {
                    let _ = record_writer_lock_busy_events(&paths.unity, &selection_ids);
                }
                return Err(Ok(busy));
            }
            Err(Err(e)) => return Err(Err(e)),
        };

        if is_create {
            println!("KAIHEN_PROGRESS: 入力確認中...");
        }

        if args.len() == 2 && args[0] == "cancel-avatar-request" {
            let (sel_id, sel_hash, cancel_id) =
                cancel_pending(&paths.unity, &data, &args[1]).map_err(Err)?;
            let resolved = resolve_cancelled_issues(
                &paths.unity,
                &paths.db_dir,
                &sel_id,
                &sel_hash,
                &cancel_id,
            )
            .map_err(Err)?;
            if resolved > 0 {
                println!("resolved {resolved} issue(s): request cancellation recorded");
            }
        } else if args == ["archive-stopped-requests"] {
            let archived = archive_stopped_requests(&paths.unity, &data, &paths.db_dir).map_err(Err)?;
            println!("done: archived {archived} stopped reservation(s)");
        } else if args.len() == 2 && args[0] == "dismiss-avatar-upload" {
            dismiss_generated(&paths.unity, &data, &args[1]).map_err(Err)?;
        } else if args.len() == 2 && args[0] == "approve-avatar-visual" {
            approve_visual_review(&paths.unity, &data, &args[1]).map_err(Err)?;
        } else if args.len() == 2 && args[0] == "save-combination-rule" {
            save_combination_rule(&paths.unity, &data, &args[1]).map_err(Err)?;
        } else if !is_propose && !is_create && !is_refresh && !is_recover && !is_reconcile {
            return Err(Err("Unknown command".into()));
        }
        if is_reconcile {
            println!("KAIHEN_PROGRESS: VRChat送信結果を再照合中（再送・Unity起動なし）...");
        }

        if is_propose {
            let (_written, pi) = run_propose(
                root,
                &paths.booth,
                &paths.unity,
                &data,
                &paths.db_dir,
                &paths.target,
            )
            .map_err(Err)?;
            public_inputs = Some(pi);
        } else if is_recover {
            let pi = refresh_locked(
                root,
                &paths.booth,
                &paths.unity,
                &data,
                &paths.db_dir,
                &paths.target,
                None,
            )
            .map_err(Err)?;
            public_inputs = Some(pi);
            let db_path = safe_rel(&paths.db_dir, "kaihen.duckdb").map_err(Err)?;
            let db = duckdb::Connection::open(&db_path)
                .map_err(|e| Err(format!("Failed to open DuckDB: {e}")))?;
            let rec = recover_active_attempt(root, &paths.unity, &data, &paths.db_dir, &db)
                .map_err(Err)?;
            ok = rec.clean_ok;
            mutated = rec.mutated;
            if rec.blocked_by_unity {
                return Err(Err(
                    "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。"
                        .into(),
                ));
            }
        } else if is_create {
            if !unity_only {
                let pi = refresh_locked(
                    root,
                    &paths.booth,
                    &paths.unity,
                    &data,
                    &paths.db_dir,
                    &paths.target,
                    None,
                )
                .map_err(Err)?;
                public_inputs = Some(pi);
            }
            let db_path = safe_rel(&paths.db_dir, "kaihen.duckdb").map_err(Err)?;
            if unity_only && !db_path.is_file() {
                return Err(Err(
                    "既存カタログが未初期化のためUnity Batchmodeのみ再開できません。先に「再同期」を実行してください。"
                        .into(),
                ));
            }
            let db = duckdb::Connection::open(&db_path)
                .map_err(|e| Err(format!("Failed to open DuckDB: {e}")))?;
            let (run_ok, did_mutate) = run_create_avatar(
                root,
                &paths.booth,
                &paths.unity,
                &data,
                &paths.db_dir,
                &db,
                &selection_ids,
                unity_only,
            )
            .map_err(Err)?;
            ok = run_ok;
            mutated = did_mutate;
            if unity_only && mutated {
                println!("KAIHEN_UNITY_RESUME_MUTATED");
            }
        }

        if ((!is_create && !is_recover) || mutated) && !unity_only {
            refresh_locked(
                root,
                &paths.booth,
                &paths.unity,
                &data,
                &paths.db_dir,
                &paths.target,
                public_inputs,
            )
            .map_err(Err)?;
        }

        if is_refresh && !unity_project_is_open(&paths.unity) {
            println!("KAIHEN_PROGRESS: (5/5) Unityと改変ツールを準備中...");
            if let Err(exc) = deploy(root, &paths.unity, &data, &[]) {
                eprintln!("stopped: Unity・VPMの準備: {exc}");
                ok = false;
            }
        }
    }

    if should_open_review_after_create(review, ok, mutated) {
        if let Err(exc) = open_review(root, &paths.unity, &data, false, &selection_ids) {
            println!(
                "KAIHEN_REVIEW_NOTICE: 確認用にUnityを起動できませんでした。Unityプロジェクトを手動で開いて確認してください。 {exc}"
            );
        }
    }

    println!("KAIHEN_SYNC_COMPLETE");
    Ok(if ok { 0 } else { 2 })
}

pub fn run_cli_task(root: &Path, args: &[String]) -> i32 {
    match run_cli_task_inner(root, args) {
        Ok(code) => code,
        Err(Ok(busy)) => {
            eprintln!("blocked: {}", busy.message);
            75
        }
        Err(Err(msg)) => {
            eprintln!("stopped: {msg}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actions::{
        create_checkpoint, job_for, mark_checkpoint_import_complete,
        record_checkpoint_failure_snapshot, resolve_combination_adjustments, restore_checkpoint,
        ActionError,
    };
    use catalog_sync::vault;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use fs_guard::{
        hash_file_hex, request_hash, save_json, sha256_hex, strip_win_verbatim,
        validate_overrides, validate_target_path, validate_uuid_str,
    };
    use serde_json::{json, Value};
    use setup::{
        build_windows_task_xml, inspect_cau_playmode_settings, meta_bytes,
        repair_cau_playmode_settings, run_check_setup_preinit,
    };
    use std::collections::BTreeMap;
    use unitypackage::{import_prefabs, list_prefabs, PackageImportError, PlannedWrite};

    fn append_tar_entry<W: std::io::Write>(
        builder: &mut tar::Builder<W>,
        rel_path: &str,
        data: &[u8],
    ) {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, rel_path, data).unwrap();
    }

    fn build_synthetic_unitypackage(path: &Path, entries: &[(&str, &str, &[u8], &[u8])]) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        let file = fs::File::create(path).unwrap();
        let gz = GzEncoder::new(file, Compression::default());
        let mut builder = tar::Builder::new(gz);
        for (guid, pathname, asset_bytes, meta_data) in entries {
            let mut dir_header = tar::Header::new_gnu();
            dir_header.set_entry_type(tar::EntryType::Directory);
            dir_header.set_size(0);
            dir_header.set_mode(0o755);
            dir_header.set_cksum();
            builder.append_data(&mut dir_header, guid, &[][..]).unwrap();
            append_tar_entry(
                &mut builder,
                &format!("{guid}/pathname"),
                pathname.as_bytes(),
            );
            append_tar_entry(
                &mut builder,
                &format!("{guid}/asset"),
                asset_bytes,
            );
            append_tar_entry(
                &mut builder,
                &format!("{guid}/asset.meta"),
                meta_data,
            );
        }
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn fs_guard_security_and_writer_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(safe_rel(root, "../escape").is_err());
        assert!(safe_rel(root, "Assets/../../secret").is_err());
        assert!(safe_rel(root, "/abs/path").is_err());
        assert!(safe_rel(root, "Assets/Valid/Avatar.prefab").is_ok());

        assert!(validate_uuid_str("12345678-1234-1234-1234-123456789abc").is_ok());
        assert!(validate_uuid_str("not-a-uuid").is_err());

        assert_eq!(validate_target_path(Some("Body/Hair"), false).unwrap(), "Body/Hair");
        assert!(validate_target_path(Some("Body/../Hair"), false).is_err());
        assert!(validate_target_path(Some(""), false).is_err());
        assert_eq!(validate_target_path(Some(""), true).unwrap(), "");

        let ovs = validate_overrides(Some(&json!([
            {"kind": "blendshape", "target_path": "", "name": "ChestSize", "value": 50},
            {"kind": "toggle", "target_path": "Hair/Ahoge", "enabled": false},
            {"kind": "material_color", "target_path": "Cloth", "name": "_Color", "rgba": [1, 0.5, 0, 1]}
        ])))
        .unwrap();
        assert_eq!(ovs.len(), 3);
        assert!(validate_overrides(Some(&json!([
            {"kind": "blendshape", "name": "TooHigh", "value": 101}
        ])))
        .is_err());

        let rhash = request_hash(&json!({
            "selection_id": "11111111-1111-1111-1111-111111111111",
            "b": 2,
            "a": 1,
        }))
        .unwrap();
        assert_eq!(rhash.len(), 64);

        let lock_path = root.join("writer.lock");
        let guard = WriterLock::acquire(&lock_path, "test-cmd").unwrap();
        let second = WriterLock::acquire(&lock_path, "second-cmd");
        assert!(matches!(second, Err(Ok(_))));
        drop(guard);
        let third = WriterLock::acquire(&lock_path, "third-cmd").unwrap();
        drop(third);
    }

    #[test]
    fn unitypackage_prefab_scan_and_strict_import_deps() {
        let tmp = tempfile::tempdir().unwrap();
        let booth = tmp.path().join("booth");
        let unity = tmp.path().join("unity");
        let data = unity.join("Library/KaihenFactory");
        fs::create_dir_all(unity.join("Assets")).unwrap();
        fs::create_dir_all(unity.join("Packages")).unwrap();
        fs::create_dir_all(&data).unwrap();

        let mat_guid = "11111111111111111111111111111111";
        let prefab_guid = "22222222222222222222222222222222";
        let missing_script_guid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let missing_tex_guid = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let broken_prefab_guid = "33333333333333333333333333333333";

        let mat_yaml = b"%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!21 &2100000\nMaterial:\n  m_Name: TestMat\n";
        let mat_meta = b"fileFormatVersion: 2\nguid: 11111111111111111111111111111111\nNativeFormatImporter:\n  externalObjects: {}\n";
        let prefab_yaml = format!(
            "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!1 &1000\nGameObject:\n  m_Name: Milltina\n  m_IsActive: 1\n--- !u!137 &2000\nSkinnedMeshRenderer:\n  m_Materials:\n  - {{fileID: 2100000, guid: {mat_guid}, type: 2}}\n"
        );
        let prefab_meta = b"fileFormatVersion: 2\nguid: 22222222222222222222222222222222\nPrefabImporter:\n";

        let pkg_a = booth.join("b1001/Avatar.unitypackage");
        build_synthetic_unitypackage(
            &pkg_a,
            &[
                (
                    mat_guid,
                    "Assets/TestAvatar/Materials/TestMat.mat",
                    mat_yaml,
                    mat_meta,
                ),
                (
                    prefab_guid,
                    "Assets/TestAvatar/Milltina.prefab",
                    prefab_yaml.as_bytes(),
                    prefab_meta,
                ),
            ],
        );
        let sha_a = hash_file_hex(&pkg_a).unwrap();

        let (prefabs, assets) = list_prefabs(&pkg_a, None).unwrap();
        assert_eq!(prefabs.len(), 1);
        assert_eq!(prefabs[0]["guid"].as_str(), Some(prefab_guid));
        assert_eq!(assets.len(), 2);

        let no_deps = |_g: &str| Ok(Vec::new());
        let no_prov = |_g: &str, _p: &str| Ok(None);
        let mut plan_seen = 0usize;
        let mut on_plan = |items: &[PlannedWrite]| {
            plan_seen += items.len();
            Ok(())
        };
        let mut resolved_paths: Vec<String> = Vec::new();
        let warnings = import_prefabs(
            &booth,
            &unity,
            &data,
            &[("b1001/Avatar.unitypackage".into(), prefab_guid.into(), sha_a.clone())],
            &no_deps,
            &mut on_plan,
            &no_prov,
            Some(&mut resolved_paths),
        )
        .unwrap();
        assert!(warnings.is_empty());
        assert!(plan_seen >= 2);
        assert!(resolved_paths.contains(&"Assets/TestAvatar/Milltina.prefab".to_string()));
        assert!(resolved_paths.contains(&"Assets/TestAvatar/Milltina.prefab.meta".to_string()));
        assert!(resolved_paths.contains(&"Assets/TestAvatar/Materials/TestMat.mat".to_string()));
        assert!(unity.join("Assets/TestAvatar/Milltina.prefab").is_file());
        assert!(unity.join("Assets/TestAvatar/Materials/TestMat.mat").is_file());

        // Broken package referencing missing MonoScript + missing Texture must fail closed on script GUID
        let broken_yaml = format!(
            "%YAML 1.1\n--- !u!114 &5000\nMonoBehaviour:\n  m_Script: {{fileID: 11500000, guid: {missing_script_guid}, type: 3}}\n  tex: {{fileID: 2800000, guid: {missing_tex_guid}, type: 3}}\n"
        );
        let broken_meta = b"fileFormatVersion: 2\nguid: 33333333333333333333333333333333\nPrefabImporter:\n";
        let pkg_b = booth.join("b1002/BrokenOutfit.unitypackage");
        build_synthetic_unitypackage(
            &pkg_b,
            &[(
                broken_prefab_guid,
                "Assets/BrokenOutfit/Broken.prefab",
                broken_yaml.as_bytes(),
                broken_meta,
            )],
        );
        let sha_b = hash_file_hex(&pkg_b).unwrap();
        let mut no_plan = |_items: &[PlannedWrite]| Ok(());
        let err = import_prefabs(
            &booth,
            &unity,
            &data,
            &[(
                "b1002/BrokenOutfit.unitypackage".into(),
                broken_prefab_guid.into(),
                sha_b,
            )],
            &no_deps,
            &mut no_plan,
            &no_prov,
            None,
        )
        .unwrap_err();
        match err {
            PackageImportError::Import(info) => {
                assert_eq!(info.error_code, "missing_script_dependency_guids");
                assert!(info.strict_guids.contains(&missing_script_guid.to_owned()));
                assert!(info.warning_guids.contains(&missing_tex_guid.to_owned()));
            }
            other => panic!("Expected ImportErrorInfo, got {other:?}"),
        }
    }

    #[test]
    fn conflicting_dependency_candidates_stop_concise_and_deterministically() {
        let prefab_guid = "b".repeat(32);
        let shared_guid = "a".repeat(32);
        let prefab_yaml = format!(
            "%YAML 1.1\nGameObject:\n  m_Material: {{fileID: 2100000, guid: {shared_guid}, type: 2}}\n"
        );
        let prefab_meta = format!("fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n");
        let shared_meta = format!(
            "fileFormatVersion: 2\nguid: {shared_guid}\nNativeFormatImporter:\n"
        );
        let run = |reverse: bool| -> (String, Value) {
            let tmp = tempfile::tempdir().unwrap();
            let booth = tmp.path().join("booth");
            let unity = tmp.path().join("unity");
            let data = unity.join("Library/KaihenFactory");
            fs::create_dir_all(unity.join("Assets")).unwrap();
            fs::create_dir_all(unity.join("Packages")).unwrap();
            fs::create_dir_all(&data).unwrap();
            let product = booth.join("b12345");
            let selected = product.join("selestia.unitypackage");
            build_synthetic_unitypackage(
                &selected,
                &[(
                    &prefab_guid,
                    "Assets/Selestia/Avatar.prefab",
                    prefab_yaml.as_bytes(),
                    prefab_meta.as_bytes(),
                )],
            );
            let mut candidates = vec![
                (
                    "crimson_a.unitypackage",
                    b"%YAML 1.1\nMaterial:\n  m_Name: A\n".to_vec(),
                ),
                (
                    "crimson_b.unitypackage",
                    b"%YAML 1.1\nMaterial:\n  m_Name: B\n".to_vec(),
                ),
            ];
            if reverse {
                candidates.reverse();
            }
            let mut lookup_rows = Vec::new();
            for (name, asset) in &candidates {
                let package = product.join(name);
                build_synthetic_unitypackage(
                    &package,
                    &[(
                        &shared_guid,
                        "Assets/Shared/Material.mat",
                        asset.as_slice(),
                        shared_meta.as_bytes(),
                    )],
                );
                lookup_rows.push((format!("b12345/{name}"), hash_file_hex(&package).unwrap()));
            }
            let selected_sha = hash_file_hex(&selected).unwrap();
            let lookup = |guid: &str| -> Result<Vec<(String, String)>, String> {
                Ok(if guid == shared_guid { lookup_rows.clone() } else { Vec::new() })
            };
            let no_prov = |_g: &str, _p: &str| Ok(None);
            let mut on_plan = |_items: &[PlannedWrite]| Ok(());
            let err = import_prefabs(
                &booth,
                &unity,
                &data,
                &[("b12345/selestia.unitypackage".into(), prefab_guid.clone(), selected_sha)],
                &lookup,
                &mut on_plan,
                &no_prov,
                None,
            )
            .unwrap_err();
            assert!(!unity.join("Assets/Shared/Material.mat").exists());
            match err {
                PackageImportError::Import(info) => {
                    assert_eq!(info.error_code, "conflicting_dependency_candidates");
                    assert!(info.message.contains("依存アセットの候補が複数あり"), "{}", info.message);
                    assert!(info.message.contains("内容が異なるため上書きせず停止しました"), "{}", info.message);
                    assert!(info.message.contains("crimson_a.unitypackage"), "{}", info.message);
                    assert!(info.message.contains("crimson_b.unitypackage"), "{}", info.message);
                    assert!(info.message.contains("改変を開始できません"), "{}", info.message);
                    assert!(info.message.contains("再同期してください"), "{}", info.message);
                    assert!(info.message.chars().count() < 500, "{}", info.message);
                    (info.message, info.details)
                }
                other => panic!("Expected ImportErrorInfo, got {other:?}"),
            }
        };
        let forward = run(false);
        let reversed = run(true);
        assert_eq!(forward.0, reversed.0);
        assert_eq!(forward.1, reversed.1);
        let candidates = forward.1["candidates_by_guid"][shared_guid.as_str()]
            .as_array()
            .unwrap();
        let sources: Vec<&str> = candidates
            .iter()
            .map(|c| c["source"].as_str().unwrap())
            .collect();
        assert_eq!(sources, vec!["b12345/crimson_a.unitypackage", "b12345/crimson_b.unitypackage"]);
    }

    #[test]
    fn actions_combination_rules_and_checkpoint_user_modified() {
        let row = json!({
            "selection_id": "11111111-1111-1111-1111-111111111111",
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "11111111111111111111111111111111",
            "avatar_name": "Milltina + Short Hair",
            "platforms": ["windows"],
            "upload_mode": "new",
            "visibility": "private",
            "compatibility_confirmed": true,
            "compatibility_source": "manual",
            "items": [{
                "product_key": "local:b2",
                "prefab_guid": "22222222222222222222222222222222",
            }],
        });
        let mod_base = json!({
            "strip_base_clothing": true,
            "remove_objects": ["Costume/Dress"],
            "keep_objects": ["Body"],
        });
        let av_meta = json!({
            "renderer_nodes": [
                {"path": "Hair_Front", "name": "Hair_Front", "active": true, "renderer_type": "SkinnedMeshRenderer"},
                {"path": "Kemomimi", "name": "Kemomimi", "active": true, "renderer_type": "SkinnedMeshRenderer"},
            ]
        });
        let items_meta = vec![json!({
            "product_key": "local:b2",
            "prefab_guid": "22222222222222222222222222222222",
            "selection_role": "hair",
            "product_type": "3D髪型",
            "inspected": true,
            "has_skinned_mesh": true,
        })];
        let adj = resolve_combination_adjustments(&row, Some(&mod_base), None, Some(&av_meta), Some(&items_meta)).unwrap();
        // prop_guard preserves base clothing for hair-only items (`selection_role: "hair"`), while disabling Hair_Front
        assert_eq!(adj["strip_base_clothing"], json!(false));
        let ovs = adj["overrides"].as_array().unwrap();
        assert!(ovs.iter().any(|o| o["kind"] == "toggle" && o["target_path"] == "Hair_Front" && o["enabled"] == false));
        assert!(!ovs.iter().any(|o| o["target_path"] == "Kemomimi"));

        let clothing_meta = vec![json!({
            "product_key": "local:b2",
            "prefab_guid": "22222222222222222222222222222222",
            "selection_role": "clothing",
            "product_type": "3D衣装",
            "inspected": true,
            "has_skinned_mesh": true,
        })];
        let adj_cloth = resolve_combination_adjustments(&row, Some(&mod_base), None, Some(&av_meta), Some(&clothing_meta)).unwrap();
        assert_eq!(adj_cloth["strip_base_clothing"], json!(true));

        // Unconfirmed outfit rejected cleanly
        let mut unconfirmed = row.clone();
        unconfirmed["compatibility_confirmed"] = json!(false);
        let attempt = json!({
            "attempt_id": "22222222-2222-2222-2222-222222222222",
            "selection_id": "11111111-1111-1111-1111-111111111111",
            "request_hash": "a".repeat(64),
        });
        assert!(matches!(
            job_for(&unconfirmed, &attempt, None, None, None),
            Err(ActionError::CompatibilityUnconfirmed(_))
        ));

        // Checkpoint fails closed if user edits files after failure snapshot
        let tmp = tempfile::tempdir().unwrap();
        let unity = tmp.path();
        fs::create_dir_all(unity.join("Assets/Test")).unwrap();
        let cp_dir = unity.join(".kaihenfactory/checkpoints/22222222-2222-2222-2222-222222222222");
        let target_file = unity.join("Assets/Test/A.mat");
        fs::write(&target_file, b"after_import").unwrap();
        let exp_sha = sha256_hex(b"after_import");
        create_checkpoint(
            unity,
            &cp_dir,
            &attempt,
            "import",
            &[json!({
                "relative_path": "Assets/Test/A.mat",
                "is_dir": false,
                "expected_after_sha256": exp_sha,
            })],
        )
        .unwrap();
        mark_checkpoint_import_complete(&cp_dir).unwrap();
        record_checkpoint_failure_snapshot(unity, &cp_dir).unwrap();
        fs::write(&target_file, b"user_manual_edit").unwrap();
        let cp_err = restore_checkpoint(unity, &cp_dir, true, true, None).unwrap_err();
        assert!(matches!(cp_err, ActionError::CheckpointUserModified(_)));
    }

    #[test]
    fn setup_and_vault_non_destructive_and_scheduler_xml() {
        assert_eq!(meta_bytes("Editor/Batch.cs", false), meta_bytes("Editor/Batch.cs", false));
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let exe = root.join("kaihenfactory.exe");
        let xml = build_windows_task_xml(root, &exe, 30).unwrap();
        assert!(xml.contains("<Command>conhost.exe</Command>"));
        assert!(xml.contains("--headless powershell.exe -NoProfile"));
        assert!(xml.contains("--task</Arguments>") || xml.contains("background-sync"));
        assert!(!xml.to_ascii_lowercase().contains("python"));
        assert!(!xml.to_ascii_lowercase().contains("uv run"));
        assert!(!xml.to_ascii_lowercase().contains("mise"));

        // Preinit check-setup works cleanly even without config.json
        let _ = run_check_setup_preinit(root).unwrap();

        // EditorSettings.asset inspection + repair
        let unity = root.join("unity");
        fs::create_dir_all(unity.join("ProjectSettings")).unwrap();
        fs::write(
            unity.join("ProjectSettings/EditorSettings.asset"),
            "%YAML 1.1\n--- !u!159 &1\nEditorSettings:\n  m_EnterPlayModeOptionsEnabled: 0\n  m_EnterPlayModeOptions: 3\n",
        )
        .unwrap();
        assert_eq!(
            inspect_cau_playmode_settings(&unity).unwrap()["reload_domain_disabled"],
            json!(false)
        );
        assert!(repair_cau_playmode_settings(&unity).unwrap());
        assert_eq!(
            inspect_cau_playmode_settings(&unity).unwrap()["reload_domain_disabled"],
            json!(true)
        );

        // Vault guard & .obsidian preservation
        let vdir = root.join("Vault");
        fs::create_dir_all(vdir.join(".obsidian")).unwrap();
        fs::write(vdir.join(".obsidian/workspace.json"), "{}").unwrap();
        let mut docs = BTreeMap::new();
        docs.insert("index.md".into(), "# Test Vault\n".into());
        vault(&unity, &vdir, &docs).unwrap();
        assert!(vdir.join(".obsidian/workspace.json").is_file());
        // Manual edit to managed file stops fail-closed
        fs::write(vdir.join("index.md"), "# User edited\n").unwrap();
        assert!(vault(&unity, &vdir, &docs).is_err());
    }

    #[test]
    fn portable_deploy_embeds_every_editor_script() {
        fn walk_editor(
            dir: &Path,
            base: &Path,
            out: &mut BTreeMap<String, Vec<u8>>,
        ) -> Result<(), String> {
            for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.is_dir() {
                    walk_editor(&path, base, out)?;
                } else if matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("cs" | "asmdef")
                ) {
                    let rel = path
                        .strip_prefix(base)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(
                        format!("Editor/{rel}"),
                        fs::read(&path).map_err(|e| e.to_string())?,
                    );
                }
            }
            Ok(())
        }

        let repo_editor = Path::new(env!("CARGO_MANIFEST_DIR")).join("unity/Editor");
        let mut expected = BTreeMap::new();
        walk_editor(&repo_editor, &repo_editor, &mut expected).unwrap();
        let embedded: BTreeMap<String, Vec<u8>> = setup::EMBEDDED_EDITOR_FILES
            .iter()
            .map(|(rel, bytes)| ((*rel).to_owned(), bytes.to_vec()))
            .collect();
        assert_eq!(embedded, expected);
        assert!(
            embedded.contains_key("Editor/KaihenBlendshape.cs"),
            "embedded editor payload must include KaihenBlendshape.cs"
        );

        // Portable layout: app root only contains the extracted exe, no unity/ source tree.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("portable");
        fs::create_dir_all(&root).unwrap();
        let unity = tmp.path().join("UnityProject");
        let data = unity.join("Library/KaihenFactory");
        fs::create_dir_all(unity.join("Assets")).unwrap();
        fs::create_dir_all(unity.join("Packages")).unwrap();
        fs::create_dir_all(&data).unwrap();
        let (core, _conditional) = setup::vpm_package_specs(&root).unwrap();
        let mut locked = serde_json::Map::new();
        for (name, version) in &core {
            locked.insert(name.clone(), json!({ "version": version }));
            let pkg_dir = unity.join("Packages").join(name);
            fs::create_dir_all(&pkg_dir).unwrap();
            fs::write(pkg_dir.join("package.json"), b"{}").unwrap();
        }
        fs::write(
            unity.join("Packages/vpm-manifest.json"),
            serde_json::to_vec(&json!({ "locked": locked })).unwrap(),
        )
        .unwrap();

        setup::deploy(&root, &unity, &data, &[]).unwrap();
        let dest = unity.join("Packages/com.kaihenfactory.avatar");
        for (rel, bytes) in &expected {
            assert_eq!(
                fs::read(dest.join(rel)).unwrap(),
                *bytes,
                "portable deploy missing or mismatched {rel}"
            );
            assert!(dest.join(format!("{rel}.meta")).is_file());
        }
        assert_eq!(
            fs::read(dest.join("Editor/KaihenBlendshape.cs")).unwrap(),
            fs::read(repo_editor.join("KaihenBlendshape.cs")).unwrap()
        );
        let ledger: Value =
            serde_json::from_slice(&fs::read(data.join("embedded-package.json")).unwrap()).unwrap();
        assert!(ledger.get("Editor/KaihenBlendshape.cs").is_some());
    }

    #[test]
    fn end_to_end_refresh_and_help_cli_task() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert_eq!(run_cli_task(root, &["--help".into()]), 0);
        assert_eq!(run_cli_task(root, &["unknown-cmd".into()]), 1);

        let booth = root.join("BOOTH");
        let unity = strip_win_verbatim(&root.join("KaihenFactory/default"));
        let db_dir = unity.join("Library/KaihenFactory");
        let target = root.join("KaihenVault");
        fs::create_dir_all(unity.join("Assets")).unwrap();
        fs::create_dir_all(unity.join("Packages")).unwrap();
        fs::create_dir_all(unity.join("ProjectSettings")).unwrap();
        fs::create_dir_all(unity.join("Temp")).unwrap();
        let held_unity_lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(unity.join("Temp/UnityLockfile"))
            .unwrap_or_else(|_| {
                fs::write(unity.join("Temp/UnityLockfile"), b"").unwrap();
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(unity.join("Temp/UnityLockfile"))
                    .unwrap()
            });
        fs::write(unity.join("Packages/vpm-manifest.json"), "{\"locked\":{}}\n").unwrap();
        fs::write(unity.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 2022.3.22f1\n").unwrap();
        save_json(
            &root.join("config.json"),
            &json!({
                "paths": {
                    "BOOTH_ROOT": booth.to_string_lossy(),
                    "UNITY_PROJECT_ROOT": unity.to_string_lossy(),
                }
            }),
        )
        .unwrap();

        let pkg_a = booth.join("b1001/Avatar.unitypackage");
        let mat_guid = "11111111111111111111111111111111";
        let av_guid = "22222222222222222222222222222222";
        build_synthetic_unitypackage(
            &pkg_a,
            &[(
                av_guid,
                "Assets/Avatars/TestAvatar.prefab",
                format!("%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: TestAvatar\n--- !u!137 &2\nSkinnedMeshRenderer:\n  m_Materials: [{{guid: {mat_guid}}}]\n").as_bytes(),
                b"fileFormatVersion: 2\nguid: 22222222222222222222222222222222\nPrefabImporter:\n",
            )],
        );

        let data = unity.join("Library/KaihenFactory");
        let sources = db_dir.join("sources");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&sources).unwrap();
        save_json(
            &db_dir.join(".kaihenfactory-db.json"),
            &json!({ "unity_project_root": unity.to_string_lossy() }),
        )
        .unwrap();
        for name in [
            "mochifitter_profiles.ndjson",
            "free_candidates.ndjson",
            "public_knowledge.ndjson",
        ] {
            fs::write(sources.join(name), b"").unwrap();
        }
        let dummy_public = PublicInputs {
            dictionary: data.join("vrcatalogue"),
            dictionary_error: Some("offline test".into()),
            compatibility_error: Some("offline test".into()),
            profile_error: Some("offline test".into()),
            free_catalog_error: Some("offline test".into()),
            knowledge_error: Some("offline test".into()),
            public_hashes: Vec::new(),
        };
        let _pi = catalog_sync::refresh_locked(
            root,
            &booth,
            &unity,
            &data,
            &db_dir,
            &target,
            Some(dummy_public),
        )
        .unwrap();
        assert!(data.join("catalog.json").is_file());
        assert!(db_dir.join("kaihen.duckdb").is_file());
        assert!(target.join("index.md").is_file());

        let cat: Value = serde_json::from_str(&fs::read_to_string(data.join("catalog.json")).unwrap()).unwrap();
        let products = cat["products"].as_array().unwrap();
        assert_eq!(products.len(), 1);
        assert_eq!(products[0]["product_key"], json!("local:b1001"));

        // The held handle simulated an active Editor during refresh; after releasing it the
        // leftover lockfile is stale and recover-attempt must reconcile it automatically.
        drop(held_unity_lock);
        assert!(unity.join("Temp/UnityLockfile").exists());
        #[cfg(not(windows))]
        fs::remove_file(unity.join("Temp/UnityLockfile")).unwrap();
        let db = duckdb::Connection::open(db_dir.join("kaihen.duckdb")).unwrap();
        let aid = uuid::Uuid::new_v4().to_string();
        let sid = uuid::Uuid::new_v4().to_string();
        save_json(
            &data.join("active-attempt.json"),
            &json!({
                "attempt_id": aid,
                "selection_id": sid,
                "request_hash": "0".repeat(64),
                "stage": "Unity Batchmode"
            }),
        )
        .unwrap();
        let rec = recover_active_attempt(root, &unity, &data, &db_dir, &db).unwrap();
        assert!(rec.clean_ok);
        assert!(!rec.blocked_by_unity);
        #[cfg(windows)]
        assert!(!unity.join("Temp/UnityLockfile").exists());
        assert!(!data.join("active-attempt.json").exists());
        assert!(unity.join(format!(".kaihenfactory/events/{aid}.json")).is_file());
    }

    #[test]
    fn archive_stopped_requests_cancels_unstarted_only_and_resolves_issues() {
        let tmp = tempfile::tempdir().unwrap();
        let unity = tmp.path().join("unity");
        let data = unity.join("Library/KaihenFactory");
        let db_dir = tmp.path().join("db");
        let req_dir = unity.join(".kaihenfactory/requests");
        let ev_dir = unity.join(".kaihenfactory/events");
        let res_dir = unity.join(".kaihenfactory/results");
        for d in [&data, &db_dir, &req_dir, &ev_dir, &res_dir] {
            fs::create_dir_all(d).unwrap();
        }
        let stopped_id = uuid::Uuid::new_v4().to_string();
        let generated_id = uuid::Uuid::new_v4().to_string();
        let stopped_req = json!({"selection_id": stopped_id, "decision": "accepted"});
        let stopped_path = req_dir.join(format!("{stopped_id}.json"));
        save_json(&stopped_path, &stopped_req).unwrap();
        save_json(
            &req_dir.join(format!("{generated_id}.json")),
            &json!({"selection_id": generated_id, "decision": "accepted"}),
        )
        .unwrap();
        save_json(
            &res_dir.join(format!("{generated_id}.json")),
            &json!({"selection_id": generated_id, "state": "cau_registered"}),
        )
        .unwrap();
        let stopped_hash = request_hash(&serde_json::from_str::<Value>(
            &fs::read_to_string(&stopped_path).unwrap(),
        ).unwrap())
        .unwrap();
        let db_path = db_dir.join("kaihen.duckdb");
        {
            let conn = duckdb::Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "create table main.mart_uploads(selection_id varchar, state varchar);\
                 create table main.mart_issues(issue_id varchar, last_event_id varchar, state varchar,\
                     event_type varchar, selection_id varchar, request_hash varchar);",
            )
            .unwrap();
            conn.execute(
                "insert into main.mart_uploads values (?, 'stopped'), (?, 'stopped')",
                duckdb::params![stopped_id, generated_id],
            )
            .unwrap();
            conn.execute(
                "insert into main.mart_issues values ('issue-1', 'evt-1', 'open', 'error', ?, ?)",
                duckdb::params![stopped_id, stopped_hash],
            )
            .unwrap();
        }
        let archived = archive_stopped_requests(&unity, &data, &db_dir).unwrap();
        assert_eq!(archived, 1);

        let events: Vec<Value> = fs::read_dir(&ev_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| serde_json::from_str::<Value>(&fs::read_to_string(e.path()).ok()?).ok())
            .collect();
        assert!(events.iter().any(|e| {
            e["event_type"] == "resolution"
                && e["issue_id"] == "issue-1"
                && e["source"] == "cancelled_unstarted_selection"
        }));

        let requests: Vec<Value> = fs::read_dir(&req_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| serde_json::from_str::<Value>(&fs::read_to_string(e.path()).ok()?).ok())
            .collect();
        assert!(requests.iter().any(|r| {
            r["decision"] == "cancelled" && r["supersedes_selection_id"] == stopped_id.as_str()
        }));
        assert!(!requests.iter().any(|r| {
            r["decision"] == "cancelled" && r["supersedes_selection_id"] == generated_id.as_str()
        }));
    }

    #[test]
    fn open_review_selection_is_explicit_fail_closed_and_preserves_existing_files() {
        let new_id = "11111111-1111-4111-8111-111111111111".to_owned();
        let old1 = "22222222-2222-4222-8222-222222222222".to_owned();
        let old2 = "33333333-3333-4333-8333-333333333333".to_owned();
        let upload_row = |id: &str, state: &str, guid: &str| {
            json!({
                "selection_id": id,
                "state": state,
                "platform": "windows",
                "avatar_name": format!("Avatar {id}"),
                "visibility": "private",
                "upload_setting_id": format!("Assets/Uploader/KaihenFactory/{id}.asset"),
                "output_prefab_guid": guid,
            })
        };
        let catalog = json!({
            "schema_version": 1,
            "uploads": [
                upload_row(&new_id, "cau_registered", &"a".repeat(32)),
                upload_row(&old1, "cau_registered", &"b".repeat(32)),
                upload_row(&old2, "cau_registered", &"c".repeat(32)),
            ]
        });

        // Single selection -> only the chosen one reaches the Unity/CAU manifest.
        let one = setup::resolve_review_selection(&catalog, &[new_id.clone()]).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].selection_id, new_id);
        assert_eq!(one[0].upload_setting_id, format!("Assets/Uploader/KaihenFactory/{new_id}.asset"));
        assert_eq!(one[0].output_prefab_guid, "a".repeat(32));
        let raw = serde_json::to_vec(&catalog).unwrap();
        let manifest_val: Value =
            serde_json::from_slice(&setup::review_selection_manifest(&raw, &one).unwrap()).unwrap();
        assert_eq!(manifest_val["schema_version"], json!(1));
        assert_eq!(manifest_val["catalog_sha256"], json!(sha256_hex(&raw)));
        assert_eq!(manifest_val["selection_ids"], json!([new_id.clone()]));
        assert_eq!(manifest_val["targets"].as_array().unwrap().len(), 1);

        // Explicit two selection -> exactly those two, never the third pending one.
        let two = setup::resolve_review_selection(&catalog, &[new_id.clone(), old1.clone()]).unwrap();
        assert_eq!(
            two.iter().map(|t| t.selection_id.as_str()).collect::<Vec<_>>(),
            vec![new_id.as_str(), old1.as_str()]
        );

        // Empty, duplicate, malformed, missing, or non-ready selections fail closed.
        assert!(setup::resolve_review_selection(&catalog, &[]).is_err());
        assert!(setup::resolve_review_selection(&catalog, &[new_id.clone(), new_id.clone()]).is_err());
        assert!(setup::resolve_review_selection(&catalog, &["not-a-uuid".into()]).is_err());
        assert!(setup::resolve_review_selection(
            &catalog,
            &["44444444-4444-4444-8444-444444444444".into()]
        )
        .is_err());
        for state in ["dismissed", "cancelled", "upload_review_required", "upload_confirmed_cau"] {
            let changed = json!({"uploads": [upload_row(&new_id, state, &"a".repeat(32))]});
            assert!(
                setup::resolve_review_selection(&changed, &[new_id.clone()]).is_err(),
                "state {state} must fail closed"
            );
        }
        // Partially uploaded multi-platform setting is not silently auto-selected.
        let partial = json!({"uploads": [
            upload_row(&new_id, "cau_registered", &"a".repeat(32)),
            {"selection_id": new_id.clone(), "state": "upload_confirmed_cau", "platform": "quest",
             "avatar_name": format!("Avatar {new_id}"), "visibility": "private",
             "upload_setting_id": format!("Assets/Uploader/KaihenFactory/{new_id}.asset"),
             "output_prefab_guid": "a".repeat(32)},
        ]});
        assert!(setup::resolve_review_selection(&partial, &[new_id.clone()]).is_err());

        // Missing, invalid, or inconsistent review metadata fails closed in Japanese.
        let base_row = upload_row(&new_id, "cau_registered", &"a".repeat(32));
        for (field, value, needle) in [
            ("platform", json!(""), "プラットフォーム"),
            ("platform", json!("android"), "プラットフォーム"),
            ("visibility", json!(""), "公開範囲"),
            ("visibility", json!("friends"), "公開範囲"),
            ("avatar_name", json!(""), "アバター名"),
            ("avatar_name", json!(new_id.as_str()), "アバター名"),
            ("avatar_name", json!("___"), "アバター名"),
        ] {
            let mut bad = base_row.clone();
            bad[field] = value;
            let err = setup::resolve_review_selection(
                &json!({"uploads": [bad]}),
                &[new_id.clone()],
            )
            .unwrap_err();
            assert!(err.contains(needle), "{field} error was: {err}");
            assert!(!err.contains("Invalid"), "{field} error leaked English: {err}");
        }
        let mut quest_public = upload_row(&new_id, "cau_registered", &"a".repeat(32));
        quest_public["platform"] = json!("quest");
        quest_public["visibility"] = json!("public");
        let err = setup::resolve_review_selection(
            &json!({"uploads": [base_row.clone(), quest_public]}),
            &[new_id.clone()],
        )
        .unwrap_err();
        assert!(err.contains("公開範囲") && err.contains("一致しません"), "visibility mismatch: {err}");
        let mut quest_other = upload_row(&new_id, "cau_registered", &"a".repeat(32));
        quest_other["platform"] = json!("quest");
        quest_other["avatar_name"] = json!("Other Avatar");
        let err = setup::resolve_review_selection(
            &json!({"uploads": [base_row, quest_other]}),
            &[new_id.clone()],
        )
        .unwrap_err();
        assert!(err.contains("アバター名") && err.contains("一致しません"), "avatar mismatch: {err}");

        // CLI args: repeated --selection-id is explicit; absent means empty selection (fail closed).
        assert_eq!(
            setup::parse_open_review_selection_args(&["open-review".into()]).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            setup::parse_open_review_selection_args(&[
                "open-review".into(),
                "--selection-id".into(),
                new_id.clone(),
                format!("--selection-id={old1}"),
            ])
            .unwrap(),
            vec![new_id.clone(), old1.clone()]
        );
        assert!(setup::parse_open_review_selection_args(&["open-review".into(), "--bogus".into()]).is_err());

        // Fail-closed open_review never writes a manifest or touches old reservations/assets.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let unity = root.join("unity");
        let data = unity.join("Library/KaihenFactory");
        let prefab_dir = unity.join("Assets/KaihenFactory/Prefabs");
        let setting_dir = unity.join("Assets/Uploader/KaihenFactory");
        let result_dir = unity.join(".kaihenfactory/results");
        for dir in [&data, &prefab_dir, &setting_dir, &result_dir] {
            fs::create_dir_all(dir).unwrap();
        }
        let prefab_path = prefab_dir.join(format!("{old1}.prefab"));
        let setting_path = setting_dir.join(format!("{old1}.asset"));
        fs::write(&prefab_path, b"old-prefab-bytes").unwrap();
        fs::write(&setting_path, b"old-setting-bytes").unwrap();
        let catalog_path = data.join("catalog.json");
        fs::write(&catalog_path, serde_json::to_vec(&json!({
            "uploads": [upload_row(&old1, "cau_registered", &"b".repeat(32))]
        })).unwrap()).unwrap();
        let manifest_path = data.join(setup::REVIEW_SELECTION_MANIFEST);
        fs::write(&manifest_path, b"sentinel-manifest").unwrap();

        // Empty selection.
        assert_eq!(
            setup::open_review(root, &unity, &data, true, &[]).unwrap(),
            "no_selection"
        );
        // Missing / changed selection.
        assert_eq!(
            setup::open_review(root, &unity, &data, true, &[new_id.clone()]).unwrap(),
            "stale_selection"
        );
        // Selected ID exists in catalog but its result/preview is stale.
        assert_eq!(
            setup::open_review(root, &unity, &data, true, &[old1.clone()]).unwrap(),
            "stale_selection"
        );
        assert_eq!(fs::read(&manifest_path).unwrap(), b"sentinel-manifest");
        assert_eq!(fs::read(&prefab_path).unwrap(), b"old-prefab-bytes");
        assert_eq!(fs::read(&setting_path).unwrap(), b"old-setting-bytes");

        // Direct open_review on dismissed catalog row also stops without touching files.
        fs::write(&catalog_path, serde_json::to_vec(&json!({
            "uploads": [upload_row(&old1, "dismissed", &"b".repeat(32))]
        })).unwrap()).unwrap();
        assert_eq!(
            setup::open_review(root, &unity, &data, true, &[old1.clone()]).unwrap(),
            "stale_selection"
        );
        assert_eq!(fs::read(&manifest_path).unwrap(), b"sentinel-manifest");
        assert_eq!(fs::read(&prefab_path).unwrap(), b"old-prefab-bytes");
        assert_eq!(fs::read(&setting_path).unwrap(), b"old-setting-bytes");
    }

    #[test]
    fn seeded_review_selection_sequences_use_production_resolver() {
        let valid_id = "55555555-5555-4555-8555-555555555555".to_owned();
        let row = |state: &str| json!({
            "selection_id": valid_id,
            "state": state,
            "platform": "windows",
            "avatar_name": "Fixture Avatar",
            "visibility": "private",
            "upload_setting_id": format!("Assets/Uploader/KaihenFactory/{valid_id}.asset"),
            "output_prefab_guid": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        });
        let ready = json!({"uploads":[row("cau_registered")]});
        let stale = json!({"uploads":[row("dismissed")]});
        let mut seed = 0x658_u64;
        for step in 0..256_u32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let selection = match seed % 4 {
                0 => vec![valid_id.clone()],
                1 => vec![format!("{:08x}-0000-4000-8000-{step:012x}", step + 1)],
                2 => vec!["malformed-selection".to_owned()],
                _ => Vec::new(),
            };
            if selection.as_slice() == [valid_id.clone()] {
                assert!(setup::resolve_review_selection(&ready, &selection).is_ok(), "ready selection rejected at step {step}");
                assert!(setup::resolve_review_selection(&stale, &selection).is_err(), "dismissed selection passed at step {step}");
            } else {
                assert!(setup::resolve_review_selection(&ready, &selection).is_err(), "invalid/stale selection passed at step {step}");
            }
        }
    }
}

