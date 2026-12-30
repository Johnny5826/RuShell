use super::*;
use crate::{
    app::Confirm,
    connection::{HostKeyPrompt, TerminalTab},
    credentials::*,
};
use fs_security::MemorySecretStore;
use fs_ssh::{BackendCommand, BackendEvent, HostKeyPolicy};

fn sample() -> SessionConfig {
    SessionConfig::new("root", "sample", "192.0.2.42", 22, "demo")
}

#[test]
fn migration_is_retryable_and_credentials_do_not_round_trip_in_json() {
    let (_dir, mut a) = app(false);
    let mut s = sample();
    s.password = "fsv1:~1~3e3f3735".into();
    s.extra
        .insert("private_key_passphrase".into(), "fsv1:sample-value".into());
    a.store.upsert_session(s.clone()).unwrap();
    let secrets = MemorySecretStore::new();
    secrets.fail_sets(true);
    assert_eq!(migrate_legacy_credentials(&mut a.store, &secrets).len(), 2);
    assert_eq!(
        saved_password(&s, &secrets).unwrap().as_deref(),
        Some("demo")
    );
    assert_eq!(a.store.find_session(&s.id).unwrap().password, s.password);
    secrets.fail_sets(false);
    assert!(migrate_legacy_credentials(&mut a.store, &secrets).is_empty());
    assert!(migrate_legacy_credentials(&mut a.store, &secrets).is_empty());
    assert_eq!(secrets.snapshot().len(), 2);
    let json = fs::read_to_string(
        a.paths
            .conn_dir
            .join(format!("{}_connect_config.json", s.id)),
    )
    .unwrap();
    for text in ["fsv1:", "private_key_passphrase", "sample-value"] {
        assert!(!json.contains(text));
    }
    a.secrets = Box::new(secrets);
    a.reload();
    let saved = a.store.find_session(&s.id).unwrap();
    assert!(saved.password.is_empty());
    assert_eq!(saved.extra[PASSWORD_STORED], true);
    assert_eq!(saved.extra[PASSPHRASE_STORED], true);
    assert!(
        matches!(authentication(saved,a.secrets.as_ref()),Ok(SshAuth::Password(p)) if p=="demo")
    );
    let mut key = saved.clone();
    key.authentication_type = AUTH_PUBLICKEY;
    key.extra.insert(KEY_PATH.into(), "sample.key".into());
    assert!(
        matches!(authentication(&key,a.secrets.as_ref()),Ok(SshAuth::PrivateKey{passphrase:Some(p),..}) if p=="sample-value")
    );
    let copy = a.duplicate_session(saved.clone()).unwrap();
    assert_eq!(a.secrets.list_keys().unwrap().len(), 4);
    a.confirm_action(Confirm::Session(copy.id));
    assert_eq!(a.secrets.list_keys().unwrap().len(), 2);
    let mut form = Form::new(a.store.find_session(&s.id).unwrap().clone());
    form.clear_passphrase = true;
    a.save_editor(&form).unwrap();
    assert_eq!(a.secrets.list_keys().unwrap(), [password_key(&s.id)]);
    let mut form = Form::new(a.store.find_session(&s.id).unwrap().clone());
    form.clear_password = true;
    a.save_editor(&form).unwrap();
    assert!(a.secrets.list_keys().unwrap().is_empty());
    assert!(!a
        .store
        .find_session(&s.id)
        .unwrap()
        .extra
        .contains_key(PASSWORD_STORED));
}

#[test]
fn failed_writes_never_create_a_session_or_leave_an_orphan() {
    let (_dir, mut a) = app(false);
    let mut form = Form::new(sample());
    form.password = "example-value".into();
    let secrets = MemorySecretStore::new();
    secrets.fail_sets(true);
    a.secrets = Box::new(secrets);
    assert!(a.save_editor(&form).is_err());
    assert!(a.store.sessions().is_empty());
    a.password = Some((sample(), "example-value".into(), true, None));
    a.submit_password();
    assert!(a.password.is_some() && a.tabs.is_empty() && a.store.sessions().is_empty());
    let secrets = MemorySecretStore::new();
    secrets.fail_gets(true);
    assert!(matches!(
        authentication(&sample(), &secrets),
        Err(Credentials::SecretError(_))
    ));
    secrets.fail_gets(false);
    a.secrets = Box::new(secrets);
    form.session.parent_id = "missing".into();
    assert!(a.save_editor(&form).is_err());
    assert!(a.secrets.list_keys().unwrap().is_empty());
}

#[test]
fn deleting_folder_erases_ssh_secrets_and_switch_preserves_access() {
    let dir = tempdir().unwrap();
    let old = dir.path().join("old");
    let paths = fs_core::AppPaths::resolve_with_anchor(Some(&old), &old);
    let mut a = RuShellApp::load_from_paths(Default::default(), paths).unwrap();
    let folder = a.store.new_folder("root", "parent").unwrap();
    let mut form = Form::new(sample());
    form.session.parent_id = folder.id.clone();
    form.password = "test-value".into();
    a.save_editor(&form).unwrap();
    fs::write(old.join("secrets/test-index"), "opaque").unwrap();
    let target = dir.path().join("new");
    a.switch_data_dir(&target, true).unwrap();
    assert!(target.join(fs_core::DATA_MARKER).is_file());
    assert_eq!(
        fs::read(target.join("secrets/test-index")).unwrap(),
        b"opaque"
    );
    assert_eq!(
        saved_password(&a.store.sessions()[0], a.secrets.as_ref())
            .unwrap()
            .as_deref(),
        Some("test-value")
    );
    a.confirm_action(Confirm::Folder(folder.id));
    assert!(a.secrets.list_keys().unwrap().is_empty());
}

#[test]
fn host_policy_and_queued_decisions_are_bound_to_tabs() {
    let (_dir, mut a) = app(false);
    assert_eq!(a.host_policy(), HostKeyPolicy::Ask);
    a.config.host_key_policy = "strict".into();
    assert_eq!(a.host_policy(), HostKeyPolicy::Strict);
    a.config.host_key_policy = "accept_new".into();
    assert_eq!(a.host_policy(), HostKeyPolicy::AcceptNew);
    for id in 1..=3 {
        let mut tab = TerminalTab::new(id, sample(), &a.paths.download_dir, &[]);
        tab.handle(
            BackendEvent::HostKeyUnknown {
                host: "sample".into(),
                port: 22,
                key_type: "ssh-ed25519".into(),
                fingerprint: "SHA256:example".into(),
            },
            Instant::now(),
        );
        a.tabs.push(tab);
    }
    a.pump_events();
    assert_eq!(a.dialog_name(), Some("确认 SSH 主机密钥"));
    let p: &mut HostKeyPrompt = a.pending_host_keys.front_mut().unwrap();
    assert!(matches!(
        p.decision(true),
        BackendCommand::HostKeyDecision {
            accept: true,
            remember: true
        }
    ));
    p.remember = false;
    assert!(matches!(
        p.decision(true),
        BackendCommand::HostKeyDecision {
            accept: true,
            remember: false
        }
    ));
    assert!(matches!(
        p.decision(false),
        BackendCommand::HostKeyDecision {
            accept: false,
            remember: false
        }
    ));
    a.cancel_dialog();
    assert_eq!(a.tabs[0].status, Status::Error);
    assert_eq!(a.pending_host_keys.front().unwrap().tab_id, 2);
    a.remove_tab(1);
    assert_eq!(a.pending_host_keys.front().unwrap().tab_id, 3);
    a.tabs[1].end(Status::Disconnected, "closed".into());
    a.pump_events();
    assert!(a.pending_host_keys.is_empty());
}

#[test]
fn known_hosts_ui_handles_corruption_and_exact_deletion() {
    let (_dir, mut a) = app(false);
    a.show_known_hosts();
    assert!(matches!(a.known_hosts,Some(Ok(ref v)) if v.is_empty()));
    fs::write(&a.paths.known_hosts_path, b"malformed").unwrap();
    a.show_known_hosts();
    assert!(matches!(a.known_hosts, Some(Err(_))));
    fs::write(&a.paths.known_hosts_path,"example.test:22 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n").unwrap();
    a.show_known_hosts();
    let entry = a.known_hosts.as_ref().unwrap().as_ref().unwrap()[0].clone();
    a.forget_host(&entry);
    assert!(matches!(a.known_hosts,Some(Ok(ref v)) if v.is_empty()));
}

#[test]
fn history_opt_out_clears_every_tab_and_runtime_parameters_stay_out_of_config() {
    let (_dir, mut a) = app(true);
    a.add_demo(None);
    a.run_quick_command("echo recorded");
    assert_eq!(a.config.cmd_history, ["echo recorded"]);
    let template = "echo {input}-{input}";
    assert_eq!(
        crate::sessions::substitute_quick_command(template, "abc"),
        "echo abc-abc"
    );
    a.run_quick_command(template);
    assert_eq!(a.dialog_name(), Some("输入命令参数"));
    a.change_field(Field::Parameter, "runtime-example");
    a.cancel_dialog();
    assert!(!a
        .current()
        .unwrap()
        .terminal
        .contents(0)
        .contains("runtime-example"));
    a.run_quick_command(template);
    a.change_field(Field::Parameter, "runtime-example");
    a.submit_form();
    assert!(a
        .current()
        .unwrap()
        .terminal
        .contents(0)
        .contains("runtime-example-runtime-example"));
    assert!(!a.tabs[0].terminal.contents(0).contains("runtime-example"));
    assert_eq!(a.config.cmd_history, ["echo recorded"]);
    a.save();
    assert!(!fs::read_to_string(&a.paths.config_path)
        .unwrap()
        .contains("runtime-example"));
    a.toggle_history();
    assert_eq!(a.send_command("echo private", true, true), 2);
    assert!(a.config.cmd_history.is_empty() && a.idle_monitor.cmd_history.is_empty());
    assert!(a.tabs.iter().all(|t| t.monitor.cmd_history.is_empty()));
    let cfg = fs_core::load_config(&a.paths.config_path);
    assert!(!cfg.save_command_history && cfg.cmd_history.is_empty());
    a.toggle_history();
    a.run_quick_command("echo ok");
    a.clear_history();
    assert!(a.config.save_command_history && a.config.cmd_history.is_empty());
}

#[test]
fn inventory_clears_only_on_confirmation_and_reports_deletion_errors() {
    let (_dir, mut a) = app(false);
    let mut form = Form::new(sample());
    form.password = "value".into();
    a.save_editor(&form).unwrap();
    a.settings = true;
    a.show_inventory();
    assert_eq!(a.dialog_name(), Some("数据与安全"));
    a.show_known_hosts();
    a.cancel_dialog();
    assert_eq!(a.dialog_name(), Some("数据与安全"));
    a.confirm = Some(Confirm::ClearSecrets);
    a.cancel_dialog();
    assert_eq!(a.secrets.list_keys().unwrap().len(), 1);
    a.confirm = Some(Confirm::ClearSecrets);
    a.submit_form();
    assert!(a.secrets.list_keys().unwrap().is_empty());
    assert!(!a.store.sessions()[0].extra.contains_key(PASSWORD_STORED));
    let secrets = MemorySecretStore::new();
    secrets.fail_deletes(true);
    a.secrets = Box::new(secrets);
    a.save_editor(&form).unwrap();
    assert!(a.clear_secrets().is_err());
    assert_eq!(a.store.sessions()[0].extra[PASSWORD_STORED], true);
    a.cancel_dialog();
    assert_eq!(a.dialog_name(), Some("设置"));
}

#[test]
fn credential_edits_are_unambiguous_and_old_values_survive_failed_session_writes() {
    let (_dir, mut a) = app(false);
    let mut f = Form::new(sample());
    f.password = "initial".into();
    a.save_editor(&f).unwrap();
    let mut edit = Form::new(a.store.sessions()[0].clone());
    edit.password = "replacement".into();
    edit.clear_password = true;
    assert!(edit.finish().is_err());
    edit.clear_password = false;
    edit.session.parent_id = "missing".into();
    assert!(a.save_editor(&edit).is_err());
    assert_eq!(
        saved_password(&edit.session, a.secrets.as_ref())
            .unwrap()
            .as_deref(),
        Some("initial")
    );
    edit.session.parent_id = "root".into();
    edit.password.clear();
    edit.switch_type(fs_core::CONNECTION_RDP);
    a.save_editor(&edit).unwrap();
    assert!(a.secrets.list_keys().unwrap().is_empty());
}
