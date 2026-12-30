pub mod color;
pub mod config;
pub mod metrics;
pub mod paths;
pub mod session;
pub mod store;
pub mod theme;

pub use color::Rgb;
pub use config::{
    load_config, save_config, AppConfig, CommandInputConfig, LayoutConfig, QuickCommand,
    QuickCommandGroup,
};
pub use metrics::{
    format_bytes, parse_probe, CpuTimes, DiskUsage, MemInfo, NetCounters, ProbeSnapshot,
    PROBE_COMMAND,
};
pub use paths::{read_data_location, write_data_location, AppPaths, DATA_MARKER};
pub use session::{
    FolderConfig, SessionConfig, AUTH_PASSWORD, AUTH_PUBLICKEY, CONNECTION_RDP, CONNECTION_SSH,
    ROOT_PARENT,
};
pub use store::SessionStore;
pub use theme::{load_builtin_themes, TerminalTheme};
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::Path};
    use tempfile::tempdir;

    #[test]
    fn color_and_default_theme_parse() {
        assert_eq!(Rgb::from_hex("#0aBcEf").unwrap().to_array(), [10, 188, 239]);
        assert_eq!(Rgb(1, 2, 3).to_hex(), "#010203");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes/Default.json");
        let text = fs::read_to_string(path).expect("Default theme asset");
        let theme = TerminalTheme::from_json("Default", &text).expect("theme parses");
        assert_eq!(theme.name, "Default");
        assert_eq!(theme.ansi.len(), 16);
        assert_eq!(theme.background, Rgb(0, 41, 69));
    }

    #[test]
    fn session_round_trip_and_defaults() {
        let source = json!({
            "forwarding_auto_reconnect": true, "custom_size": true, "delete_time": 3,
            "secret_key_id": "key-1", "user_name": "demo", "remote_port_forwarding": {"x": 1},
            "conection_type": 100, "sort_time": 4, "description": "test", "proxy_id": "0",
            "authentication_type": 1, "drivestoredirect": true, "delete_key_sequence": 0,
            "password": "fsv1:opaque", "modified_time": 5, "host": "192.0.2.10", "accelerate": false,
            "id": "abcdefghijklmnop", "height": 24, "order": 2, "create_time": 6,
            "port_forwarding_list": [{"port": 1}], "parent_update_time": 7, "rename_time": 8,
            "backspace_key_sequence": 2, "fullscreen": false, "port": 2222, "terminal_encoding": "UTF-8",
            "parent_id": "folder", "exec_channel_enable": true, "width": 80, "name": "Demo", "access_time": 9,
            "future_field": {"kept": true}
        });
        let parsed: SessionConfig = serde_json::from_value(source.clone()).unwrap();
        assert_eq!(parsed.addr(), "demo@192.0.2.10:2222");
        assert!(!parsed.is_legacy_encrypted_password());
        assert!(!parsed.needs_password_input());
        assert_eq!(parsed.extra.get("future_field"), source.get("future_field"));
        let round: serde_json::Value = serde_json::to_value(&parsed).unwrap();
        for key in ["host", "port", "conection_type"] {
            assert_eq!(round.get(key), source.get(key), "field {key}");
        }
        let generated = SessionConfig::new("", "x", "192.0.2.1", 22, "u");
        assert_eq!(generated.parent_id, ROOT_PARENT);
        assert_eq!(generated.id.len(), 16);
        assert!(generated
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));

        let folder: FolderConfig = serde_json::from_value(json!({
            "id": "folder1", "name": "Folder", "future_field": [1, 2, 3]
        }))
        .unwrap();
        assert_eq!(folder.extra.get("future_field"), Some(&json!([1, 2, 3])));
        let password = SessionConfig {
            password: "QmFzZTY0LWVuY3J5cHRlZA==".to_owned(),
            ..SessionConfig::default()
        };
        assert!(password.needs_password_input());
        assert!(password.is_legacy_encrypted_password());
    }

    #[test]
    fn windows_remote_round_trip_and_protocol_defaults() {
        let source = json!({
            "conection_type": 101, "id": "demo-rdp", "host": "192.0.2.11", "port": 3389,
            "width": 1920, "height": 1080, "custom_size": false, "fullscreen": false,
            "drivestoredirect": true, "accelerate": false, "authentication_type": 1,
            "user_name": "demo", "rdp_auto_login": false, "future_field": {"keep": true}
        });
        let parsed: SessionConfig = serde_json::from_value(source.clone()).unwrap();
        assert!(parsed.is_rdp());
        assert_eq!(parsed.connection_type_label(), "Windows 远程");
        let round = serde_json::to_value(&parsed).unwrap();
        for (key, value) in source.as_object().unwrap() {
            assert_eq!(&round[key], value, "{key}");
        }
        assert_eq!(
            serde_json::from_value::<SessionConfig>(round).unwrap(),
            parsed
        );

        let rdp = SessionConfig::new_rdp("", "Demo", "192.0.2.11", "demo");
        assert_eq!(rdp.conection_type, CONNECTION_RDP);
        assert_eq!(rdp.addr(), "demo@192.0.2.11:3389");
        assert_eq!((rdp.width, rdp.height), (1920, 1080));
        assert_eq!(rdp.authentication_type, AUTH_PASSWORD);
        assert!(rdp.is_rdp() && !rdp.drivestoredirect);
        assert!(!rdp.custom_size && !rdp.fullscreen && !rdp.accelerate);
        assert_eq!(rdp.parent_id, ROOT_PARENT);
        for ssh in [
            SessionConfig::new("", "", "", 3389, ""),
            serde_json::from_value(json!({})).unwrap(),
            serde_json::from_value(json!({"conection_type": 100})).unwrap(),
        ] {
            assert_eq!(ssh.conection_type, CONNECTION_SSH);
            assert!(!ssh.is_rdp());
            assert_eq!(ssh.connection_type_label(), "SSH");
        }
    }

    #[test]
    fn session_store_nested_crud_and_reload() {
        let temp = tempdir().unwrap();
        let mut store = SessionStore::load(temp.path()).unwrap();
        let parent = store.new_folder("", "Parent").unwrap();
        let child = store.new_folder(&parent.id, "Child").unwrap();
        let session = SessionConfig::new(&child.id, "Nested", "192.0.2.20", 22, "u");
        let sid = session.id.clone();
        store.upsert_session(session).unwrap();
        assert!(temp.path().join(&child.id).join("folder.json").is_file());
        assert!(temp
            .path()
            .join(&child.id)
            .join(format!("{}_connect_config.json", sid))
            .is_file());
        assert_eq!(store.sessions_in_folder(&child.id).len(), 1);
        assert_eq!(store.child_folders(&parent.id).len(), 1);
        assert!(store.find_session(&sid).is_some());
        drop(store);
        let mut loaded = SessionStore::load(temp.path()).unwrap();
        assert!(loaded.find_folder(&parent.id).is_some());
        assert!(loaded.find_folder(&child.id).is_some());
        assert!(loaded.find_session(&sid).is_some());
        loaded.delete_session(&sid).unwrap();
        assert!(loaded.find_session(&sid).is_none());
        loaded.delete_folder(&parent.id).unwrap();
        assert!(loaded.find_folder(&parent.id).is_none());
        assert!(loaded.find_folder(&child.id).is_none());
    }

    #[test]
    fn session_move_removes_old_file_and_reload_has_one() {
        let temp = tempdir().unwrap();
        let mut store = SessionStore::load(temp.path()).unwrap();
        let first = store.new_folder("", "First").unwrap();
        let second = store.new_folder("", "Second").unwrap();
        let mut session = SessionConfig::new(&first.id, "Move", "192.0.2.40", 22, "u");
        let sid = session.id.clone();
        store.upsert_session(session.clone()).unwrap();
        session.parent_id = second.id.clone();
        store.upsert_session(session).unwrap();
        assert!(!temp
            .path()
            .join(&first.id)
            .join(format!("{sid}_connect_config.json"))
            .exists());
        let loaded = SessionStore::load(temp.path()).unwrap();
        assert_eq!(loaded.sessions().iter().filter(|s| s.id == sid).count(), 1);
        assert!(loaded.sessions_in_folder(&first.id).is_empty());
        assert_eq!(loaded.sessions_in_folder(&second.id).len(), 1);
    }

    #[test]
    fn folder_parent_validation_and_duplicate_ids() {
        let temp = tempdir().unwrap();
        let mut store = SessionStore::load(temp.path()).unwrap();
        let parent = store.new_folder("", "Parent").unwrap();
        let child = store.new_folder(&parent.id, "Child").unwrap();
        let mut self_ref = FolderConfig {
            id: "self_ref".to_owned(),
            parent_id: "self_ref".to_owned(),
            ..FolderConfig::default()
        };
        assert!(store.upsert_folder(self_ref.clone()).is_err());
        assert!(!temp.path().join("self_ref").exists());
        self_ref.id = parent.id.clone();
        self_ref.parent_id = child.id.clone();
        assert!(store.upsert_folder(self_ref).is_err());
        assert!(store
            .upsert_folder(FolderConfig {
                id: "unknown_parent".to_owned(),
                parent_id: "missing".to_owned(),
                ..FolderConfig::default()
            })
            .is_err());
        let dashed = FolderConfig {
            id: "folder_with-dash".to_owned(),
            parent_id: ROOT_PARENT.to_owned(),
            ..FolderConfig::default()
        };
        store.upsert_folder(dashed).unwrap();

        fs::create_dir_all(temp.path().join("a")).unwrap();
        fs::create_dir_all(temp.path().join("b")).unwrap();
        fs::write(
            temp.path().join("a/folder.json"),
            r#"{"id":"duplicate","modified_time":1}"#,
        )
        .unwrap();
        fs::write(
            temp.path().join("b/folder.json"),
            r#"{"id":"duplicate","modified_time":2,"name":"new"}"#,
        )
        .unwrap();
        fs::write(
            temp.path().join("a/s_duplicate_connect_config.json"),
            r#"{"id":"duplicate_session","modified_time":1,"host":"old"}"#,
        )
        .unwrap();
        fs::write(
            temp.path().join("b/s_duplicate_connect_config.json"),
            r#"{"id":"duplicate_session","modified_time":2,"host":"new"}"#,
        )
        .unwrap();
        let loaded = SessionStore::load(temp.path()).unwrap();
        assert_eq!(loaded.find_folder("duplicate").unwrap().name, "new");
        assert_eq!(
            loaded.find_session("duplicate_session").unwrap().host,
            "new"
        );
        assert!(loaded
            .warnings
            .iter()
            .any(|warning| warning.contains("duplicate folder id")));
    }

    #[test]
    fn delete_folder_rejects_reserved_and_escape_ids() {
        let temp = tempdir().unwrap();
        let mut store = SessionStore::load(temp.path()).unwrap();
        let _folder = store.new_folder("", "Folder").unwrap();
        for id in ["", "root", "../x", "C:\\outside"] {
            assert!(store.delete_folder(id).is_err(), "id {id}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = tempdir().unwrap();
            symlink(outside.path(), temp.path().join("evil")).unwrap();
            fs::write(outside.path().join("folder.json"), r#"{"id":"evil"}"#).unwrap();
            let mut linked = SessionStore::load(temp.path()).unwrap();
            assert!(linked.delete_folder("evil").is_err());
            assert!(outside.path().join("folder.json").is_file());
        }
    }

    #[test]
    fn app_config_round_trip_preserves_unknown() {
        let temp = tempdir().unwrap();
        let path = temp.path().join("config.json");
        let mut cfg = AppConfig {
            theme: "Dracula".to_owned(),
            ..AppConfig::default()
        };
        cfg.extra
            .insert("future_setting".to_owned(), json!({"enabled": true}));
        save_config(&path, &cfg).unwrap();
        let loaded = load_config(&path);
        assert_eq!(loaded.theme, "Dracula");
        assert_eq!(
            loaded.extra.get("future_setting"),
            Some(&json!({"enabled": true}))
        );
        let broken = temp.path().join("broken.json");
        fs::write(&broken, "not-json").unwrap();
        assert_eq!(load_config(&broken).theme, "Default");
        assert!(broken.with_file_name("broken.json.corrupt.bak").is_file());

        let tolerant = temp.path().join("tolerant.json");
        fs::write(
            &tolerant,
            r#"{"quick_commands":null,"font_size":"12","theme":"Solarized","download_path":"D:/downloads","hotkeys2":{"ctrl":true},"command_input":{"append_cr":"bad","clean_after_send_command":false}}"#,
        )
        .unwrap();
        let tolerant_cfg = load_config(&tolerant);
        assert_eq!(tolerant_cfg.theme, "Solarized");
        assert_eq!(tolerant_cfg.download_path, "D:/downloads");
        assert_eq!(tolerant_cfg.hotkeys2, json!({"ctrl":true}));
        assert!(!tolerant_cfg.extra.contains_key("quick_commands"));
        assert!(!tolerant_cfg.extra.contains_key("font_size"));
        assert!(tolerant_cfg.command_input.append_cr);
        assert!(!tolerant_cfg.command_input.extra.contains_key("append_cr"));
        save_config(&tolerant, &tolerant_cfg).unwrap();
        let saved = fs::read_to_string(&tolerant).unwrap();
        assert_eq!(saved.matches("\"font_size\"").count(), 1);
        assert_eq!(saved.matches("\"append_cr\"").count(), 1);
        let reloaded = load_config(&tolerant);
        assert!(reloaded.command_input.append_cr);
        assert!(!reloaded.command_input.clean_after_send_command);
    }

    #[test]
    fn security_preferences_load_tolerantly_and_round_trip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        for source in [
            json!({}),
            json!({"host_key_policy":"unknown","transfer_conflict_policy":"replace","save_command_history":"bad"}),
        ] {
            fs::write(&path, source.to_string()).unwrap();
            let config = load_config(&path);
            assert!(config.save_command_history);
            assert_eq!(config.host_key_policy, "ask");
            assert_eq!(config.transfer_conflict_policy, "rename");
        }
        for (host, transfer) in [("strict", "ask"), ("accept_new", "overwrite")] {
            let config = AppConfig {
                host_key_policy: host.into(),
                transfer_conflict_policy: transfer.into(),
                save_command_history: false,
                ..Default::default()
            };
            save_config(&path, &config).unwrap();
            assert_eq!(load_config(&path), config);
        }
    }

    #[test]
    fn color_and_theme_boundaries() {
        assert!(Rgb::from_hex("€abcde").is_none());
        assert!(Rgb::from_hex("").is_none());
        assert!(Rgb::from_hex("#12xz34").is_none());
        assert_eq!(TerminalTheme::default_theme().background, Rgb(0, 41, 69));
        assert_eq!(TerminalTheme::default_theme().cursor, Rgb(0, 208, 92));
        assert!(TerminalTheme::from_json("bad", "[]").is_err());
        let integer =
            TerminalTheme::from_json("integer", r#"{"ansi_color":[{"r":128,"g":0,"b":0}]}"#)
                .unwrap();
        assert_eq!(integer.ansi[0], Rgb(128, 0, 0));
    }

    #[test]
    fn parse_probe_sections() {
        let sample = "@@CPU\ncpu  10 2 3 80 5 1 2 0\n@@MEM\nMemTotal:       100000 kB\nMemFree:         20000 kB\nMemAvailable:    50000 kB\nBuffers:          1000 kB\nCached:          10000 kB\nSReclaimable:     2000 kB\nSwapTotal:       40000 kB\nSwapFree:        30000 kB\n@@NET\nInter-|   Receive                                                |  Transmit\n eth0: 100 2 3 4 5 6 7 8 200 1 2 3 4 5 6 7\n@@DISK\nFilesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 100000 25000 75000 25% /\n@@UPTIME\n123.50 20.0\n@@LOAD\n1.25 0.50 0.25 1/100 123\n@@HOST\nnode-a\nLinux 6.1\n@@END\n";
        let snapshot = parse_probe(sample).unwrap();
        assert_eq!(snapshot.cpu.user, 10);
        assert_eq!(snapshot.cpu.idle_all(), 85);
        assert_eq!(snapshot.mem.used_kb(), 50000);
        assert_eq!(snapshot.net[0].tx_bytes, 200);
        assert_eq!(snapshot.disks[0].mount, "/");
        assert_eq!(snapshot.load, [1.25, 0.5, 0.25]);
        assert_eq!(snapshot.hostname, "node-a");
        assert_eq!(snapshot.kernel, "Linux 6.1");
        assert!(parse_probe("@@CPU\ncpu 1 2\n").is_err());
        assert!(parse_probe("@@CPU\ncpu 1 2\n@@END  \n").is_ok());
        let wrapped = parse_probe(
            "@@DISK\nFilesystem 1024-blocks Used Available Capacity Mounted on\n/dev/very-long-device 100 20 80 20%\n /mnt/data\n@@END",
        )
        .unwrap();
        assert_eq!(wrapped.disks[0].mount, "/mnt/data");
    }

    #[test]
    fn metrics_counter_boundaries_are_saturating() {
        let prev = CpuTimes {
            user: 10,
            idle: 10,
            ..CpuTimes::default()
        };
        let cur = CpuTimes {
            user: 20,
            idle: 20,
            ..CpuTimes::default()
        };
        assert_eq!(CpuTimes::usage_between(&prev, &cur), 50.0);
        assert_eq!(CpuTimes::usage_between(&cur, &cur), 0.0);
        assert_eq!(CpuTimes::usage_between(&cur, &prev), 0.0);
        let idle_heavy = CpuTimes {
            idle: 100,
            ..CpuTimes::default()
        };
        assert_eq!(
            CpuTimes::usage_between(&CpuTimes::default(), &idle_heavy),
            0.0
        );
        let saturated = MemInfo {
            total_kb: u64::MAX,
            free_kb: u64::MAX,
            buffers_kb: u64::MAX,
            cached_kb: u64::MAX,
            sreclaimable_kb: u64::MAX,
            ..MemInfo::default()
        };
        assert_eq!(saturated.used_kb(), 0);
    }

    #[test]
    fn explicit_data_root_keeps_legacy_layout_and_configured_download_path() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("client data");
        let paths = AppPaths::resolve(Some(&root));
        paths.ensure_dirs().unwrap();
        let marker = root.join(DATA_MARKER);
        assert_eq!(fs::read(&marker).unwrap(), b"RuShell data directory\n");
        assert!(root.join("secrets").is_dir());
        fs::write(&marker, "keep").unwrap();
        paths.ensure_dirs().unwrap();
        assert_eq!(fs::read_to_string(&marker).unwrap(), "keep");
        assert_eq!(paths.root, root);
        assert_eq!(paths.conn_dir, root.join("conn"));
        assert!(paths.conn_dir.is_dir());
        assert_eq!(paths.config_path, root.join("config.json"));
        assert_eq!(paths.known_hosts_path, root.join("known_hosts"));
        assert_eq!(paths.download_dir, root.join("downloads"));

        let custom = dir.path().join("custom");
        let config = AppConfig {
            download_path: custom.to_string_lossy().into_owned(),
            ..Default::default()
        };
        save_config(&paths.config_path, &config).unwrap();
        assert_eq!(AppPaths::resolve(Some(&root)).download_dir, custom);
    }
}
