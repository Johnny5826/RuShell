use fs_security::{MemorySecretStore, SecretStore, SystemSecretStore};
use std::collections::BTreeMap;

fn contract(store: &dyn SecretStore) {
    assert!(store.available());
    assert!(store.list_keys().unwrap().is_empty());
    assert_eq!(store.get("conn:1").unwrap(), None);
    store.delete("conn:1").unwrap();
    store.set("conn:1", "测试\n").unwrap();
    assert_eq!(store.get("conn:1").unwrap().as_deref(), Some("测试\n"));
    store.set("conn:1", "updated").unwrap();
    store.set("a.Z_0-9", "").unwrap();
    assert_eq!(store.list_keys().unwrap(), ["a.Z_0-9", "conn:1"]);
    assert_eq!(store.get("conn:1").unwrap().as_deref(), Some("updated"));
    assert_eq!(store.get("a.Z_0-9").unwrap().as_deref(), Some(""));
    for key in ["conn:1", "a.Z_0-9"] {
        store.delete(key).unwrap();
        store.delete(key).unwrap();
        assert_eq!(store.get(key).unwrap(), None);
    }
    let longest = "z".repeat(200);
    store.set(&longest, "x").unwrap();
    store.delete(&longest).unwrap();
    assert!(store.list_keys().unwrap().is_empty());
}

#[test]
fn memory_contract_and_failures_do_not_mutate_state() {
    let store = MemorySecretStore::new();
    contract(&store);
    store.set("a", "before").unwrap();
    store.fail_sets(true);
    assert!(store.set("a", "after").is_err());
    assert!(store.set("b", "other").is_err());
    assert_eq!(store.get("a").unwrap().as_deref(), Some("before"));
    store.fail_gets(true);
    assert!(store.get("a").is_err());
    assert!(store.get("missing").is_err());
    store.fail_deletes(true);
    assert!(store.delete("a").is_err());
    assert_eq!(
        store.snapshot(),
        BTreeMap::from([("a".into(), "before".into())])
    );
    assert_eq!(store.list_keys().unwrap(), ["a"]);
    store.fail_sets(false);
    store.fail_deletes(false);
    store.fail_gets(false);
    store.set("a", "after").unwrap();
    assert_eq!(store.get("a").unwrap().as_deref(), Some("after"));
    store.delete("a").unwrap();
    assert!(store.snapshot().is_empty());
}

#[test]
fn invalid_keys_are_rejected_before_access() {
    let temp = tempfile::tempdir().unwrap();
    let system = SystemSecretStore::new(temp.path()).unwrap();
    let memory = MemorySecretStore::new();
    for store in [&memory as &dyn SecretStore, &system] {
        for key in [
            "",
            "a/b",
            "..\\file",
            "a b",
            "a\nb",
            "\0",
            "非",
            &"x".repeat(201),
        ] {
            assert!(store.set(key, "test-value").is_err());
            assert!(store.get(key).is_err());
            assert!(store.delete(key).is_err());
        }
        assert!(store.list_keys().unwrap().is_empty());
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn unsupported_system_never_falls_back_to_plaintext() {
    let temp = tempfile::tempdir().unwrap();
    let store = SystemSecretStore::new(temp.path()).unwrap();
    assert!(!store.available());
    assert_eq!(store.backend_name(), "不可用");
    assert_eq!(
        store.set("x", "y").unwrap_err(),
        "仅支持 Windows DPAPI 或 macOS 钥匙串"
    );
    assert!(store.get("x").is_err());
    assert!(store.delete("x").is_err());
    assert!(temp.path().read_dir().unwrap().next().is_none());
}

#[cfg(windows)]
mod windows {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;

    fn file_name(key: &str) -> String {
        format!("{:x}.bin", Sha256::digest(key.as_bytes()))
    }

    #[test]
    fn dpapi_real_round_trip_and_disk_format() {
        let temp = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::new(temp.path()).unwrap();
        assert_eq!(store.backend_name(), "Windows DPAPI");
        assert_eq!(store.secrets_dir(), temp.path().join("secrets"));
        contract(&store);
        let key = "session:1";
        let test_text = "synthetic DPAPI payload 中文\0\n";
        store.set(key, test_text).unwrap();
        let file = store.secrets_dir().join(file_name(key));
        let data = fs::read(&file).unwrap();
        assert!(data.len() > test_text.len());
        assert!(!data
            .windows(test_text.len())
            .any(|w| w == test_text.as_bytes()));
        assert_eq!(
            fs::read_to_string(store.secrets_dir().join("index.json")).unwrap(),
            r#"["session:1"]"#
        );
        let reopened = SystemSecretStore::new(temp.path()).unwrap();
        assert_eq!(reopened.get(key).unwrap().as_deref(), Some(test_text));
        assert_eq!(reopened.list_keys().unwrap(), [key]);
        reopened.delete(key).unwrap();
        assert!(!file.exists());
        assert_eq!(store.get(key).unwrap(), None);
        assert!(store.list_keys().unwrap().is_empty());
    }

    #[test]
    fn swapped_and_corrupt_files_fail_without_disclosing_data() {
        let temp = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::new(temp.path()).unwrap();
        store.set("original", "synthetic-data").unwrap();
        let path = store.secrets_dir().join(file_name("other"));
        fs::copy(store.secrets_dir().join(file_name("original")), &path).unwrap();
        assert!(!store.get("other").unwrap_err().contains("synthetic-data"));
        fs::write(&path, b"invalid").unwrap();
        assert!(store.get("other").is_err());
        store.delete("other").unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn index_is_tolerant_and_updates_are_serialized() {
        let temp = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::new(temp.path()).unwrap();
        let index = store.secrets_dir().join("index.json");
        fs::write(&index, r#"["a","b","a",null,"../bad",42]"#).unwrap();
        assert_eq!(store.list_keys().unwrap(), ["a", "b"]);
        fs::write(&index, b"[").unwrap();
        assert!(store.list_keys().unwrap().is_empty());
        std::thread::scope(|scope| {
            for i in 0..8 {
                let root = temp.path();
                scope.spawn(move || {
                    SystemSecretStore::new(root)
                        .unwrap()
                        .set(&i.to_string(), "x")
                        .unwrap();
                });
            }
        });
        assert_eq!(
            store.list_keys().unwrap(),
            ["0", "1", "2", "3", "4", "5", "6", "7"]
        );
        fs::remove_file(&index).unwrap();
        assert_eq!(store.get("1").unwrap().as_deref(), Some("x"));
        store.set("1", "y").unwrap();
        assert_eq!(store.list_keys().unwrap(), ["1"]);
    }

    #[test]
    fn failed_file_write_does_not_publish_key() {
        let temp = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::new(temp.path()).unwrap();
        fs::create_dir(store.secrets_dir().join(file_name("blocked"))).unwrap();
        let err = store.set("blocked", "synthetic-payload").unwrap_err();
        assert!(!err.contains("synthetic-payload"));
        assert!(store.list_keys().unwrap().is_empty());
    }
}
