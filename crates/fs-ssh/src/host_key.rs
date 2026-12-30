use crate::HostKeyPolicy;
use russh::keys::{HashAlg, PublicKey};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};
use tempfile::NamedTempFile;

// All readers and writers in this process use the same lock. Never hold it
// while waiting for the user to confirm a key.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownHostEntry {
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
}

fn read_hosts(path: &Path) -> Result<Vec<u8>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("读取已知主机文件失败: {e}")),
    }
}

fn parse_entry(line: &[u8]) -> Option<KnownHostEntry> {
    let line = std::str::from_utf8(line).ok()?.trim();
    if line.starts_with('#') {
        return None;
    }
    let (endpoint, encoded) = line.split_once(char::is_whitespace)?;
    // Match the exact spelling written by record(), including IPv6 brackets.
    let (host, port) = endpoint.rsplit_once(':')?;
    if host.is_empty() || host.chars().any(char::is_control) {
        return None;
    }
    let key = PublicKey::from_openssh(encoded.trim_start()).ok()?;
    Some(KnownHostEntry {
        host: host.to_owned(),
        port: port.parse().ok()?,
        key_type: key.algorithm().to_string(),
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
    })
}

/// Return valid entries in file order. A missing file is an empty list.
pub fn list_known_hosts(path: &Path) -> Result<Vec<KnownHostEntry>, String> {
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(read_hosts(path)?
        .split(|&byte| byte == b'\n')
        .filter_map(parse_entry)
        .collect())
}

/// Atomically remove exact matches, preserving every other line byte-for-byte.
pub fn remove_known_host(
    path: &Path,
    host: &str,
    port: u16,
    key_type: &str,
    fingerprint: &str,
) -> Result<bool, String> {
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let original = read_hosts(path)?;
    let mut retained = Vec::with_capacity(original.len());
    for line in original.split_inclusive(|&byte| byte == b'\n') {
        if parse_entry(line).is_some_and(|entry| {
            entry.host == host
                && entry.port == port
                && entry.key_type == key_type
                && entry.fingerprint == fingerprint
        }) {
            continue;
        }
        retained.extend_from_slice(line);
    }
    if retained.len() == original.len() {
        return Ok(false);
    }

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let rewrite = || -> io::Result<()> {
        let mut tmp = NamedTempFile::new_in(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        tmp.write_all(&retained)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    };
    rewrite().map_err(|e| format!("重写已知主机文件失败: {e}"))?;
    Ok(true)
}

#[derive(Clone)]
pub(crate) struct Hosts {
    pub endpoint: String,
    pub path: Option<PathBuf>,
    pub policy: HostKeyPolicy,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Accept,
    Ask,
    Append,
}

fn decide(
    text: &str,
    endpoint: &str,
    key: &PublicKey,
    policy: HostKeyPolicy,
) -> Result<Decision, String> {
    let mut known = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((name, encoded)) = line.split_once(char::is_whitespace) else {
            if line == endpoint {
                return Err(format!("主机密钥不匹配，记录无效 ({endpoint})"));
            }
            continue;
        };
        if name != endpoint {
            continue;
        }
        let saved = PublicKey::from_openssh(encoded.trim_start())
            .map_err(|_| format!("主机密钥不匹配，记录无效 ({endpoint})"))?;
        if saved.key_data() != key.key_data() {
            return Err(format!("主机密钥不匹配 ({endpoint})"));
        }
        known = true;
    }
    match (known, policy) {
        (true, _) => Ok(Decision::Accept),
        (false, HostKeyPolicy::Ask) => Ok(Decision::Ask),
        (false, HostKeyPolicy::AcceptNew) => Ok(Decision::Append),
        (false, HostKeyPolicy::Strict) => Err(format!(
            "未知主机密钥，严格主机密钥策略拒绝连接 ({endpoint})"
        )),
    }
}

fn record(endpoint: &str, key: &PublicKey) -> Result<String, String> {
    // A comment is not part of the identity and must not introduce another line.
    let key = PublicKey::new(key.key_data().clone(), "");
    let encoded = key.to_openssh().map_err(|_| "无法编码主机公钥")?;
    Ok(format!("{endpoint} {encoded}\n"))
}

impl Hosts {
    pub fn check(&self, key: &PublicKey) -> Result<Decision, String> {
        if self
            .endpoint
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
            || self.endpoint.starts_with('#')
        {
            return Err("主机地址无效".into());
        }
        let Some(path) = self.path.as_deref() else {
            return match self.policy {
                HostKeyPolicy::Ask => Ok(Decision::Ask),
                HostKeyPolicy::AcceptNew => Ok(Decision::Accept),
                HostKeyPolicy::Strict => Err("严格主机密钥策略要求指定已知主机文件".into()),
            };
        };

        let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = read_hosts(path)?;
        let text = String::from_utf8_lossy(&bytes);
        let decision = decide(&text, &self.endpoint, key, self.policy)?;
        if decision != Decision::Append {
            return Ok(decision);
        }

        let mut line = record(&self.endpoint, key)?;
        if !text.is_empty() && !text.ends_with('\n') {
            line.insert(0, '\n');
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("创建已知主机目录失败: {e}"))?;
        }
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|e| format!("追加已知主机记录失败: {e}"))?;
        Ok(Decision::Accept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HostKeyPolicy::*;
    use russh::keys::{Algorithm, PrivateKey};

    fn generate() -> PublicKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)
            .unwrap()
            .public_key()
            .clone()
    }

    #[test]
    fn records_match_endpoint_key_and_optional_comment() {
        let key = generate();
        let endpoint = "::1:2222";
        let line = record(endpoint, &key).unwrap();
        assert!(line.starts_with("::1:2222 "));
        let text = format!("# comment\r\n\t{} test\r\n", line.trim_end());
        assert_eq!(decide(&text, endpoint, &key, Strict), Ok(Decision::Accept));
        assert_eq!(
            decide(&text, "::1:22", &key, AcceptNew),
            Ok(Decision::Append)
        );
        assert!(decide(&text, "::1:22", &key, Strict).is_err());
        assert_eq!(decide(&text, "::1:22", &key, Ask), Ok(Decision::Ask));
        for policy in [Strict, AcceptNew, Ask] {
            assert_eq!(decide(&text, endpoint, &key, policy), Ok(Decision::Accept));
            assert!(decide(&text, endpoint, &generate(), policy)
                .unwrap_err()
                .contains("主机密钥不匹配"));
            for damaged in ["::1:2222 invalid", "::1:2222"] {
                assert!(decide(&format!("{text}{damaged}"), endpoint, &key, policy)
                    .unwrap_err()
                    .contains("主机密钥不匹配"));
            }
        }
    }

    #[test]
    fn fileless_policy_is_explicit() {
        let key = generate();
        let mut hosts = Hosts {
            endpoint: "localhost:22".into(),
            path: None,
            policy: Strict,
        };
        assert!(hosts.check(&key).is_err());
        hosts.policy = Ask;
        assert_eq!(hosts.check(&key), Ok(Decision::Ask));
        hosts.policy = AcceptNew;
        assert!(hosts.check(&key).is_ok());
        hosts.endpoint.push('\n');
        assert!(hosts.check(&key).is_err());
    }

    #[test]
    fn creates_parents_and_preserves_existing_lines() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("nested/hosts");
        let key = generate();
        let mut hosts = Hosts {
            endpoint: "localhost:22".into(),
            path: Some(path.clone()),
            policy: Strict,
        };
        assert!(hosts.check(&key).is_err());
        assert!(!path.exists());
        hosts.policy = AcceptNew;
        hosts.check(&key).unwrap();
        hosts.check(&key).unwrap();
        assert!(hosts.check(&generate()).is_err());
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 1);
        fs::write(&path, text.trim_end()).unwrap();
        hosts.endpoint = "localhost:2222".into();
        hosts.check(&key).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 2);
        hosts.policy = Strict;
        hosts.check(&key).unwrap();
    }

    #[test]
    fn management_keeps_unmatched_lines_exactly_and_parses_ipv6() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("hosts");
        let key = generate();
        let other = generate();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let remove = |host, port, kind, fp| remove_known_host(&path, host, port, kind, fp).unwrap();
        assert!(list_known_hosts(&path).unwrap().is_empty());
        assert!(!remove("[::1]", 2222, "ssh-ed25519", &fingerprint));
        assert!(!path.exists());

        let mut rest = b"# hosts\r\n\n\xff\ndamaged\n[::1]:2222 invalid\r\n".to_vec();
        let mut bytes = rest.clone();
        let target = format!("  [::1]:2222\t{} note\r\n", key.to_openssh().unwrap());
        bytes.extend_from_slice(target.as_bytes());
        for line in [
            record("::1:2222", &key).unwrap(),
            record("[::1]:22", &key).unwrap(),
            record("[::1]:2222", &other).unwrap(),
            format!("host:99999 {}\n", key.to_openssh().unwrap()),
            format!("server:22 {}", other.to_openssh().unwrap()),
        ] {
            rest.extend_from_slice(line.as_bytes());
            bytes.extend_from_slice(line.as_bytes());
        }
        fs::write(&path, &bytes).unwrap();
        let entries = list_known_hosts(&path).unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].host, "[::1]");
        assert_eq!(entries[0].port, 2222);
        assert_eq!(entries[0].key_type, "ssh-ed25519");
        assert_eq!(entries[0].fingerprint, fingerprint);
        assert_eq!(entries[1].host, "::1");
        assert_eq!(entries[2].port, 22);
        assert_ne!(entries[3].fingerprint, fingerprint);
        assert_eq!(entries[4].host, "server");
        assert!(!remove("[::1]", 2222, "ssh-rsa", &fingerprint));
        assert!(!remove("[::1]", 2222, "ssh-ed25519", "wrong"));
        assert!(!remove("[::1]", 2223, "ssh-ed25519", &fingerprint));
        assert!(!remove("other", 2222, "ssh-ed25519", &fingerprint));
        assert!(fs::read(&path).unwrap() == bytes);
        assert!(remove("[::1]", 2222, "ssh-ed25519", &fingerprint));
        assert!(fs::read(&path).unwrap() == rest);
        assert!(!remove("[::1]", 2222, "ssh-ed25519", &fingerprint));
        assert_eq!(list_known_hosts(&path).unwrap(), entries[1..]);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_first_use_pins_once_and_remove_clears_duplicates() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("hosts");
        let key = generate();
        let hosts = Hosts {
            endpoint: "host:22".into(),
            path: Some(path.clone()),
            policy: AcceptNew,
        };
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| assert_eq!(hosts.check(&key), Ok(Decision::Accept)));
            }
        });
        assert_eq!(list_known_hosts(&path).unwrap().len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        fs::write(&path, record("host:22", &key).unwrap().repeat(2)).unwrap();
        let fp = key.fingerprint(HashAlg::Sha256).to_string();
        assert!(remove_known_host(&path, "host", 22, "ssh-ed25519", &fp).unwrap());
        assert!(fs::read(&path).unwrap().is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
