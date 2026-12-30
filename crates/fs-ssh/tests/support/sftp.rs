//! In-memory SFTP v3 peer. No remote path is ever resolved on the test machine.

use super::UploadMode;
use russh_sftp::{
    extensions::{PosixRenameExtension, POSIX_RENAME},
    protocol::{
        Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Packet, SftpHandle, Status,
        StatusCode, Version,
    },
    server::Handler,
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

enum Node {
    Dir,
    Link,
    File(Vec<u8>),
}

impl Node {
    fn attrs(&self) -> FileAttributes {
        let (mode, size) = match self {
            Self::Dir => (0o040755, 0),
            Self::Link => (0o120777, 0),
            Self::File(data) => (0o100644, data.len() as u64),
        };
        FileAttributes {
            size: Some(size),
            permissions: Some(mode),
            atime: Some(1234),
            mtime: Some(5678),
            ..Default::default()
        }
    }
}

type Tree = Arc<Mutex<BTreeMap<String, Node>>>;

#[derive(Clone)]
pub struct Store(Tree);

impl Default for Store {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(BTreeMap::from([
            ("/home".into(), Node::Dir),
            ("/home/B".into(), Node::Dir),
            ("/home/B/link".into(), Node::Link),
            ("/home/Z".into(), Node::File(vec![1, 2, 3])),
            ("/home/a".into(), Node::File(vec![])),
            ("/short".into(), Node::File(vec![1])),
        ]))))
    }
}

impl Store {
    pub fn session(&self, upload_mode: UploadMode) -> Files {
        Files {
            tree: self.0.clone(),
            listed: false,
            upload_mode,
            open_upload: None,
        }
    }
}

pub struct Files {
    tree: Tree,
    listed: bool,
    upload_mode: UploadMode,
    open_upload: Option<String>,
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

fn path(handle: &SftpHandle) -> &str {
    std::str::from_utf8(handle.as_bytes()).unwrap()
}

impl Handler for Files {
    type Error = StatusCode;
    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, Self::Error> {
        let mut version = Version::new();
        if self.upload_mode == UploadMode::PosixRename {
            version.extensions.insert(POSIX_RENAME.into(), "1".into());
        }
        Ok(version)
    }

    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<Packet, Self::Error> {
        if self.upload_mode != UploadMode::PosixRename || request != POSIX_RENAME {
            return Err(StatusCode::OpUnsupported);
        }
        let rename: PosixRenameExtension =
            russh_sftp::de::from_bytes(&mut data.into()).map_err(|_| StatusCode::BadMessage)?;
        let mut tree = self.tree.lock().unwrap();
        if matches!(tree.get(&rename.newpath), Some(Node::Dir)) {
            return Err(StatusCode::Failure);
        }
        let item = tree.remove(&rename.oldpath).ok_or(StatusCode::NoSuchFile)?;
        tree.insert(rename.newpath, item);
        Ok(Packet::Status(ok(id)))
    }

    async fn realpath(&mut self, id: u32, input: String) -> Result<Name, Self::Error> {
        if input != "." || !self.tree.lock().unwrap().contains_key("/home") {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Name {
            id,
            files: vec![File::dummy("/home")],
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        let tree = self.tree.lock().unwrap();
        let attrs = tree.get(&path).ok_or(StatusCode::NoSuchFile)?.attrs();
        Ok(Attrs { id, attrs })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        let mut attrs = self.lstat(id, path(&handle).into()).await?;
        if path(&handle) == "/short" {
            attrs.attrs.size = Some(128);
        }
        Ok(attrs)
    }

    async fn opendir(&mut self, id: u32, dir: String) -> Result<Handle, Self::Error> {
        if !matches!(self.tree.lock().unwrap().get(&dir), Some(Node::Dir)) {
            return Err(StatusCode::NoSuchFile);
        }
        self.listed = false;
        Ok(Handle {
            id,
            handle: dir.into(),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        if self.listed {
            return Err(StatusCode::Eof);
        }
        self.listed = true;
        let parent = format!("{}/", path(&handle));
        let mut files = vec![File::dummy("."), File::dummy("..")];
        for (entry, node) in self.tree.lock().unwrap().iter() {
            if let Some(name) = entry.strip_prefix(&parent).filter(|s| !s.contains('/')) {
                files.push(File::new(name, node.attrs()));
            }
        }
        Ok(Name { id, files })
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.tree.lock().unwrap().insert(path, Node::Dir);
        Ok(ok(id))
    }

    async fn open(
        &mut self,
        id: u32,
        name: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let mut tree = self.tree.lock().unwrap();
        if flags.contains(OpenFlags::CREATE) {
            if name.contains(".fsupload-part-") && !flags.contains(OpenFlags::EXCLUDE) {
                return Err(StatusCode::Failure);
            }
            if flags.contains(OpenFlags::EXCLUDE) && tree.contains_key(&name) {
                return Err(StatusCode::Failure);
            }
            self.open_upload = Some(name.clone());
            tree.insert(name.clone(), Node::File(vec![]));
        }
        if !matches!(tree.get(&name), Some(Node::File(_))) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Handle {
            id,
            handle: name.into(),
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        if self.upload_mode == UploadMode::FailWrite && path(&handle).contains(".fsupload-part-") {
            return Err(StatusCode::Failure);
        }
        let mut tree = self.tree.lock().unwrap();
        let Some(Node::File(file)) = tree.get_mut(path(&handle)) else {
            return Err(StatusCode::NoSuchFile);
        };
        if offset != file.len() as u64 || data.len() > 32 * 1024 {
            return Err(StatusCode::Failure);
        }
        file.extend(data);
        Ok(ok(id))
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let tree = self.tree.lock().unwrap();
        let Some(Node::File(file)) = tree.get(path(&handle)) else {
            return Err(StatusCode::NoSuchFile);
        };
        let start = offset as usize;
        if start >= file.len() {
            return Err(StatusCode::Eof);
        }
        let end = (start + len as usize).min(file.len());
        Ok(Data {
            id,
            data: file[start..end].to_vec(),
        })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        if self.open_upload.as_deref() == Some(path(&handle)) {
            self.open_upload = None;
            if self.upload_mode == UploadMode::FailClose {
                return Err(StatusCode::Failure);
            }
        }
        Ok(ok(id))
    }

    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status, Self::Error> {
        if self.upload_mode == UploadMode::PosixRename {
            // The extension test must fail if the client only uses ordinary rename.
            return Err(StatusCode::OpUnsupported);
        }
        let mut tree = self.tree.lock().unwrap();
        // Match mock_server's no-overwrite policy by default. Some servers do replace.
        if self.open_upload.as_ref() == Some(&from)
            || (tree.contains_key(&to) && self.upload_mode != UploadMode::Overwrite)
            || matches!(tree.get(&to), Some(Node::Dir))
            || (self.upload_mode == UploadMode::FailReplace && from.contains(".fsupload-part-"))
        {
            return Err(StatusCode::Failure);
        }
        let item = tree.remove(&from).ok_or(StatusCode::NoSuchFile)?;
        tree.insert(to, item);
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        if self.open_upload.as_ref() == Some(&path) {
            return Err(StatusCode::Failure);
        }
        let mut tree = self.tree.lock().unwrap();
        if !matches!(tree.get(&path), Some(Node::File(_) | Node::Link)) {
            return Err(StatusCode::NoSuchFile);
        }
        tree.remove(&path);
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        let mut tree = self.tree.lock().unwrap();
        let prefix = format!("{path}/");
        if !matches!(tree.get(&path), Some(Node::Dir))
            || tree.keys().any(|entry| entry.starts_with(&prefix))
        {
            return Err(StatusCode::Failure);
        }
        tree.remove(&path);
        Ok(ok(id))
    }
}
