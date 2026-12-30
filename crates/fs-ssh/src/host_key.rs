use crate::HostKeyPolicy;
use russh::keys::PublicKey;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

#[derive(Clone)]
pub(crate) struct Hosts {
    pub endpoint: String,
    pub path: Option<PathBuf>,
    pub policy: HostKeyPolicy,
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Accept,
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
                return Err(format!("主机密钥记录无效 ({endpoint})"));
            }
            continue;
        };
        if name != endpoint {
            continue;
        }
        let saved = PublicKey::from_openssh(encoded.trim_start())
            .map_err(|_| format!("主机密钥记录无效 ({endpoint})"))?;
        if saved.key_data() != key.key_data() {
            return Err(format!("主机密钥不匹配 ({endpoint})"));
        }
        known = true;
    }
    match (known, policy) {
        (true, _) => Ok(Decision::Accept),
        (false, HostKeyPolicy::AcceptNew) => Ok(Decision::Append),
        (false, HostKeyPolicy::Strict) => {
            Err(format!("未知主机密钥，严格模式拒绝连接 ({endpoint})"))
        }
    }
}

fn record(endpoint: &str, key: &PublicKey) -> Result<String, String> {
    // A comment is not part of the identity and must not introduce another line.
    let key = PublicKey::new(key.key_data().clone(), "");
    let encoded = key.to_openssh().map_err(|_| "无法编码主机公钥")?;
    Ok(format!("{endpoint} {encoded}\n"))
}

impl Hosts {
    pub fn check(&self, key: &PublicKey) -> Result<(), String> {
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
                HostKeyPolicy::AcceptNew => Ok(()),
                HostKeyPolicy::Strict => Err("严格模式要求指定已知主机文件".into()),
            };
        };

        // Serialize first use across concurrent connections in this process.
        static LOCK: Mutex<()> = Mutex::new(());
        let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let text = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("读取已知主机文件失败: {e}")),
        };
        if decide(&text, &self.endpoint, key, self.policy)? == Decision::Accept {
            return Ok(());
        }

        let mut line = record(&self.endpoint, key)?;
        if !text.is_empty() && !text.ends_with('\n') {
            line.insert(0, '\n');
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("创建已知主机目录失败: {e}"))?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|e| format!("追加已知主机记录失败: {e}"))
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
        for policy in [Strict, AcceptNew] {
            assert!(decide(&text, endpoint, &generate(), policy)
                .unwrap_err()
                .contains("主机密钥不匹配"));
            assert!(decide("::1:2222 invalid", endpoint, &key, policy).is_err());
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
}
