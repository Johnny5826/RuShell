# fs-security 0.2.0

`fs_security` 提供两个实现。业务代码导入 `SecretStore` 和 `SystemSecretStore`，测试可以注入 `MemorySecretStore`。可通过 `Arc<dyn SecretStore>` 在多线程间共享。

```rust
use std::{collections::BTreeMap, path::Path};

pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn delete(&self, key: &str) -> Result<(), String>;
    fn list_keys(&self) -> Result<Vec<String>, String>;
    fn backend_name(&self) -> &'static str;
    fn available(&self) -> bool;
}

impl SystemSecretStore {
    pub fn new(data_root: &Path) -> Result<Self, String>;
    pub fn secrets_dir(&self) -> &Path;
}

impl MemorySecretStore {
    pub fn new() -> Self;
    pub fn fail_sets(&self, fail: bool);
    pub fn fail_gets(&self, fail: bool);
    pub fn fail_deletes(&self, fail: bool);
    pub fn snapshot(&self) -> BTreeMap<String, String>;
}
```

## 约定

- 键区分大小写，允许 1 至 200 个 ASCII 字母、数字及 `._:-`。键会以明文出现在索引里，请使用稳定标识符，避免包含口令等敏感数据。
- `set` 新建或覆盖。读取缺失项返回 `Ok(None)`，重复删除成功。解密失败、权限错误、无效键等返回中文错误。没有明文降级或自动迁移。
- `get` 和测试用的 `snapshot` 返回的明文由调用者持有。使用后应及时清理。库内的临时明文缓冲会尽量清零。
- `secrets_dir()` 返回 `<data_root>/secrets`。支持的系统上构造函数创建并检查该目录。构造成功不保证平台服务随后可用，读写仍可能失败。
- `list_keys` 按键升序返回去重结果。索引是原子替换的 UTF-8 JSON 字符串数组，使用 `index.lock` 串行更新。缺失或损坏的 JSON 按空列表处理，忽略数组中的非法项。可直接按已知键读取未列出的项。后端与索引不共享事务，若写入后发布索引失败会明确返回错误，可重试相同操作。
- `MemorySecretStore` 可用且名称为“测试内存”。三个失败开关互相独立，保持开启直至显式关闭。失败操作不修改内容。

## 平台行为

| 平台 | backend_name | available 与存储位置 |
| --- | --- | --- |
| Windows | Windows DPAPI | 使用当前登录用户的 DPAPI，禁用 UI。密文保存为 `secrets/<sha256(key)小写十六进制>.bin`。目录权限沿用用户数据目录的 ACL。 |
| macOS | macOS 钥匙串 | 检查 `/usr/bin/security` 是否存在。服务名为 `com.johnny5826.rushell`，账户为键。索引目录 0700，索引文件 0600。不同数据目录使用同一系统钥匙串命名空间，索引分别维护。 |
| 其他平台 | 不可用 | `available()` 为 false，读写和删除均返回“仅支持 Windows DPAPI 或 macOS 钥匙串”，列表为空。 |

macOS 写入通过 `Command` 直接传递参数，未调用 shell。系统工具的 `-w` 参数可能短暂出现在进程参数中，且无法传递内嵌 NUL。删除本地索引不会清除钥匙串项目，移除凭据需调用 `delete`。
