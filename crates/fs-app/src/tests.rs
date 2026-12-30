use crate::{
    app::{restored_position, AppArgs, RuShellApp},
    connection::Status,
    credentials::{
        authentication, decode_legacy_fsv1 as decode, duplicate, password_key, saved_password,
        Form, KEY_PATH,
    },
    files::unique_name,
    forms::Field,
    layout::bottom_height,
    sessions::folder_path,
};
use fs_core::{AppConfig, SessionConfig, AUTH_PASSWORD, AUTH_PUBLICKEY};
use fs_panels::FileAction;
use fs_ssh::SshAuth;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use tempfile::{tempdir, TempDir};

mod data_dir;
mod rdp;
mod security;

fn app(demo: bool) -> (TempDir, RuShellApp) {
    let dir = tempdir().unwrap();
    let app = RuShellApp::load(AppArgs {
        data_dir: Some(dir.path().to_path_buf()),
        demo,
        ..Default::default()
    })
    .unwrap();
    (dir, app)
}

#[test]
fn cli_parsing() {
    let args = AppArgs::parse(["--demo", "--data-dir", "data dir"].map(String::from)).unwrap();
    assert!(args.demo);
    assert!(!args.demo_rdp && !args.demo_rdp_edit);
    let rdp = AppArgs::parse(["--demo-rdp".into()]).unwrap();
    assert!(rdp.demo_rdp && !rdp.demo_rdp_edit && !rdp.demo);
    let edit = AppArgs::parse(["--demo-rdp-edit".into()]).unwrap();
    assert!(edit.demo_rdp && edit.demo_rdp_edit && !edit.demo);
    assert_eq!(args.data_dir.as_deref(), Some(Path::new("data dir")));
    for args in [
        vec!["--data-dir"],
        vec!["--data-dir", "--demo"],
        vec!["--unknown"],
    ] {
        assert!(AppArgs::parse(args.into_iter().map(str::to_owned)).is_err());
    }
}
#[test]
fn saved_password_compatibility() {
    assert!(decode("unknown").is_none());
    assert!(decode("fsv1:~1~x").is_none());
    assert_eq!(decode("fsv1:old").unwrap(), "old");
    assert_eq!(decode("fsv1:~1~3e3f3735").as_deref(), Some("demo"));
}
#[test]
fn editor_validation_copy_and_key_auth() {
    let (_dir, mut a) = app(false);
    let mut form = Form::default();
    assert!(form.finish().is_err());
    form.session.host = " localhost ".into();
    for port in ["", "-1", "0", "65536", "invalid"] {
        form.port = port.into();
        assert!(form.finish().is_err());
    }
    form.port = "65535".into();
    form.password = "demo".into();
    let saved = form.finish().unwrap();
    assert_eq!(saved.parent_id, "root");
    assert_eq!(saved.name, "localhost");
    let mut form = Form::new(saved.clone());
    assert_eq!(form.finish().unwrap().password, saved.password);
    form.session.authentication_type = AUTH_PUBLICKEY;
    assert!(form.finish().is_err());
    a.connect_session(form.session.clone(), None);
    assert!(a.editor.is_some() && a.tabs.is_empty());
    form.path = "example.key".into();
    form.passphrase = "demo".into();
    let session = form.finish().unwrap();
    a.save_editor(&form).unwrap();
    a.reload();
    let loaded = a.store.find_session(&session.id).unwrap();
    assert!(loaded.password.is_empty());
    assert_eq!(loaded.extra[KEY_PATH], "example.key");
    assert!(
        matches!(authentication(loaded,a.secrets.as_ref()),Ok(SshAuth::PrivateKey{path,passphrase:Some(p)}) if path==Path::new("example.key") && p=="demo")
    );
    let copy = duplicate(loaded.clone());
    assert_ne!(copy.id, loaded.id);
    assert_eq!(copy.name, "localhost 副本");
    assert_eq!(copy.extra, loaded.extra);
}
#[test]
fn filenames_and_layout() {
    assert_eq!(
        unique_name("data.tar.gz", |s| ["data.tar.gz", "data.tar (1).gz"]
            .contains(&s)),
        "data.tar (2).gz"
    );
    assert_eq!(unique_name(".env", |s| s == ".env"), ".env (1)");
    assert_eq!(unique_name("照片", |_| false), "照片");
    assert_eq!(bottom_height(250., 734.), 250.);
    assert_eq!(bottom_height(1000., 500.), 355.);
    assert_eq!(bottom_height(-2., 500.), 170.);
}

#[test]
fn idle_polling_uses_low_frequency_timer() {
    let (_dir, app) = app(false);
    assert_eq!(app.poll_delay_ms(), 220);
}
#[test]
fn position_restore_requires_a_visible_title_bar() {
    let screen = Some((1920., 1080.));
    let restore = |x, y| restored_position((x, y), 1200., screen);
    assert_eq!(restore(300., 150.), Some((300., 150.)));
    assert!(restore(-1100., -8.).is_some());
    assert!(restore(1820., 980.).is_some());
    for (x, y) in [
        (0., 0.),
        (-1101., 0.),
        (1920., 300.),
        (0., -700.),
        (100., 981.),
        (f32::NAN, 20.),
        (0., f32::INFINITY),
    ] {
        assert_eq!(restore(x, y), None);
    }
    assert_eq!(restored_position((250., 100.), 1200., None), None);
}

#[test]
fn config_store_and_theme_roundtrip() {
    let (dir, mut a) = app(false);
    let root = a.store.new_folder("root", "A").unwrap();
    let sub = a.store.new_folder(&root.id, "B").unwrap();
    assert_eq!(folder_path(&a.store, &sub.id), "/A/B");
    a.store
        .upsert_session(SessionConfig::new(
            &sub.id,
            "demo",
            "127.0.0.1",
            2222,
            "demo",
        ))
        .unwrap();
    a.config.theme = "Dracula".into();
    a.config.en_font_name = "JetBrainsMono.ttf".into();
    a.shade = 61;
    a.sessions_width = 270.;
    a.show_bottom = false;
    a.config.layout.left_side_width = 500.;
    a.config.layout.window_bounds_height = 10.;
    a.save();
    let b = RuShellApp::load(AppArgs {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(b.themes[b.theme_index].name, "Dracula");
    assert_eq!(
        (b.shade, b.sessions_width, b.show_bottom),
        (50, 270., false)
    );
    assert_eq!(
        (
            b.config.layout.left_side_width,
            b.config.layout.window_bounds_height
        ),
        (320., 640.)
    );
    assert_eq!(b.store.sessions().len(), 1);
    assert_eq!(b.store.folders().len(), 2);
    assert_eq!(b.config.en_font_name, "JetBrainsMono.ttf");
    assert_eq!(b.config.theme, "Dracula");
    let mut cfg = AppConfig {
        theme: "missing".into(),
        ..Default::default()
    };
    cfg.download_path = dir.path().join("download").to_string_lossy().into();
    fs_core::save_config(&a.paths.config_path, &cfg).unwrap();
    let b = RuShellApp::load(AppArgs {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(b.config.theme, "Default");
    assert_eq!(b.themes[b.theme_index].background, fs_core::Rgb(0, 41, 69));
}

#[test]
fn font_labels_preserve_variants_and_hide_only_the_ttf_extension() {
    use crate::dialogs::font_display_name;
    for (file, label) in [
        ("DejaVuSansMono.ttf", "DejaVuSansMono"),
        ("JetBrainsMono.ttf", "JetBrainsMono"),
        ("Consola.ttf", "Consolas"),
        ("Inconsolatat.ttf", "Inconsolata"),
        ("UbuntuMono-Regular.ttf", "UbuntuMono-Regular"),
        ("Font.v2.TTF", "Font.v2"),
        ("Other", "Other"),
        ("Other.otf", "Other.otf"),
    ] {
        assert_eq!(font_display_name(file), label);
    }
}

#[test]
fn unavailable_download_directory_falls_back_and_notifies() {
    let (dir, mut a) = app(false);
    let file = dir.path().join("file");
    fs::write(&file, b"").unwrap();
    a.config.download_path = file.to_string_lossy().into_owned();
    a.save();
    let b = RuShellApp::load(AppArgs {
        data_dir: Some(dir.path().to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(b.paths.download_dir, dir.path().join("downloads"));
    assert_eq!(Path::new(&b.config.download_path), b.paths.download_dir);
    assert_toast(&b, "原下载目录不可用，已使用数据目录下的 downloads。");
}

#[test]
fn multiple_quick_tabs_keep_drafts_and_active_tab() {
    let (_dir, mut a) = app(false);
    a.drafts[0].session.host = "one".into();
    a.select_tab(a.tab_count());
    a.drafts[1].session.host = "two".into();
    a.select_tab(0);
    assert_eq!(a.drafts[0].session.host, "one");
    a.add_demo(None);
    assert_eq!(a.tab_count(), 2);
    assert_eq!(a.drafts[0].session.host, "two");
    a.select_tab(1);
    a.close_tab(0);
    assert!(a.quick_open());
    assert_eq!(a.active, 0);
    assert_eq!(a.drafts[0].session.host, "two");
    a.close_tab(0);
    assert_eq!(a.tab_count(), 1);
    assert_eq!(a.drafts[0].session.host, "");
}
#[test]
fn quick_dialog_resets_only_the_active_draft_and_closes_with_its_tab() {
    let (_dir, mut a) = app(false);
    assert!(a.quick_open() && !a.quick_dialog && !a.modal());
    assert_eq!(a.dialog_name(), None);
    a.drafts[0].session.host = "first".into();
    a.select_tab(a.tab_count());
    a.drafts[1].session.host = "old".into();
    a.drafts[1].error = "old error".into();
    a.drafts[1].remember = true;
    a.selected = "previous".into();
    a.notify("old warning");
    a.open_quick_dialog();
    assert!(a.quick_dialog && a.modal());
    assert_eq!(a.dialog_name(), Some("新增连接"));
    assert_eq!((a.active, a.tab_count()), (1, 2));
    assert_eq!(a.drafts[0].session.host, "first");
    assert!(a.drafts[1].session.host.is_empty() && a.drafts[1].error.is_empty());
    assert!(!a.drafts[1].remember && a.selected.is_empty() && a.toast.is_none());

    a.change_field(Field::Host, "second");
    assert_eq!(a.drafts[1].session.host, "second");
    a.select_tab(0);
    assert!(!a.quick_dialog && !a.modal());
    a.open_quick_dialog();
    a.remove_tab(0);
    assert!(a.quick_open() && !a.quick_dialog && !a.modal());
    a.open_quick_dialog();
    a.change_field(Field::Host, "localhost");
    a.submit_form();
    assert!(a.password.is_some());
    a.add_demo(None);
    assert!(!a.quick_open() && !a.quick_dialog && !a.modal());
    a.open_quick_dialog();
    assert!(!a.quick_dialog && !a.modal());
}

#[test]
fn quick_dialog_keeps_errors_and_returns_from_the_password_prompt() {
    let (_dir, mut a) = app(false);
    a.open_quick_dialog();
    a.submit_form();
    assert!(a.quick_dialog && !a.drafts[0].error.is_empty());
    assert_eq!(a.dialog_name(), Some("新增连接"));
    a.change_field(Field::Host, "127.0.0.1");
    a.change_field(Field::Port, "2222");
    a.change_field(Field::User, "demo");
    a.drafts[0].remember = true;
    a.submit_form();
    assert_eq!(a.dialog_name(), Some("输入密码"));
    assert!(a.quick_dialog && a.password.as_ref().unwrap().2);
    a.change_field(Field::Prompt, "demo");
    a.cancel_dialog();
    assert!(a.password.is_none() && a.quick_dialog);
    assert_eq!(a.dialog_name(), Some("新增连接"));
    let f = &a.drafts[0];
    assert_eq!(f.session.host, "127.0.0.1");
    assert_eq!(f.port, "2222");
    assert_eq!(f.session.user_name, "demo");
    assert!(f.remember && f.password.is_empty());
    a.cancel_dialog();
    assert!(a.quick_open() && !a.quick_dialog && !a.modal());
    assert!(a.store.sessions().is_empty() && a.tabs.is_empty());
    a.open_quick_dialog();
    assert!(a.drafts[0].session.host.is_empty() && !a.drafts[0].remember);
    assert_eq!(a.drafts[0].port, "22");
}

#[test]
fn quick_dialog_routes_fields_to_the_visible_connection_form() {
    let (_dir, mut a) = app(false);
    a.open_quick_dialog();
    a.change_field(Field::Host, "localhost");
    a.change_field(Field::Password, "demo");
    a.drafts[0].session.authentication_type = AUTH_PUBLICKEY;
    a.submit_form();
    assert!(a.quick_dialog && !a.drafts[0].error.is_empty());
    a.change_field(Field::KeyPath, "example.key");
    a.change_field(Field::Passphrase, "example");
    a.drafts[0].switch_type(fs_core::CONNECTION_RDP);
    let f = &a.drafts[0];
    assert_eq!(f.port, "3389");
    assert!(f.path.is_empty() && f.password.is_empty());
    assert!(!f.rdp_auto_login && !f.session.drivestoredirect);
    a.change_field(Field::Port, "3390");
    a.drafts[0].rdp_auto_login = false;
    a.drafts[0].session.drivestoredirect = true;
    a.drafts[0].switch_type(fs_core::CONNECTION_SSH);
    let f = &a.drafts[0];
    assert_eq!(f.session.authentication_type, AUTH_PUBLICKEY);
    assert_eq!(f.path, "example.key");
    assert_eq!(f.passphrase, "example");
    assert_eq!(f.password, "demo");
    assert_eq!(f.port, "22");
    a.drafts[0].switch_type(fs_core::CONNECTION_RDP);
    let f = &a.drafts[0];
    assert_eq!(f.port, "3390");
    assert!(!f.rdp_auto_login && f.session.drivestoredirect);
    a.cancel_dialog();

    a.edit(SessionConfig::new("root", "", "", 22, ""));
    a.change_field(Field::Host, "edited");
    assert_eq!(a.editor.as_ref().unwrap().session.host, "edited");
    assert!(a.drafts[0].session.host.is_empty());
}

#[test]
fn legacy_saves_no_cleartext_and_opens_password_prompt() {
    let (_dir, mut a) = app(false);
    let mut session = SessionConfig::new("root", "old", "localhost", 22, "demo");
    session.password = "legacy".into();
    a.connect_session(session, None);
    assert!(a.tabs.is_empty());
    let (_, text, remember, _) = a.password.unwrap();
    assert!(text.is_empty() && !remember);
}
#[test]
fn quick_password_prompt_keeps_remember_and_rejects_empty_submissions() {
    for remember in [false, true] {
        let (_dir, mut a) = app(false);
        a.drafts[0].session.host = "127.0.0.1".into();
        a.drafts[0].remember = remember;
        a.submit_quick();
        assert_eq!(a.drafts[0].error, "请输入密码");
        assert_eq!(a.password.as_ref().unwrap().2, remember);
        a.submit_password();
        assert!(a.password.is_some());
        assert_eq!(a.password.as_ref().unwrap().2, remember);
        assert!(a.tabs.is_empty() && a.store.sessions().is_empty());
        assert_toast(&a, "密码不能为空，请输入密码");
        a.password = None;
        a.reload();
        assert!(a.store.sessions().is_empty());
    }
}

fn assert_toast(a: &RuShellApp, expected: &str) {
    assert_eq!(a.toast.as_ref().map(|(s, _)| s.as_str()), Some(expected));
}

#[test]
fn key_editor_resumes_only_the_request_that_opened_it() {
    let (_dir, mut a) = app(false);
    let mut session = SessionConfig::new("root", "test", "127.0.0.1", 2222, "demo");
    session.authentication_type = AUTH_PUBLICKEY;
    for replace in [None, Some(41)] {
        a.connect_session(session.clone(), replace);
        let mut form = a.editor.take().unwrap();
        assert!(a.save_editor(&form).is_err());
        // Switching auth here exposes the continuation target without dialing a server.
        form.session.authentication_type = AUTH_PASSWORD;
        a.save_editor(&form).unwrap();
        let (saved, _, _, target) = a.password.take().unwrap();
        assert_eq!(saved.id, session.id);
        assert_eq!(target, replace);
    }
    a.connect_session(session.clone(), Some(42));
    a.editor = None;
    a.edit(session);
    let mut form = a.editor.take().unwrap();
    form.path = "example.key".into();
    a.save_editor(&form).unwrap();
    assert!(a.tabs.is_empty() && a.password.is_none());
}

#[test]
fn command_input_only_clears_after_delivery() {
    let (_dir, mut a) = app(true);
    a.send_all = true;
    a.tabs[0].status = Status::Disconnected;
    a.tabs[0].command = "pwd".into();
    a.submit_command();
    assert_eq!(a.tabs[0].command, "pwd");
    assert!(a.config.cmd_history.is_empty());
    assert_toast(&a, "没有已连接的终端");
    a.add_demo(None);
    a.select_tab(0);
    a.submit_command();
    assert!(a.tabs[0].command.is_empty());
    assert_eq!(a.config.cmd_history, ["pwd"]);
    a.select_tab(a.tab_count());
    a.send_command("ls", false, true);
    assert_toast(&a, "当前页不是终端");
    assert_eq!(a.config.cmd_history, ["pwd"]);
}

#[test]
fn sftp_stale_errors_are_ignored_and_failed_navigation_restores_path() {
    let (_dir, mut a) = app(true);
    let t = &mut a.tabs[0];
    t.list_req = Some(6);
    t.transfer_req = Some(7);
    t.pending_ops.extend([8, 9]);
    t.files.remote_path_input = "/missing".into();
    t.sftp_result(5, Err("stale".into()));
    assert!(t.files.error.is_none());
    assert_eq!(t.files.remote_path_input, "/missing");
    assert_eq!((t.list_req, t.transfer_req), (Some(6), Some(7)));
    t.sftp_result(6, Err("not found".into()));
    assert_eq!(t.files.error.as_deref(), Some("not found"));
    assert_eq!(t.files.remote_path_input, t.files.remote_dir);
    assert_eq!((t.list_req, t.transfer_req), (None, Some(7)));
    t.sftp_result(7, Err("transfer".into()));
    assert!(t.transfer_req.is_none());
    assert_eq!(t.files.error.as_deref(), Some("transfer"));
    t.sftp_result(8, Err("mkdir".into()));
    t.sftp_result(8, Err("duplicate".into()));
    t.sftp_result(7, Err("stale".into()));
    assert_eq!(t.files.error.as_deref(), Some("mkdir"));
    assert_eq!(t.pending_ops.len(), 1);
    t.end(Status::Disconnected, "closed".into());
    assert!(t.pending_ops.is_empty());
}

#[test]
fn demo_dispatch_and_history() {
    let (_dir, mut a) = app(true);
    assert!(a.tabs[0].monitor.cpu_history.len() >= 30);
    assert_eq!(a.tabs[0].monitor.hostname, "rushell-demo");
    let banner = a.tabs[0].terminal.contents(0);
    assert!(banner.contains("Welcome to RuShell"));
    assert!(banner.contains("Linux rushell-demo 6.6.0"));
    a.add_demo(None);
    assert_eq!(a.send_command("echo both", true, true), 2);
    for tab in &mut a.tabs {
        assert!(tab.terminal.contents(0).contains("\nboth\n"));
    }
    a.send_command("clear", false, true);
    a.send_command("pwd", false, true);
    assert!(a.tabs[1].terminal.contents(0).contains("/home/demo"));
    a.config.cmd_history = (0..201).map(|x| format!("echo {x}")).collect();
    a.send_command("echo 2", false, true);
    assert_eq!(a.config.cmd_history.len(), 200);
    assert_eq!(
        a.config
            .cmd_history
            .iter()
            .filter(|x| *x == "echo 2")
            .count(),
        1
    );
    assert_eq!(a.tabs[0].monitor.cmd_history, a.config.cmd_history);
    a.send_command("exit", false, false);
    assert_eq!(a.tabs[1].status, Status::Disconnected);
    assert!(!a.tabs[1].monitor.connected);
    assert_eq!(a.tabs[1].monitor.cmd_history[0], "exit");
    a.reconnect();
    assert_eq!(a.tabs.len(), 2);
    assert!(a.tabs[1].monitor.connected);
}

fn wait_for(
    a: &mut RuShellApp,
    label: &str,
    mut ready: impl FnMut(&mut crate::connection::TerminalTab) -> bool,
) {
    let start = Instant::now();
    loop {
        a.pump_events();
        let t = &mut a.tabs[0];
        if ready(t) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "{label} timeout, {:?} error={:?}, files={:?}, monitor={:?}",
            t.status,
            t.error,
            t.files.error,
            t.monitor.error
        );
        std::thread::sleep(Duration::from_millis(12));
    }
}
#[test]
#[ignore = "requires fs-ssh mock_server on isolated 127.0.0.1:2222"]
fn ssh_loopback() {
    let (dir, mut a) = app(false);
    let mut form = Form::new(SessionConfig::new(
        "root",
        "loopback",
        "127.0.0.1",
        2222,
        "demo",
    ));
    form.session.access_time = 0;
    a.open_quick_dialog();
    a.drafts[0] = Form::new(form.session.clone());
    a.drafts[0].remember = true;
    a.submit_form();
    assert_eq!(a.dialog_name(), Some("输入密码"));
    assert!(a.store.sessions().is_empty());
    let (_, text, remember, _) = a.password.as_mut().unwrap();
    assert!(*remember);
    *text = "demo".into();
    a.submit_form();
    assert!(!a.quick_dialog && !a.modal() && !a.quick_open());
    a.reload();
    let saved = a.store.find_session(&form.session.id).unwrap();
    assert_eq!(saved.access_time, 0);
    assert!(saved.password.is_empty());
    assert_eq!(
        saved_password(saved, a.secrets.as_ref())
            .unwrap()
            .as_deref(),
        Some("demo")
    );
    wait_for(&mut a, "first host key", |t| {
        t.error.as_deref() == Some("等待确认 SSH 主机密钥…")
    });
    assert_eq!(a.dialog_name(), Some("确认 SSH 主机密钥"));
    a.cancel_dialog();
    assert_eq!(a.tabs[0].status, Status::Error);
    assert!(a.read_known_hosts().unwrap().is_empty());
    a.reconnect();
    wait_for(&mut a, "second host key", |t| {
        t.error.as_deref() == Some("等待确认 SSH 主机密钥…")
    });
    a.pending_host_keys.front_mut().unwrap().remember = false;
    a.submit_form();
    wait_for(&mut a, "accept once", |t| t.status == Status::Connected);
    assert!(a.read_known_hosts().unwrap().is_empty());
    a.reconnect();
    wait_for(&mut a, "third host key", |t| {
        t.error.as_deref() == Some("等待确认 SSH 主机密钥…")
    });
    a.submit_form();
    println!("First-use key rejected, accepted once, then remembered");
    wait_for(&mut a, "shell, SFTP and probe", |t| {
        t.status == Status::Connected
            && t.files.remote_loaded
            && t.monitor.connected
            && t.terminal.contents(0).contains("demo@mock-server:~$")
    });
    a.reload();
    let saved = a.store.find_session(&form.session.id).unwrap();
    assert!(saved.access_time > 0);
    let t = &mut a.tabs[0];
    assert_eq!(t.session.access_time, saved.access_time);
    assert!(t.shell_requested);
    assert_eq!(t.monitor.hostname, "mock-server");
    assert_eq!(t.monitor.ip, "127.0.0.1");
    assert!(t
        .files
        .remote_entries
        .iter()
        .any(|e| e.name == "readme.txt"));
    assert_eq!(t.req_id, 4, "expected SftpHome, Exec, SftpList only");
    println!(
        "ShellOpened + prompt, {} SFTP entries, host={}, requests={}",
        t.files.remote_entries.len(),
        t.monitor.hostname,
        t.req_id - 1
    );
    let first = Instant::now();
    assert!(a.tabs[0].input(b"ls\r".to_vec()));
    wait_for(&mut a, "ls via terminal", |t| {
        t.terminal.contents(0).contains("hello.sh")
    });
    a.send_command("echo from-command", false, true);
    wait_for(&mut a, "command", |t| {
        t.terminal.contents(0).contains("\nfrom-command\n")
    });
    a.send_command("uname -a", false, true);
    wait_for(&mut a, "sidebar", |t| {
        t.terminal.contents(0).contains("GNU/Linux")
    });
    wait_for(&mut a, "second probe", |t| t.monitor.cpu_history.len() == 2);
    let second = first.elapsed();
    assert!(second >= Duration::from_millis(1750));
    wait_for(&mut a, "third probe", |t| t.monitor.cpu_history.len() == 3);
    assert!(first.elapsed() >= Duration::from_millis(3750));
    assert_eq!(a.tabs[0].req_id, 6);
    println!(
        "ls, echo, uname OK. Probe returns at 0, {:.2}, {:.2} s; {} total requests",
        second.as_secs_f32(),
        first.elapsed().as_secs_f32(),
        a.tabs[0].req_id - 1
    );
    assert_eq!(a.read_known_hosts().unwrap().len(), 1);
    let home = a.tabs[0].files.remote_dir.clone();
    let path = |name: &str| fs_panels::join_remote(&home, name);
    let missing = path(&SessionConfig::gen_id());
    a.tabs[0].files.remote_path_input = missing.clone();
    a.tabs[0].file_action(FileAction::RemoteListRequest(missing));
    wait_for(&mut a, "missing directory", |t| {
        t.list_req.is_none() && t.files.error.is_some()
    });
    assert_eq!(a.tabs[0].files.remote_path_input, home);
    assert_eq!(a.tabs[0].files.remote_dir, home);
    let found = |t: &crate::connection::TerminalTab, name: &str| {
        t.files.remote_entries.iter().any(|e| e.name == name)
    };
    let sub = format!("test-{}", SessionConfig::gen_id());
    let renamed = format!("{sub}-renamed");
    a.tabs[0].file_action(FileAction::RemoteMkdir { path: path(&sub) });
    wait_for(&mut a, "mkdir", |t| found(t, &sub));
    a.tabs[0].file_action(FileAction::RemoteRename {
        from: path(&sub),
        to: path(&renamed),
    });
    wait_for(&mut a, "rename", |t| found(t, &renamed) && !found(t, &sub));
    a.tabs[0].file_action(FileAction::RemoteDelete {
        path: path(&renamed),
        is_dir: true,
    });
    wait_for(&mut a, "rmdir", |t| !found(t, &renamed));
    let local = dir.path().join("fresh/sub");
    for file in ["readme.txt", "readme (1).txt"] {
        a.tabs[0].file_action(FileAction::DownloadRequest {
            remote: path("readme.txt"),
            local_dir: local.clone(),
        });
        wait_for(&mut a, "download", |t| {
            t.transfer_req.is_none() && t.files.transfer.is_none()
        });
        assert!(fs::read_to_string(local.join(file))
            .unwrap()
            .contains("mock-server"));
    }
    let request = FileAction::DownloadRequest {
        remote: path("readme.txt"),
        local_dir: local.clone(),
    };
    fs::write(local.join("readme.txt"), b"keep me").unwrap();
    a.tabs[0].file_action_with_policy(request.clone(), "ask");
    a.cancel_dialog();
    assert_eq!(fs::read(local.join("readme.txt")).unwrap(), b"keep me");
    a.tabs[0].file_action_with_policy(request, "ask");
    a.submit_form();
    wait_for(&mut a, "confirmed download", |t| t.transfer_req.is_none());
    assert!(fs::read_to_string(local.join("readme.txt"))
        .unwrap()
        .contains("mock-server"));
    let upload = format!("{sub}.txt");
    let another = format!("{sub} (1).txt");
    fs::write(local.join(&upload), b"round trip").unwrap();
    for file in [&upload, &another] {
        a.tabs[0].file_action(FileAction::UploadRequest {
            local: local.join(&upload),
            remote_dir: home.clone(),
        });
        wait_for(&mut a, "upload", |t| {
            t.files.transfer.is_none() && found(t, file)
        });
    }
    fs::write(local.join(&upload), b"replaced").unwrap();
    let request = FileAction::UploadRequest {
        local: local.join(&upload),
        remote_dir: home.clone(),
    };
    a.tabs[0].file_action_with_policy(request.clone(), "ask");
    wait_for(&mut a, "ask upload", |t| t.conflict.is_some());
    a.cancel_dialog();
    a.tabs[0].file_action_with_policy(request, "ask");
    wait_for(&mut a, "confirm upload", |t| t.conflict.is_some());
    a.submit_form();
    wait_for(&mut a, "confirmed upload", |t| t.transfer_req.is_none());
    fs::write(local.join(&upload), b"stub").unwrap();
    a.tabs[0].file_action_with_policy(
        FileAction::DownloadRequest {
            remote: path(&upload),
            local_dir: local.clone(),
        },
        "overwrite",
    );
    wait_for(&mut a, "overwrite download", |t| t.transfer_req.is_none());
    assert_eq!(fs::read(local.join(&upload)).unwrap(), b"replaced");
    a.tabs[0].file_action(FileAction::DownloadRequest {
        remote: path(&another),
        local_dir: local.clone(),
    });
    wait_for(&mut a, "read back", |t| t.transfer_req.is_none());
    assert_eq!(fs::read(local.join(&another)).unwrap(), b"round trip");
    for file in [&upload, &another] {
        a.tabs[0].file_action(FileAction::RemoteDelete {
            path: path(file),
            is_dir: false,
        });
        wait_for(&mut a, "delete", |t| !found(t, file));
    }
    a.send_command("exit", false, true);
    wait_for(&mut a, "logout", |t| t.status == Status::Disconnected);
    assert!(!a.tabs[0].monitor.connected);
    assert!(a.tabs[0].monitor.snapshot.is_none());
    let id = a.tabs[0].id;
    a.reconnect();
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(a.tabs[0].req_id, 1);
    assert_eq!(a.tabs[0].id, id);
    wait_for(&mut a, "reconnect", |t| {
        t.monitor.connected && t.files.remote_loaded
    });
    assert!(a.failed_transfers.is_empty());
    println!("SFTP mkdir/rename/delete, rename/ask/overwrite transfers, byte comparison, exit + reconnect OK");
    a.close_tab(0);
    assert!(a.confirm.is_some());
    a.confirm = None;
    a.remove_tab(0);
    a.connect_ssh(
        form.finish().unwrap(),
        None,
        SshAuth::Password("rejected-demo-value".into()),
        a.host_policy(),
    );
    wait_for(&mut a, "auth failure", |t| t.status == Status::Error);
    assert!(a.tabs[0].error.is_some());
    assert!(!a.tabs[0].monitor.connected);
    assert!(a.tabs[0].connection.is_none());
    a.reconnect(); // use the saved valid session in the same tab
    wait_for(&mut a, "corrected login", |t| {
        t.status == Status::Connected && t.monitor.connected
    });
    println!("Rejected password preserved the failed tab. Reconnect used the saved login.");
    a.remove_tab(0);
    let mut saved = a.store.find_session(&form.session.id).unwrap().clone();
    saved.password.clear();
    a.secrets.delete(&password_key(&saved.id)).unwrap();
    saved.extra.remove("credential_stored");
    saved.access_time = 0;
    a.store.upsert_session(saved.clone()).unwrap();
    a.connect_session(saved, None);
    let (_, text, remember, _) = a.password.as_mut().unwrap();
    assert!(!*remember);
    *text = "demo".into();
    a.submit_password();
    wait_for(&mut a, "one-off password", |t| {
        t.status == Status::Connected
    });
    a.reload();
    let saved = a.store.find_session(&form.session.id).unwrap();
    assert!(saved.access_time > 0);
    assert!(saved.password.is_empty());
    println!("Remembered and one-off passwords, access times and failed navigation OK");

    a.remove_tab(0);
    a.open_quick_dialog();
    a.change_field(Field::Host, "127.0.0.1");
    a.change_field(Field::Port, "2222");
    a.change_field(Field::User, "demo");
    a.change_field(Field::Password, "demo");
    a.drafts[0].remember = true;
    let direct_id = a.drafts[0].session.id.clone();
    a.submit_form();
    assert!(!a.quick_dialog && !a.modal() && !a.quick_open());
    wait_for(&mut a, "quick dialog with password", |t| {
        t.status == Status::Connected && t.shell_requested
    });
    a.reload();
    assert!(a.store.find_session(&direct_id).is_some());
}

#[test]
fn cli_demo_views_are_explicit_and_isolated() {
    assert!(AppArgs::parse(["--demo-view".into()]).is_err());
    assert!(AppArgs::parse(["--demo-view".into(), "bad".into()]).is_err());
    for view in [
        "quick",
        "quick-new",
        "quick-rdp",
        "host-key",
        "known-hosts",
        "data-security",
        "rdp-consent",
        "quick-param",
        "sessions",
        "editor",
        "password",
        "settings",
        "data-dir",
        "monitor",
        "files",
        "rdp",
        "rdp-edit",
    ] {
        let root = tempdir().unwrap();
        let mut args = AppArgs::parse(["--demo-view".into(), view.into()]).unwrap();
        args.data_dir = Some(root.path().to_owned());
        let mut a = RuShellApp::load(args).unwrap();
        match view {
            "quick" | "quick-new" => {
                assert!(a.quick_open() && a.store.sessions().len() >= 4);
                assert_eq!(a.quick_dialog, view == "quick-new");
                assert_eq!(a.modal(), view == "quick-new");
                assert!(!a.drafts[0].session.is_rdp());
                assert_eq!(a.drafts[0].port, "22");
            }
            "quick-rdp" => assert!(
                a.drafts[0].session.is_rdp()
                    && !a.drafts[0].rdp_auto_login
                    && !a.drafts[0].session.drivestoredirect
            ),
            "host-key" => assert_eq!(a.dialog_name(), Some("确认 SSH 主机密钥")),
            "known-hosts" => assert_eq!(a.dialog_name(), Some("已知主机")),
            "data-security" => assert_eq!(a.dialog_name(), Some("数据与安全")),
            "rdp-consent" => {
                assert_eq!(a.dialog_name(), Some("远程桌面连接授权"));
                a.approve_rdp(true);
            }
            "quick-param" => assert_eq!(a.dialog_name(), Some("输入命令参数")),
            "sessions" => assert!(a.show_sessions && a.store.sessions().len() >= 4),
            "editor" => assert!(a.editor.is_some()),
            "password" => assert!(a.password.is_some()),
            "settings" => assert!(a.settings),
            "data-dir" => {
                assert_eq!(a.dialog_name(), Some("更改数据目录"));
                a.submit_form();
                assert_eq!(a.paths.root, root.path());
                assert_eq!(a.dialog_name(), Some("设置"));
            }
            "monitor" | "files" => assert_eq!(a.current().unwrap().show_monitor, view == "monitor"),
            _ => {
                assert!(a.current().unwrap().rdp.is_some());
                assert_eq!(a.editor.is_some(), view == "rdp-edit");
            }
        }
        assert!(a.tabs.iter().all(|t| t.demo && t.connection.is_none()));
        a.shutdown();
    }
}
