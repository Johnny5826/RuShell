use std::{
    path::Path,
    process::{Command, Stdio},
};
use zeroize::Zeroizing;

const SECURITY: &str = "/usr/bin/security";
const SERVICE: &str = "com.johnny5826.rushell";
pub(super) const NAME: &str = "macOS 钥匙串";

pub(super) fn available() -> bool {
    Path::new(SECURITY).is_file()
}

fn command(action: &str, key: &str) -> Command {
    let mut cmd = Command::new(SECURITY);
    cmd.arg(action).stdin(Stdio::null()).env("LC_ALL", "C");
    if action == "add-generic-password" {
        cmd.arg("-U");
    }
    cmd.args(["-a", key, "-s", SERVICE]);
    cmd
}

pub(super) fn set(_: &Path, key: &str, secret: &str) -> Result<(), String> {
    // The security CLI requires -w's value in argv. It can be visible to
    // process inspection. Never log the Command, its arguments or stderr.
    let status = command("add-generic-password", key)
        .arg("-w")
        .arg(secret)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "无法调用 macOS 钥匙串")?;
    if !status.success() {
        return Err("写入 macOS 钥匙串失败".into());
    }
    Ok(())
}

fn run(mut cmd: Command) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
    let output = cmd.output().map_err(|_| "无法调用 macOS 钥匙串")?;
    let stdout = Zeroizing::new(output.stdout);
    let stderr = Zeroizing::new(output.stderr);
    if output.status.success() {
        Ok(Some(stdout))
    } else if String::from_utf8_lossy(&stderr).contains("could not be found") {
        Ok(None)
    } else {
        Err("访问 macOS 钥匙串失败".into())
    }
}

pub(super) fn get(_: &Path, key: &str) -> Result<Option<String>, String> {
    let mut cmd = command("find-generic-password", key);
    cmd.arg("-w");
    let Some(bytes) = run(cmd)? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| "钥匙串凭据编码无效")?;
    // Remove only the LF that security appends, preserving any user whitespace.
    Ok(Some(text.strip_suffix('\n').unwrap_or(text).to_owned()))
}

pub(super) fn delete(_: &Path, key: &str) -> Result<(), String> {
    run(command("delete-generic-password", key))?;
    Ok(())
}
