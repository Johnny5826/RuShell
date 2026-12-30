use super::*;
use crate::{
    app::Confirm,
    rdp::{
        auto_login, rdp_file_bytes, CredentialStore, RdpChild, RdpLauncher, RdpPhase, RdpTab,
        AUTO_LOGIN,
    },
};
use fs_core::{CONNECTION_RDP, CONNECTION_SSH};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

#[derive(Default)]
struct Calls {
    paths: Vec<PathBuf>,
    targets: Vec<Vec<String>>,
    deleted: Vec<Vec<String>>,
    users: Vec<String>,
    events: Vec<&'static str>,
    launch_error: bool,
    store_error: bool,
    wait_error: bool,
    kill_error: bool,
    exit: Option<u32>,
}

type Trace = Rc<RefCell<Calls>>;
struct FakeLauncher(Trace);
struct RecordingCredentialStore(Trace);
struct FakeChild(Trace);

impl RdpLauncher for FakeLauncher {
    fn launch(&mut self, path: &Path) -> Result<Box<dyn RdpChild>, String> {
        assert!(path.is_file());
        let mut calls = self.0.borrow_mut();
        calls.paths.push(path.to_owned());
        calls.events.push("launch");
        if calls.launch_error {
            return Err("demo launcher error".into());
        }
        Ok(Box::new(FakeChild(self.0.clone())))
    }
}

impl RdpChild for FakeChild {
    fn try_wait(&mut self) -> Result<Option<u32>, String> {
        let mut calls = self.0.borrow_mut();
        if calls.wait_error {
            return Err("demo wait error".into());
        }
        Ok(calls.exit.take())
    }

    fn kill(&mut self) -> Result<(), String> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("kill");
        if calls.kill_error {
            return Err("demo kill error".into());
        }
        Ok(())
    }
}

impl CredentialStore for RecordingCredentialStore {
    fn store(&mut self, targets: &[String], user: &str, password: &str) -> Result<(), String> {
        assert!(password == "demo");
        let mut calls = self.0.borrow_mut();
        calls.events.push("store");
        calls.targets.push(targets.to_vec());
        calls.users.push(user.into());
        if calls.store_error {
            Err("demo store error".into())
        } else {
            Ok(())
        }
    }

    fn delete(&mut self, targets: &[String]) -> Result<(), String> {
        let mut calls = self.0.borrow_mut();
        calls.events.push("delete");
        calls.deleted.push(targets.to_vec());
        if calls.store_error {
            Err("demo delete error".into())
        } else {
            Ok(())
        }
    }
}

fn with_fakes() -> (TempDir, RuShellApp, Trace) {
    let (dir, mut a) = app(false);
    let calls = Trace::default();
    a.rdp_launcher = Box::new(FakeLauncher(calls.clone()));
    a.credential_store = Box::new(RecordingCredentialStore(calls.clone()));
    (dir, a, calls)
}

fn desktop() -> SessionConfig {
    SessionConfig::new_rdp("root", "Desktop", "192.0.2.15", r"DOMAIN\demo")
}

fn current(a: &RuShellApp) -> &RdpTab {
    a.current().unwrap().rdp.as_ref().unwrap()
}

#[test]
fn rdp_switches_protocol_validates_size_and_round_trips_options() {
    let mut f = Form::default();
    f.session.host = "192.0.2.15".into();
    f.session.authentication_type = AUTH_PUBLICKEY;
    f.session.terminal_encoding = "GBK".into();
    f.session
        .extra
        .insert(KEY_PATH.into(), "example.key".into());
    f.session.extra.insert(
        "private_key_passphrase".into(),
        String::from("fsv1:demo").into(),
    );
    f.path = "example.key".into();
    f.session.password = String::from("fsv1:demo");
    f.session.drivestoredirect = false;
    f.switch_type(CONNECTION_RDP);
    assert_eq!(
        (f.port.as_str(), f.width.as_str(), f.height.as_str()),
        ("3389", "1920", "1080")
    );
    assert!(!f.rdp_auto_login && !f.session.drivestoredirect);
    assert!(f.session.password.is_empty() && f.path.is_empty());
    assert_eq!(f.session.authentication_type, AUTH_PASSWORD);
    f.session.custom_size = true;
    for (w, h) in [
        ("", "1080"),
        ("640.5", "1080"),
        ("639", "480"),
        ("7681", "480"),
        ("640", "479"),
        ("640", "4321"),
        ("640", "-1"),
    ] {
        f.width = w.into();
        f.height = h.into();
        assert!(f.finish().unwrap_err().contains("远程桌面"));
    }
    // A disabled size field must not block saving an otherwise valid session.
    for (fullscreen, custom) in [(true, true), (true, false), (false, false)] {
        f.session.fullscreen = fullscreen;
        f.session.custom_size = custom;
        f.width.clear();
        f.height = "0".into();
        let s = f.finish().unwrap();
        assert_eq!((s.width, s.height), (1920, 1080));
    }
    f.password = "demo".into();
    f.session.authentication_type = AUTH_PUBLICKEY;
    f.session.custom_size = true;
    f.session.fullscreen = true;
    f.session.accelerate = true;
    f.session.drivestoredirect = false;
    f.rdp_auto_login = false;
    for (w, h) in [(640, 480), (7680, 4320)] {
        f.width = w.to_string();
        f.height = h.to_string();
        let saved = f.finish().unwrap();
        assert_eq!(saved.conection_type, 101);
        assert_eq!(saved.authentication_type, AUTH_PASSWORD);
        assert!(!saved.extra.keys().any(|k| k.starts_with("private_key_")));
        assert_eq!((saved.width, saved.height), (1920, 1080));
        assert!(
            saved.custom_size && saved.fullscreen && saved.accelerate && !saved.drivestoredirect
        );
        assert!(saved.password.is_empty());
        assert!(!auto_login(&saved));
        assert_eq!(Form::new(saved.clone()).finish().unwrap(), saved);
        let copy = duplicate(saved.clone());
        assert!(copy.is_rdp() && !auto_login(&copy));
        assert_ne!(copy.id, saved.id);
    }
    f.switch_type(CONNECTION_SSH);
    assert_eq!(f.port, "22");
    assert!(f.password.is_empty());
    assert_eq!(f.path, "example.key");
    assert_eq!(f.session.terminal_encoding, "GBK");
    assert_eq!(f.finish().unwrap().authentication_type, AUTH_PUBLICKEY);
    f.port = "".into();
    f.switch_type(CONNECTION_RDP);
    assert_eq!(f.port, "3389");
    f.port = "3391".into();
    f.switch_type(CONNECTION_SSH);
    f.switch_type(CONNECTION_RDP);
    assert_eq!(f.finish().unwrap().port, 3391);
    assert_eq!(f.password, "demo");
    assert!(f.session.accelerate && f.session.fullscreen && !f.rdp_auto_login);
    // Either protocol can explicitly use the other protocol's default port.
    f.port = "22".into();
    f.switch_type(CONNECTION_SSH);
    f.port = "3389".into();
    f.switch_type(CONNECTION_RDP);
    assert_eq!(f.port, "22");
    f.switch_type(CONNECTION_SSH);
    assert_eq!(f.port, "3389");
}

#[test]
fn existing_rdp_session_skips_ssh_and_legacy_secrets_until_edited() {
    let (dir, mut a, calls) = with_fakes();
    fs::write(
        a.paths.conn_dir.join("existing_connect_config.json"),
        r#"{
            "id":"existing", "conection_type":101, "port":3389, "host":"192.0.2.15",
            "user_name":"demo", "width":1920, "height":1080, "authentication_type":2,
            "password":"legacy", "access_time":0
        }"#,
    )
    .unwrap();
    a.reload();
    let session = a.store.find_session("existing").unwrap().clone();
    a.connect_session(session.clone(), None);
    assert!(a.password.is_none() && a.editor.is_none());
    let rdp = current(&a);
    assert_eq!(rdp.phase, RdpPhase::Running);
    assert!(rdp.credential_note.contains("旧密文"));
    assert_eq!(rdp.rdp_file, dir.path().join("rdp/existing.rdp"));
    assert_eq!(fs::read(&rdp.rdp_file).unwrap(), rdp_file_bytes(&session));
    assert_eq!(calls.borrow().events, ["launch"]);
    a.reload();
    let saved = a.store.find_session("existing").unwrap();
    assert_eq!(saved.password, "legacy");
    assert!(saved.access_time > 0);
    let mut form = Form::new(saved.clone());
    assert_eq!(form.finish().unwrap().password, "legacy");
    form.password = "demo".into();
    form.rdp_auto_login = true;
    form.port = "3390".into();
    a.save_editor(&form).unwrap();
    a.reconnect();
    assert!(a.pending_rdp.is_some());
    a.approve_rdp(true);
    assert_eq!(
        calls.borrow().events,
        ["launch", "delete", "kill", "store", "launch"]
    );
    assert_eq!(
        calls.borrow().targets[0],
        ["TERMSRV/192.0.2.15", "TERMSRV/192.0.2.15:3390"]
    );
    assert_eq!(calls.borrow().users, ["demo"]);
    assert_eq!(current(&a).session.port, 3390);
    assert!(current(&a).credential_note.contains("已写入"));
    assert_eq!(a.tabs.len(), 1);
}

#[test]
fn rdp_login_opt_out_unreadable_password_and_store_failure_still_launch() {
    for (password, enabled, failed, note, writes) in [
        ("".to_string(), true, false, "未保存", 0),
        ("fsv1:".into(), true, false, "未保存", 0),
        ("fsv1:~1~x".into(), true, false, "未保存", 0),
        (String::from("fsv1:demo"), false, false, "未保存", 0),
        (String::from("fsv1:demo"), false, true, "未保存", 0),
        (String::from("fsv1:demo"), true, true, "store error", 1),
        (String::from("fsv1:demo"), true, false, "已写入", 1),
    ] {
        let (_dir, mut a, calls) = with_fakes();
        let mut session = desktop();
        session.password = password;
        session.extra.insert(AUTO_LOGIN.into(), enabled.into());
        calls.borrow_mut().store_error = failed;
        a.connect_session(session, None);
        assert_eq!(a.pending_rdp.is_some(), writes == 1);
        if writes == 1 {
            a.approve_rdp(true);
        }
        assert!(a.password.is_none() && a.editor.is_none());
        let rdp = current(&a);
        assert_eq!(rdp.phase, RdpPhase::Running);
        assert!(rdp.launched_at.is_some() && rdp.error.is_none());
        assert!(rdp.credential_note.contains(note));
        let mut expected = rdp.session.clone();
        expected
            .extra
            .insert(AUTO_LOGIN.into(), (writes == 1 && !failed).into());
        assert_eq!(fs::read(&rdp.rdp_file).unwrap(), rdp_file_bytes(&expected));
        assert_eq!(calls.borrow().targets.len(), writes);
        assert_eq!(calls.borrow().paths, std::slice::from_ref(&rdp.rdp_file));
        if writes == 1 {
            assert_eq!(calls.borrow().targets[0], ["TERMSRV/192.0.2.15"]);
            assert_eq!(calls.borrow().users[0], r"DOMAIN\demo");
        }
        if failed {
            assert!(!rdp.credential_note.contains("demo"));
        }
    }
}

#[test]
fn rdp_invalid_endpoint_or_file_error_never_writes_credentials_or_launches() {
    let (dir, mut a, calls) = with_fakes();
    let mut s = desktop();
    s.password = String::from("fsv1:demo");
    s.port = 0;
    a.connect_session(s.clone(), None);
    s.port = 3389;
    s.host = "\r\n\0".into();
    a.connect_session(s.clone(), None);
    assert!(a.tabs.is_empty() && a.password.is_none());
    s.host = "192.0.2.15".into();
    fs::write(dir.path().join("rdp"), "blocked").unwrap();
    a.connect_session(s, None);
    assert_eq!(a.tabs[0].status, Status::Error);
    assert_eq!(current(&a).phase, RdpPhase::Failed);
    assert!(current(&a)
        .error
        .as_deref()
        .unwrap()
        .contains("无法保存 .rdp"));
    assert!(calls.borrow().events.is_empty());
}

#[test]
fn rdp_launch_wait_restart_and_cleanup() {
    let (_dir, mut a, calls) = with_fakes();
    calls.borrow_mut().launch_error = true;
    a.connect_session(desktop(), None);
    let id = a.tabs[0].id;
    assert_eq!(a.tabs[0].status, Status::Error);
    assert_eq!(current(&a).phase, RdpPhase::Failed);
    assert_eq!(
        current(&a).error.as_deref(),
        Some("启动远程桌面失败 · demo launcher error")
    );
    assert!(current(&a).launched_at.is_none());
    calls.borrow_mut().launch_error = false;
    a.reconnect();
    a.pump_events();
    assert_eq!(a.tabs[0].status, Status::Connected);
    assert_eq!(current(&a).phase, RdpPhase::Running);
    assert_eq!(a.tabs[0].id, id);
    calls.borrow_mut().exit = Some(23);
    a.pump_events();
    assert_eq!(a.tabs[0].status, Status::Disconnected);
    assert_eq!(current(&a).phase, RdpPhase::Exited(23));
    assert!(current(&a).child.is_none());
    assert_eq!(
        a.tabs[0].error.as_deref(),
        Some("远程桌面已关闭（退出码 23）")
    );
    a.reconnect();
    calls.borrow_mut().wait_error = true;
    a.pump_events();
    assert_eq!(current(&a).phase, RdpPhase::Failed);
    assert_eq!(a.tabs[0].status, Status::Error);
    assert!(current(&a)
        .error
        .as_deref()
        .unwrap()
        .contains("demo wait error"));
    calls.borrow_mut().wait_error = false;
    a.pump_events();
    assert_eq!(current(&a).phase, RdpPhase::Running);
    assert!(current(&a).error.is_none());
    assert!(!current(&a).wait_error);
    assert_eq!(a.tabs[0].status, Status::Connected);
    a.reconnect();
    assert_eq!(
        calls.borrow().events,
        ["launch", "launch", "launch", "kill", "launch"]
    );
    a.config.confirm_close = true;
    a.close_tab(0);
    assert!(matches!(a.confirm.take(), Some(Confirm::Close(target)) if target == id));
    a.remove_tab(0);
    assert!(a.quick_open());
    assert_eq!(calls.borrow().events.last(), Some(&"kill"));
    a.config.confirm_close = false;
    calls.borrow_mut().events.clear();
    a.connect_session(desktop(), None);
    a.close_tab(0);
    a.connect_session(desktop(), None);
    let file = current(&a).rdp_file.clone();
    assert!(file.is_file());
    a.shutdown();
    assert!(!file.exists());
    drop(a);
    assert_eq!(calls.borrow().events, ["launch", "kill", "launch", "kill"]);
}

#[test]
fn data_dir_switch_keeps_open_rdp_and_leaves_its_old_launch_file_alone() {
    let (source, mut a, calls) = with_fakes();
    let target = tempdir().unwrap();
    a.paths.anchor_dir = source.path().to_owned();
    a.paths.location_file = source.path().join("data-location.txt");
    a.connect_session(desktop(), None);
    let original = current(&a).rdp_file.clone();
    let bytes = fs::read(&original).unwrap();
    a.switch_data_dir(target.path(), false).unwrap();
    assert!(current(&a).child.is_some());
    assert!(!calls.borrow().events.contains(&"kill"));
    a.connect_session(desktop(), None);
    let new = current(&a).rdp_file.clone();
    assert!(new.starts_with(target.path().join("rdp")));
    a.remove_tab(0);
    assert_eq!(fs::read(original).unwrap(), bytes);
    a.remove_tab(0);
    assert!(!new.exists());
}

#[test]
fn rdp_file_remains_until_the_last_tab_closes() {
    let (_dir, mut a, _) = with_fakes();
    let s = desktop();
    a.connect_session(s.clone(), None);
    a.connect_session(s, None);
    let path = current(&a).rdp_file.clone();
    a.remove_tab(0);
    assert!(path.is_file());
    a.remove_tab(0);
    assert!(!path.exists());
}

#[test]
fn rdp_kill_failure_keeps_child_for_retry_and_drop_closes_it() {
    let (_dir, mut a, calls) = with_fakes();
    a.connect_session(desktop(), None);
    calls.borrow_mut().kill_error = true;
    a.reconnect();
    assert_eq!(calls.borrow().events, ["launch", "kill"]);
    assert!(current(&a).child.is_some());
    assert!(current(&a)
        .error
        .as_deref()
        .unwrap()
        .contains("demo kill error"));
    calls.borrow_mut().kill_error = false;
    drop(a);
    assert_eq!(calls.borrow().events, ["launch", "kill", "kill"]);
}

#[test]
fn rdp_quick_submit_password_is_optional_and_remember_controls_local_storage() {
    for remember in [false, true] {
        for password in ["", "demo"] {
            let (_dir, mut a, calls) = with_fakes();
            a.open_quick_dialog();
            let f = &mut a.drafts[0];
            f.switch_type(CONNECTION_RDP);
            f.session.host = "192.0.2.15".into();
            f.session.user_name = "demo".into();
            f.password = password.into();
            f.remember = remember;
            a.submit_form();
            assert!(!a.quick_dialog && !a.modal() && !a.quick_open());
            assert!(a.password.is_none() && a.drafts.is_empty());
            assert_eq!(current(&a).phase, RdpPhase::Running);
            assert_eq!(calls.borrow().paths.len(), 1);
            assert!(calls.borrow().targets.is_empty());
            a.reload();
            assert_eq!(a.store.sessions().len(), usize::from(remember));
            if remember {
                let saved = &a.store.sessions()[0];
                assert!(saved.is_rdp() && !auto_login(saved));
                assert!(saved.password.is_empty());
                assert_eq!(
                    saved_password(saved, a.secrets.as_ref())
                        .unwrap()
                        .as_deref()
                        .unwrap_or_default(),
                    password
                );
                assert!(!saved.drivestoredirect);
            }
        }
    }
}

#[test]
fn mixed_tabs_do_not_dispatch_input_probe_or_sftp_to_rdp() {
    let (_dir, mut a, calls) = with_fakes();
    a.add_demo(None);
    a.connect_session(desktop(), None);
    a.pump_events();
    assert_eq!(a.active, 1);
    assert!(!a.tabs[1].input(b"exit".to_vec()));
    assert_eq!(a.send_command("exit", false, true), 0);
    assert_eq!(a.send_command("echo both", true, true), 1);
    assert!(a.tabs[0].terminal.contents(0).contains("\nboth\n"));
    let t = &a.tabs[1];
    assert_eq!(t.status, Status::Connected);
    assert!(t.connection.is_none() && !t.shell_requested && t.probe_req.is_none());
    assert!(t.list_req.is_none() && t.transfer_req.is_none() && !t.monitor.connected);
    assert_eq!(t.req_id, 1);
    a.select_tab(a.tab_count());
    a.drafts[0].session.host = "draft".into();
    a.select_tab(1);
    a.close_tab(0);
    assert_eq!(a.active, 0);
    assert!(!a.focus_terminal);
    assert_eq!(current(&a).phase, RdpPhase::Running);
    a.remove_tab(0);
    assert!(a.quick_open());
    assert_eq!(a.drafts[0].session.host, "draft");
    assert_eq!(calls.borrow().events, ["launch", "kill"]);
}

#[test]
fn editing_one_off_rdp_does_not_remember_temporary_password() {
    let (_dir, mut a, _) = with_fakes();
    let mut session = desktop();
    session.password = String::from("fsv1:demo");
    a.request_rdp_connection(session, None);
    a.edit_rdp_tab();
    let form = a.editor.take().unwrap();
    assert!(form.password.is_empty() && form.session.password.is_empty());
}

#[test]
fn export_uses_latest_saved_settings_and_cleanup_preserves_export() {
    let (dir, mut a, _) = with_fakes();
    let mut session = desktop();
    a.request_rdp_connection(session.clone(), None);
    session.host = "192.0.2.32".into();
    a.store.upsert_session(session.clone()).unwrap();
    a.export_current();
    let path = std::path::PathBuf::from(
        a.toast
            .as_ref()
            .unwrap()
            .0
            .strip_prefix("已另存至 ")
            .unwrap(),
    );
    assert!(path.starts_with(dir.path()));
    a.remove_tab(0);
    assert_eq!(
        std::fs::read(path).unwrap(),
        crate::rdp::rdp_file_bytes(&session)
    );
}

#[test]
fn demo_flag_only_affects_the_startup_demo_tab() {
    let dir = tempdir().unwrap();
    let mut a = RuShellApp::load(AppArgs {
        data_dir: Some(dir.path().into()),
        demo_rdp_edit: true,
        ..Default::default()
    })
    .unwrap();
    let calls = Trace::default();
    a.rdp_launcher = Box::new(FakeLauncher(calls.clone()));
    a.credential_store = Box::new(RecordingCredentialStore(calls.clone()));
    let mut form = a.editor.take().unwrap();
    form.rdp_auto_login = false;
    form.session.host = "192.0.2.99".into();
    a.save_editor(&form).unwrap();
    a.reconnect();
    assert!(a.tabs[0].demo);
    assert_eq!(current(&a).session.host, "192.0.2.99");
    assert!(calls.borrow().events.is_empty());
    let mut session = desktop();
    session.password = String::from("fsv1:demo");
    session.extra.insert(AUTO_LOGIN.into(), true.into());
    session.access_time = 0;
    a.store.upsert_session(session.clone()).unwrap();
    a.connect_session(session, None);
    a.approve_rdp(true);
    assert_eq!(a.tabs.len(), 2);
    assert!(!a.tabs[1].demo);
    assert_eq!(calls.borrow().events, ["store", "launch"]);
    assert!(
        a.store
            .find_session(&a.tabs[1].session.id)
            .unwrap()
            .access_time
            > 0
    );
}

#[test]
fn disabling_auto_login_cleans_old_targets_only_after_a_successful_save() {
    let (_dir, mut a, calls) = with_fakes();
    let mut old = desktop();
    old.extra.insert(AUTO_LOGIN.into(), true.into());
    old.port = 3391;
    a.store.upsert_session(old.clone()).unwrap();
    let mut form = Form::new(old);
    form.rdp_auto_login = false;
    form.session.parent_id = "missing".into();
    assert!(a.save_editor(&form).is_err());
    assert!(calls.borrow().deleted.is_empty());
    form.session.parent_id = "root".into();
    a.save_editor(&form).unwrap();
    assert_eq!(
        calls.borrow().deleted[0],
        ["TERMSRV/192.0.2.15", "TERMSRV/192.0.2.15:3391"]
    );
}

#[test]
fn deleting_rdp_session_removes_file_and_unreferenced_credentials() {
    let (dir, mut a, calls) = with_fakes();
    let session = desktop();
    a.store.upsert_session(session.clone()).unwrap();
    let path = crate::rdp::write_rdp_file(dir.path(), &session).unwrap();

    a.confirm_action(Confirm::Session(session.id.clone()));

    assert!(!path.exists());
    assert_eq!(
        calls.borrow().deleted,
        vec![vec!["TERMSRV/192.0.2.15".to_owned()]]
    );
}

#[test]
fn deleting_rdp_session_keeps_shared_credentials() {
    let (dir, mut a, calls) = with_fakes();
    let first = desktop();
    let mut second = desktop();
    second.id = fs_core::SessionConfig::gen_id();
    a.store.upsert_session(first.clone()).unwrap();
    a.store.upsert_session(second.clone()).unwrap();
    let path = crate::rdp::write_rdp_file(dir.path(), &first).unwrap();

    a.confirm_action(Confirm::Session(first.id.clone()));

    assert!(!path.exists());
    assert!(calls.borrow().deleted.is_empty());
}

#[test]
fn deleting_folder_cleans_nested_rdp_sessions() {
    let (dir, mut a, calls) = with_fakes();
    let folder = a.store.new_folder("root", "RDP").unwrap();
    let child = a.store.new_folder(&folder.id, "Nested").unwrap();
    let mut first = desktop();
    first.parent_id = folder.id.clone();
    let mut second = desktop();
    second.id = fs_core::SessionConfig::gen_id();
    second.parent_id = child.id.clone();
    a.store.upsert_session(first.clone()).unwrap();
    a.store.upsert_session(second.clone()).unwrap();
    let first_path = crate::rdp::write_rdp_file(dir.path(), &first).unwrap();
    let second_path = crate::rdp::write_rdp_file(dir.path(), &second).unwrap();

    a.confirm_action(Confirm::Folder(folder.id));

    assert!(!first_path.exists() && !second_path.exists());
    assert_eq!(calls.borrow().deleted.len(), 1);
}

#[test]
fn editing_rdp_host_clears_old_termsrv_targets() {
    let (_dir, mut a, calls) = with_fakes();
    let old = desktop();
    a.store.upsert_session(old.clone()).unwrap();
    let mut form = Form::new(old.clone());
    form.session.host = "192.0.2.99".into();
    calls.borrow_mut().store_error = true;
    a.save_editor(&form).unwrap();
    assert_eq!(
        calls.borrow().deleted,
        vec![vec!["TERMSRV/192.0.2.15".to_string()]]
    );
    assert_toast(&a, "会话已保存，但未能清除旧 Windows 凭据");
}

#[test]
fn endpoint_validation_accepts_ipv6_and_rejects_embedded_port() {
    let mut session = desktop();
    session.host = "2001:db8::15".into();
    assert!(crate::credentials::valid_endpoint(&session).is_ok());
    session.host = "[2001:db8::15]".into();
    assert!(crate::credentials::valid_endpoint(&session).is_ok());
    session.host = "192.168.1.10:3390".into();
    assert_eq!(
        crate::credentials::valid_endpoint(&session),
        Err("主机地址包含端口或非法冒号，请分别填写主机与端口")
    );
}

#[test]
fn consent_binds_password_and_never_writes_on_cancel_one_time_or_demo() {
    let (_dir, mut app, calls) = with_fakes();
    let mut session = desktop();
    assert!(!auto_login(&session) && !session.drivestoredirect);
    session.drivestoredirect = true;
    app.connect_session(session.clone(), None);
    assert_eq!(app.dialog_name(), Some("远程桌面连接授权"));
    app.cancel_dialog();
    assert!(app.tabs.is_empty() && app.pending_rdp.is_none() && calls.borrow().events.is_empty());
    app.connect_session(session.clone(), None);
    app.submit_form();
    assert_eq!(calls.borrow().events, ["launch"]);
    session.drivestoredirect = false;
    session.extra.insert(AUTO_LOGIN.into(), true.into());
    app.secrets.set(&password_key(&session.id), "demo").unwrap();
    app.connect_session(session.clone(), None);
    assert!(app.pending_rdp.as_ref().unwrap().password.is_some());
    app.approve_rdp(false);
    assert_eq!(calls.borrow().events, ["launch", "launch"]);
    assert!(current(&app).credential_note.contains("仅本次"));
    app.connect_session(session.clone(), None);
    app.approve_rdp(true);
    assert_eq!(
        calls.borrow().events,
        ["launch", "launch", "store", "launch"]
    );
    session.drivestoredirect = true;
    app.connect_rdp_with(session, None, true, false);
    assert!(app.pending_rdp.is_none() && current(&app).credential_note.contains("演示"));
    assert_eq!(calls.borrow().targets.len(), 1);
}
