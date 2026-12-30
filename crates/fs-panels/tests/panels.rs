use fs_core::{CpuTimes, MemInfo, NetCounters, ProbeSnapshot, TerminalTheme};
use fs_panels::*;
use std::path::PathBuf;

fn snapshot(user: u64, idle: u64, mem_used: u64, rx: u64, tx: u64) -> ProbeSnapshot {
    ProbeSnapshot {
        cpu: CpuTimes {
            user,
            idle,
            ..CpuTimes::default()
        },
        mem: MemInfo {
            total_kb: 100,
            available_kb: 100 - mem_used,
            swap_total_kb: 50,
            swap_free_kb: 25,
            ..MemInfo::default()
        },
        net: vec![
            NetCounters {
                iface: "eth0".into(),
                rx_bytes: rx,
                tx_bytes: tx,
            },
            NetCounters {
                iface: "lo".into(),
                rx_bytes: 9000,
                tx_bytes: 9000,
            },
        ],
        hostname: "host".into(),
        kernel: "Linux".into(),
        ..ProbeSnapshot::default()
    }
}

#[test]
fn color_mapping_and_modifiers() {
    let theme = TerminalTheme::default_theme();
    assert_eq!(
        resolve_color(fs_term::CellColor::Indexed(0), &theme, true, false, false),
        gpui::rgb(u32::from_be_bytes([
            0,
            theme.ansi[0].0,
            theme.ansi[0].1,
            theme.ansi[0].2
        ]))
    );
    assert_eq!(
        resolve_color(fs_term::CellColor::Indexed(16), &theme, false, false, false),
        gpui::rgb(0)
    );
    assert_eq!(
        resolve_color(
            fs_term::CellColor::Indexed(231),
            &theme,
            false,
            false,
            false
        ),
        gpui::rgb(0xffffff)
    );
    assert_eq!(
        resolve_color(
            fs_term::CellColor::Indexed(232),
            &theme,
            false,
            false,
            false
        ),
        gpui::rgb(0x080808)
    );
    assert_eq!(
        resolve_color(fs_term::CellColor::Rgb(1, 2, 3), &theme, true, false, false),
        gpui::rgb(0x010203)
    );
    let normal = resolve_color(
        fs_term::CellColor::Rgb(100, 100, 100),
        &theme,
        true,
        false,
        false,
    );
    let bold = resolve_color(
        fs_term::CellColor::Rgb(100, 100, 100),
        &theme,
        true,
        true,
        false,
    );
    let dim = resolve_color(
        fs_term::CellColor::Rgb(100, 100, 100),
        &theme,
        true,
        false,
        true,
    );
    assert!(bold.r > normal.r);
    assert!(dim.r < normal.r);
}

#[test]
fn monitor_update_history_rates_and_reset() {
    let mut data = MonitorData::new();
    data.set_cmd_history(&["ls".into()]);
    data.sync_enabled = false;
    data.update(snapshot(100, 100, 50, 100, 200), 10.0);
    assert_eq!(data.cpu_usage, 0.0);
    assert_eq!(data.mem_history.back().copied(), Some(50.0));
    data.update(snapshot(120, 180, 60, 1100, 1200), 11.0);
    assert!((data.cpu_usage - 20.0).abs() < 0.01);
    assert_eq!(data.net_rx_rate, 1000.0);
    assert_eq!(data.net_tx_rate, 1000.0);
    for i in 0..125 {
        data.update(snapshot(120 + i, 180 + i, 40, 1000, 1000), 12.0 + i as f64);
    }
    assert_eq!(data.cpu_history.len(), 120);
    assert_eq!(data.mem_history.len(), 120);
    assert_eq!(data.net_rx_history.len(), 120);
    data.reset();
    assert!(!data.connected);
    assert!(data.snapshot.is_none());
    assert_eq!(data.cmd_history, vec!["ls"]);
    assert!(!data.sync_enabled);
}

#[test]
fn formatting_and_remote_paths() {
    assert_eq!(format_duration(45.0), "45秒");
    assert_eq!(format_duration(2.0 * 3600.0 + 3.0 * 60.0), "2小时 3分");
    assert_eq!(
        format_duration(3.0 * 86400.0 + 4.0 * 3600.0 + 5.0 * 60.0),
        "3天 4小时 5分"
    );
    assert_eq!(format_rate(0.0), "0 B/s");
    assert_eq!(format_rate(1.2 * 1024.0), "1.2 KB/s");
    assert_eq!(remote_parent("/a/b"), "/a");
    assert_eq!(remote_parent("/"), "/");
    assert_eq!(remote_parent("a/b"), "a");
    assert_eq!(remote_parent("a"), "/");
    assert_eq!(remote_parent(""), "/");
    assert_eq!(join_remote("/a/", "b"), "/a/b");
    assert_eq!(join_remote("/", "b"), "/b");
}

#[test]
fn file_state_local_and_remote_sorting() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    std::fs::create_dir(dir.path().join("zdir")).unwrap();
    std::fs::write(dir.path().join("b.txt"), b"x").unwrap();
    std::fs::write(dir.path().join("A.txt"), b"x").unwrap();
    let mut state = FileManagerState::new(dir.path().to_path_buf());
    assert_eq!(state.local_entries[0].name, "zdir");
    assert_eq!(state.local_entries[1].name.to_lowercase(), "a.txt");
    state.apply_remote_list(
        "/home",
        vec![
            RemoteFileItem {
                name: "z".into(),
                path: "/home/z".into(),
                size: 0,
                is_dir: false,
                is_symlink: false,
                modified: None,
            },
            RemoteFileItem {
                name: "A".into(),
                path: "/home/A".into(),
                size: 0,
                is_dir: true,
                is_symlink: false,
                modified: None,
            },
        ],
    );
    assert!(state.remote_entries[0].is_dir);
    assert_eq!(state.remote_dir, "/home");
    state.apply_remote_error("bad");
    assert_eq!(state.error.as_deref(), Some("bad"));
    state.remote_path_input = "/different".into();
    state.apply_remote_error("still bad");
    assert_eq!(state.remote_path_input, "/home");
    assert_eq!(state.error.as_deref(), Some("still bad"));
    state.apply_ok("ok");
    assert_eq!(state.status.as_deref(), Some("ok"));
    assert!(state.error.is_none());
    state.cd_local(PathBuf::from("this-path-does-not-exist"));
    assert_eq!(state.local_dir, dir.path());
}

#[test]
fn local_selection_tracks_the_path_across_refreshes() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let selected_path = dir.path().join("readme.txt");
    std::fs::write(&selected_path, b"selected").unwrap();
    std::fs::write(dir.path().join("z.txt"), b"other").unwrap();
    let mut state = FileManagerState::new(dir.path().to_owned());
    state.local_selected = state
        .local_entries
        .iter()
        .position(|entry| entry.path == selected_path);
    assert_eq!(
        state.local_entries[state.local_selected.unwrap()].path,
        selected_path
    );

    std::fs::write(dir.path().join("aaa.txt"), b"new first entry").unwrap();
    state.refresh_local();
    let selected = state
        .local_selected
        .expect("selection should survive sorting");
    assert_eq!(state.local_entries[selected].path, selected_path);

    std::fs::remove_file(&selected_path).unwrap();
    state.refresh_local();
    assert_eq!(state.local_selected, None);
}

fn remote(name: &str, dir: bool) -> RemoteFileItem {
    RemoteFileItem {
        name: name.into(),
        path: join_remote("/example", name),
        size: 12345,
        is_dir: dir,
        is_symlink: false,
        modified: Some(1704067199),
    }
}

#[test]
fn monitor_counter_reset_and_zero_capacity_keep_readings_finite() {
    let mut data = MonitorData::new();
    data.update(snapshot(20, 20, 50, 4000, 5000), 1.0);
    let mut reset = snapshot(25, 25, 0, 4, 5);
    reset.mem = MemInfo::default();
    data.update(reset, 2.0);
    assert_eq!(data.mem_history.back(), Some(&0.0));
    assert_eq!((data.net_rx_rate, data.net_tx_rate), (0.0, 0.0));
    data.update(snapshot(30, 30, 25, 1028, 2053), 2.5);
    assert_eq!((data.net_rx_rate, data.net_tx_rate), (2048.0, 4096.0));
    assert_eq!(format_rate(f64::NAN), "0 B/s");
    assert_eq!(format_rate(f64::INFINITY), "0 B/s");
    assert_eq!(format_duration(-1.0), "0秒");
}

#[test]
fn remote_selection_tracks_the_path_across_refreshes() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let mut state = FileManagerState::new(dir.path().to_owned());
    state.apply_remote_list("/example", vec![remote("b", false)]);
    state.remote_selected = Some(0);
    state.apply_remote_list(
        "/example",
        vec![
            remote("b", false),
            remote("new-dir", true),
            remote("a", false),
        ],
    );
    assert_eq!(state.remote_selected, Some(2));
    assert_eq!(state.remote_entries[2].path, "/example/b");
    state.apply_remote_list("/example", vec![remote("a", false)]);
    assert_eq!(state.remote_selected, None);
    state.apply_remote_home("/next");
    assert!(!state.remote_loaded && state.remote_entries.is_empty());
    assert_eq!(state.remote_path_input, "/next");
}

#[cfg(windows)]
#[test]
fn gpui_entities_accept_backend_updates_and_reset_without_a_window() {
    use gpui::AppContext;
    gpui_platform::headless().run(|cx| {
        let sidebar = cx.new(|cx| MonitorSidebar::new(&["pwd".to_owned()], cx));
        let panel = cx.new(MonitorPanel::new);
        sidebar.update(cx, |v, cx| {
            v.set_connected("192.0.2.8", true, cx);
            v.set_cmd_history(&["ls".to_owned()], cx);
            v.set_error(Some("retry"), cx);
            v.update_snapshot(snapshot(10, 20, 40, 200, 300), "192.0.2.8", 10., cx);
            assert_eq!(v.data().ip, "192.0.2.8");
            assert!(v.data().connected && v.data().error.is_none());
        });
        let data = sidebar.read(cx).data().clone();
        panel.update(cx, |v, cx| v.update(data, cx));
        sidebar.update(cx, |v, cx| {
            v.set_connected("192.0.2.8", false, cx);
            assert!(!v.data().connected && v.data().snapshot.is_none());
            assert!(v.data().ip.is_empty() && v.data().cpu_history.is_empty());
            assert_eq!(v.data().cmd_history, ["ls"]);
        });
        let local = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let files = cx.new(|cx| FileManagerView::new(local.path().into(), cx));
        files.update(cx, |view, cx| {
            view.apply_remote_home("/example", cx);
            view.apply_remote_list("/example", vec![remote("test", false)], cx);
            assert!(view.state().remote_loaded);
            view.apply_remote_error("unavailable", cx);
            assert_eq!(view.state().remote_path_input, "/example");
            view.apply_ok("ok", cx);
            view.set_transfer(
                Some(TransferView {
                    name: "test".into(),
                    done: 100,
                    total: 100,
                    active: false,
                    direction: TransferDir::Download,
                }),
                cx,
            );
            assert!(!view.state().transfer.as_ref().unwrap().active);
            assert!(view.state().error.is_none());
            view.refresh_local(cx);
        });
        cx.quit();
    });
}
