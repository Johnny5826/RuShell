#[cfg(windows)]
#[path = "../../scripts/windows_resource.rs"]
mod windows_resource;

fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resource::embed("RuShell 远程连接客户端");
    }
}
