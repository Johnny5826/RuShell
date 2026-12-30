use super::*;
use fs_core::{read_data_location, save_config, AppPaths, SessionStore};

fn isolated() -> (TempDir, RuShellApp) {
    let temp = tempdir().unwrap();
    let anchor = temp.path().join("anchor");
    let paths = AppPaths::resolve_with_anchor(Some(&anchor), &anchor);
    let app = RuShellApp::load_from_paths(AppArgs::default(), paths).unwrap();
    (temp, app)
}

#[test]
fn migration_preserves_files_tabs_and_pending_settings_across_restart() {
    let (temp, mut a) = isolated();
    let old = a.paths.clone();
    let folder = a.store.new_folder("root", "work").unwrap();
    let session = SessionConfig::new(&folder.id, "demo", "192.0.2.1", 22, "demo");
    a.store.upsert_session(session.clone()).unwrap();
    a.config.theme = "Dracula".into();
    a.save();
    let original = fs::read(&old.config_path).unwrap();
    a.config.font_size = 18.;
    a.shade = 31;
    a.changed();
    a.add_demo(None);
    let tab_id = a.tabs[0].id;
    fs::write(&old.known_hosts_path, "example").unwrap();
    fs::write(old.download_dir.join("large"), "skip").unwrap();
    fs::create_dir_all(old.root.join("rdp/nested")).unwrap();
    fs::write(old.root.join("rdp/nested/demo.rdp"), "desktop").unwrap();
    fs::write(old.root.join("rdp/skip.log"), "skip").unwrap();
    fs::write(old.root.join("rdp/shared.rdp"), "old").unwrap();
    fs::write(old.conn_dir.join("extra"), "old").unwrap();
    let target = temp.path().join("新 目录");
    fs::create_dir_all(target.join("rdp")).unwrap();
    fs::create_dir_all(target.join("conn")).unwrap();
    fs::write(target.join("rdp/shared.rdp"), "preserve").unwrap();
    fs::write(target.join("conn/extra"), "preserve").unwrap();

    let result = a.switch_data_dir(&target, true).unwrap();
    assert!(result.contains("已复制"));
    assert_eq!(a.paths.root, target);
    assert_eq!(a.paths.config_path, target.join("config.json"));
    assert_eq!(a.paths.conn_dir, target.join("conn"));
    assert_eq!(a.paths.download_dir, target.join("downloads"));
    assert_eq!(a.paths.known_hosts_path, target.join("known_hosts"));
    assert_eq!(a.paths.anchor_dir, old.root);
    assert_eq!(read_data_location(&old.root).as_ref(), Some(&target));
    assert_eq!(fs::read(&old.config_path).unwrap(), original);
    assert_eq!(fs::read(&a.paths.known_hosts_path).unwrap(), b"example");
    assert_eq!(
        fs::read(target.join("rdp/nested/demo.rdp")).unwrap(),
        b"desktop"
    );
    assert!(!target.join("rdp/skip.log").exists());
    for name in ["rdp/shared.rdp", "conn/extra"] {
        assert_eq!(fs::read(target.join(name)).unwrap(), b"preserve");
        assert_eq!(fs::read(old.root.join(name)).unwrap(), b"old");
    }
    assert!(old.download_dir.join("large").is_file());
    assert!(!a.paths.download_dir.join("large").exists());
    assert!(a.store.find_session(&session.id).is_some());
    assert!(a.store.find_folder(&folder.id).is_some());
    let new_folder = a.store.new_folder("root", "new").unwrap();
    assert!(a
        .paths
        .conn_dir
        .join(&new_folder.id)
        .join("folder.json")
        .is_file());
    assert!(!old.conn_dir.join(&new_folder.id).exists());
    assert_eq!(a.current().unwrap().id, tab_id);
    assert_eq!(a.current().unwrap().files.local_dir, old.download_dir);
    assert_eq!(a.current().unwrap().status, Status::Connected);
    a.add_demo(None);
    assert_eq!(a.current().unwrap().files.local_dir, a.paths.download_dir);

    // The real environment must never redirect this fixture to a user's profile.
    if AppPaths::data_dir_from_env().is_none() {
        let paths = AppPaths::resolve_with_anchor(None, &old.root);
        assert_eq!(paths.root, target);
        let restarted = RuShellApp::load_from_paths(AppArgs::default(), paths).unwrap();
        assert!(restarted.store.find_session(&session.id).is_some());
        assert!(restarted.store.find_folder(&new_folder.id).is_some());
        assert_eq!(restarted.config.theme, "Dracula");
        assert_eq!(restarted.config.font_size, 18.);
        assert_eq!(restarted.shade, 31);
        assert_eq!(restarted.paths.download_dir, target.join("downloads"));
    }
}

#[test]
fn existing_config_wins_without_rewriting_it_or_importing_old_sessions() {
    let (temp, mut a) = isolated();
    let old = a.store.new_folder("root", "old").unwrap();
    let target = temp.path().join("existing");
    let download = temp.path().join("custom_downloads");
    let mut cfg = AppConfig {
        theme: "Dracula".into(),
        en_font_name: "JetBrainsMono.ttf".into(),
        download_path: download.to_string_lossy().into_owned(),
        cmd_history: vec!["pwd".into()],
        bg_img_enable: true,
        bg_img: "bg3.jpg".into(),
        bg_img_blur_level: 15,
        ..Default::default()
    };
    cfg.extra.insert("bg_shade".into(), 43.into());
    cfg.layout.extra.insert("show_bottom".into(), false.into());
    let file = target.join("config.json");
    save_config(&file, &cfg).unwrap();
    let original = fs::read(&file).unwrap();
    let mut store = SessionStore::load(&target.join("conn")).unwrap();
    let new = store.new_folder("root", "new").unwrap();
    a.expanded.insert(old.id.clone());
    a.selected = old.id.clone();
    a.search = "old".into();
    a.select_tab(a.tab_count());
    a.open_quick_dialog();
    a.send_all = true;
    a.switch_data_dir(&target, true).unwrap();
    assert_eq!(fs::read(&file).unwrap(), original);
    assert!(!a.paths.conn_dir.join(&old.id).exists());
    assert!(a.store.find_folder(&old.id).is_none());
    assert!(a.store.find_folder(&new.id).is_some());
    assert_eq!(a.paths.download_dir, download);
    assert_eq!(a.themes[a.theme_index].name, "Dracula");
    assert_eq!(a.config.en_font_name, "JetBrainsMono.ttf");
    assert_eq!(a.config.bg_img, "bg3.jpg");
    assert!(a.config.bg_img_enable);
    assert_eq!((a.config.bg_img_blur_level, a.shade), (10, 43));
    assert_eq!(a.idle_monitor.cmd_history, ["pwd"]);
    assert!(!a.show_bottom && !a.quick_dialog && !a.send_all);
    assert!(a.selected.is_empty() && a.search.is_empty());
    assert!(a.expanded.contains(&new.id) && !a.expanded.contains(&old.id));
    assert_eq!((a.active, a.drafts.len()), (0, 1));
}

#[test]
fn directory_dialog_cancel_submit_without_copy_and_restore_default() {
    let (temp, mut a) = isolated();
    let anchor = a.paths.root.clone();
    let folder = a.store.new_folder("root", "original").unwrap();
    a.config.theme = "Dracula".into();
    a.save();
    let target = temp.path().join("missing/nested");
    a.settings = true;
    a.request_data_dir(&target);
    assert_eq!(a.dialog_name(), Some("更改数据目录"));
    assert!(a.modal());
    assert!(a.data_dir_dialog.as_ref().unwrap().migrate);
    a.cancel_dialog();
    assert_eq!(a.dialog_name(), Some("设置"));
    assert!(!target.exists());
    assert!(!a.paths.location_file.exists());
    a.request_data_dir(&target);
    a.data_dir_dialog.as_mut().unwrap().migrate = false;
    a.submit_form();
    assert_eq!(a.dialog_name(), Some("设置"));
    assert!(a.toast.as_ref().unwrap().0.contains("未迁移"));
    assert_eq!(a.paths.root, target);
    assert_eq!(a.config.theme, "Default");
    assert_eq!(a.paths.download_dir, target.join("downloads"));
    assert_eq!(fs_core::load_config(&a.paths.config_path).theme, "Default");
    assert!(a.paths.config_path.is_file());
    assert!(a.store.folders().is_empty());
    assert!(a.paths.location_file.is_file());
    a.request_data_dir(&anchor);
    let dialog = a.data_dir_dialog.as_ref().unwrap();
    assert!(dialog.existing && !dialog.migrate);
    a.submit_form();
    assert_eq!(a.paths.root, anchor);
    assert!(!a.paths.location_file.exists());
    assert!(target.join("config.json").is_file());
    assert_eq!(a.config.theme, "Dracula");
    assert!(a.store.find_folder(&folder.id).is_some());
}

#[test]
fn conn_alone_counts_as_existing_even_if_config_is_missing() {
    let (temp, mut a) = isolated();
    fs::write(&a.paths.known_hosts_path, "old").unwrap();
    for name in ["folder.json", "demo_connect_config.json"] {
        let target = temp.path().join(name);
        let nested = target.join("conn/nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join(name), r#"{"id":"demo","name":"existing"}"#).unwrap();
        a.request_data_dir(&target);
        assert!(a.data_dir_dialog.as_ref().unwrap().existing);
        let result = a.switch_data_dir(&target, true).unwrap();
        assert!(result.contains("已有"));
        assert!(a.paths.config_path.is_file());
        assert!(!a.paths.known_hosts_path.exists());
        assert_eq!(a.store.folders().len() + a.store.sessions().len(), 1);
        fs::write(&a.paths.known_hosts_path, "old").unwrap();
    }
}

#[test]
fn invalid_targets_and_failed_copy_do_not_change_current_data_or_pointer() {
    let (temp, mut a) = isolated();
    let source = temp.path().join("active");
    a.switch_data_dir(&source, false).unwrap();
    let folder = a.store.new_folder("root", "keep").unwrap();
    let original = fs::read(&a.paths.config_path).unwrap();
    let file = temp.path().join("file");
    fs::write(&file, "file").unwrap();
    let bad = temp.path().join("bad");
    fs::create_dir(&bad).unwrap();
    fs::write(bad.join("config.json"), "invalid").unwrap();
    let failed_copy = temp.path().join("blocked");
    fs::create_dir_all(source.join("rdp")).unwrap();
    fs::write(source.join("rdp/demo.rdp"), "file").unwrap();
    fs::create_dir_all(&failed_copy).unwrap();
    fs::write(failed_copy.join("rdp"), "file").unwrap();
    a.request_data_dir(&source);
    assert_toast(&a, "当前已是该数据目录");
    let child = source.join("nested/new");
    a.request_data_dir(&child);
    assert_toast(&a, "不能选择当前数据目录的子目录");
    assert!(!a.modal());
    for target in [
        source.join("."),
        child.clone(),
        source.ancestors().last().unwrap().to_owned(),
        file,
        bad.clone(),
        failed_copy,
        #[cfg(windows)]
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32"),
    ] {
        assert!(
            a.switch_data_dir(&target, true).is_err(),
            "{}",
            target.display()
        );
        assert_eq!(a.paths.root, source);
        assert_eq!(
            read_data_location(&a.paths.anchor_dir).as_ref(),
            Some(&source)
        );
        assert!(a.store.find_folder(&folder.id).is_some());
        assert_eq!(fs::read(&a.paths.config_path).unwrap(), original);
    }
    assert!(!child.exists());
    assert_eq!(fs::read(bad.join("config.json")).unwrap(), b"invalid");
}

#[test]
fn migration_preserves_a_custom_download_path_and_existing_known_hosts() {
    let (temp, mut a) = isolated();
    let target = temp.path().join("new");
    let downloads = temp.path().join("elsewhere");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("known_hosts"), "target").unwrap();
    fs::write(&a.paths.known_hosts_path, "source").unwrap();
    a.config.download_path = downloads.to_string_lossy().into_owned();
    a.save();
    let bytes = fs::read(&a.paths.config_path).unwrap();
    a.switch_data_dir(&target, true).unwrap();
    assert_eq!(a.paths.download_dir, downloads);
    assert_eq!(fs::read(&a.paths.config_path).unwrap(), bytes);
    assert_eq!(fs::read(&a.paths.known_hosts_path).unwrap(), b"target");
}

#[test]
fn submit_rechecks_for_existing_data_created_after_the_preview() {
    let (temp, mut a) = isolated();
    let target = temp.path().join("new");
    a.store.new_folder("root", "old").unwrap();
    a.request_data_dir(&target);
    assert!(a.data_dir_dialog.as_ref().unwrap().migrate);
    fs::create_dir(&target).unwrap();
    let text = r#"{"theme":"Dracula","unknown":23}"#;
    fs::write(target.join("config.json"), text).unwrap();
    a.submit_form();
    assert!(a.store.folders().is_empty());
    assert_eq!(a.config.theme, "Dracula");
    assert_eq!(fs::read_to_string(&a.paths.config_path).unwrap(), text);
    assert_eq!(a.paths.download_dir, target.join("downloads"));
}

#[test]
fn pointer_failure_keeps_old_store_and_settings() {
    let (temp, mut a) = isolated();
    a.config.theme = "Dracula".into();
    let old = a.paths.clone();
    fs::create_dir(&old.location_file).unwrap();
    let result = a.switch_data_dir(&temp.path().join("new"), false);
    assert!(result.unwrap_err().contains("data-location.txt"));
    assert_eq!(a.paths.root, old.root);
    assert_eq!(a.config.theme, "Dracula");
    let folder = a.store.new_folder("root", "still here").unwrap();
    assert!(old.conn_dir.join(folder.id).join("folder.json").is_file());
    assert!(old.location_file.is_dir());
}
