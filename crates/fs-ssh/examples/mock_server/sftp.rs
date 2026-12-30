use russh_sftp::{
    protocol::{
        Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, Status, StatusCode,
    },
    server::Handler,
};
use std::{
    collections::HashMap,
    fs::{self, Metadata},
    io::{self, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    fs as disk,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    sync::RwLock,
};

fn plain(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Also exclude directory junctions and other reparse points.
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_dir() || meta.is_file()
}

fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let meta = fs::symlink_metadata(path)?;
    if !plain(&meta) || !meta.is_dir() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

// Keep a concurrent rename from substituting a different parent between
// validation and opening a file. File data transfers use the opened handles.
pub type SharedRoot = Arc<RwLock<Root>>;

pub struct Root {
    path: PathBuf,
}

pub fn prepare(root: &Path, default_root: bool) -> io::Result<SharedRoot> {
    ensure_dir(root)?;
    let root = root.canonicalize()?;
    if default_root || fs::read_dir(&root)?.next().is_none() {
        ensure_dir(&root.join("projects"))?;
        for (name, content) in [
            ("readme.txt", super::commands::README),
            (
                "notes.md",
                "# Demo notes\n\nTry uploading a small text file.",
            ),
            ("projects/plan.txt", "Explore the local SFTP demo."),
            ("projects/hello.sh", "echo 'Hello from mock-server!'"),
        ] {
            match fs::File::create_new(root.join(name)) {
                Ok(mut file) => writeln!(file, "{content}")?,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(Arc::new(RwLock::new(Root { path: root })))
}

enum Open {
    File(disk::File),
    Dir(Box<disk::ReadDir>),
}

pub struct Files {
    root: SharedRoot,
    handles: HashMap<SftpHandle, Open>,
    next: u64,
}

type Result<T> = std::result::Result<T, StatusCode>;

fn status(e: io::Error) -> StatusCode {
    match e.kind() {
        io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

fn valid_name(name: &str) -> bool {
    !name.contains(['\\', ':', '\0']) && !name.ends_with(['.', ' '])
}

impl Root {
    // Resolve one POSIX component at a time. A missing leaf may be created,
    // but no ancestor or existing target may redirect access through a link.
    async fn resolve(&self, input: &str) -> Result<PathBuf> {
        let mut path = self.path.clone();
        let meta = disk::symlink_metadata(&path).await.map_err(status)?;
        if !meta.is_dir() || !plain(&meta) {
            return Err(StatusCode::PermissionDenied);
        }
        let mut parts = input.trim_end_matches('/').split('/').peekable();
        while let Some(part) = parts.next() {
            if matches!(part, "" | ".") {
                continue;
            }
            if part == ".." || !valid_name(part) {
                return Err(StatusCode::PermissionDenied);
            }
            path.push(part);
            match disk::symlink_metadata(&path).await {
                Ok(meta) if !plain(&meta) => return Err(StatusCode::PermissionDenied),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound && parts.peek().is_none() => {}
                Err(e) => return Err(status(e)),
            }
        }
        Ok(path)
    }

    async fn child(&self, input: &str) -> Result<PathBuf> {
        let path = self.resolve(input).await?;
        if path == self.path {
            return Err(StatusCode::PermissionDenied);
        }
        Ok(path)
    }
}

impl Files {
    pub fn new(root: SharedRoot) -> Self {
        Self {
            root,
            handles: HashMap::new(),
            next: 0,
        }
    }

    fn register(&mut self, id: u32, open: Open) -> Handle {
        self.next += 1;
        let handle = SftpHandle::from(&self.next.to_be_bytes());
        self.handles.insert(handle.clone(), open);
        Handle { id, handle }
    }

    fn file(&mut self, handle: &SftpHandle) -> Result<&mut disk::File> {
        match self.handles.get_mut(handle) {
            Some(Open::File(file)) => Ok(file),
            _ => Err(StatusCode::Failure),
        }
    }
}

impl Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn realpath(&mut self, id: u32, input: String) -> Result<Name> {
        let root = self.root.read().await;
        let path = root.resolve(&input).await?;
        disk::metadata(&path).await.map_err(status)?;
        let relative = path
            .strip_prefix(&root.path)
            .map_err(|_| StatusCode::PermissionDenied)?;
        let remote = format!("/{}", relative.to_string_lossy().replace('\\', "/"));
        Ok(Name {
            id,
            files: vec![File::dummy(remote)],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs> {
        let root = self.root.read().await;
        let meta = disk::symlink_metadata(root.resolve(&path).await?)
            .await
            .map_err(status)?;
        Ok(Attrs {
            id,
            attrs: (&meta).into(),
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs> {
        self.stat(id, path).await
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs> {
        let meta = self.file(&handle)?.metadata().await.map_err(status)?;
        Ok(Attrs {
            id,
            attrs: (&meta).into(),
        })
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle> {
        let root = self.root.read().await;
        let dir = disk::read_dir(root.resolve(&path).await?)
            .await
            .map_err(status)?;
        drop(root);
        Ok(self.register(id, Open::Dir(Box::new(dir))))
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name> {
        let Some(Open::Dir(dir)) = self.handles.get_mut(&handle) else {
            return Err(StatusCode::Failure);
        };
        let mut files = Vec::new();
        while files.len() < 64 {
            let Some(entry) = dir.next_entry().await.map_err(status)? else {
                break;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let meta = entry.metadata().await.map_err(status)?;
            if valid_name(&name) && plain(&meta) {
                files.push(File::new(name, (&meta).into()));
            }
        }
        if files.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Name { id, files })
    }

    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle> {
        let root = self.root.read().await;
        let path = root.child(&path).await?;
        let options = disk::OpenOptions::from(fs::OpenOptions::from(flags));
        let file = options.open(path).await.map_err(status)?;
        drop(root);
        Ok(self.register(id, Open::File(file)))
    }

    async fn read(&mut self, id: u32, handle: SftpHandle, offset: u64, len: u32) -> Result<Data> {
        let file = self.file(&handle)?;
        file.seek(SeekFrom::Start(offset)).await.map_err(status)?;
        let mut data = vec![0; len.min(32 * 1024) as usize];
        let read = file.read(&mut data).await.map_err(status)?;
        if read == 0 {
            return Err(StatusCode::Eof);
        }
        data.truncate(read);
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status> {
        let file = self.file(&handle)?;
        file.seek(SeekFrom::Start(offset)).await.map_err(status)?;
        file.write_all(&data).await.map_err(status)?;
        file.flush().await.map_err(status)?;
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status> {
        self.handles.remove(&handle).ok_or(StatusCode::Failure)?;
        Ok(ok(id))
    }

    async fn mkdir(&mut self, id: u32, path: String, _: FileAttributes) -> Result<Status> {
        let root = self.root.read().await;
        disk::create_dir(root.child(&path).await?)
            .await
            .map_err(status)?;
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, path: String) -> Result<Status> {
        let root = self.root.read().await;
        disk::remove_file(root.child(&path).await?)
            .await
            .map_err(status)?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status> {
        let root = self.root.read().await;
        disk::remove_dir(root.child(&path).await?)
            .await
            .map_err(status)?;
        Ok(ok(id))
    }

    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status> {
        let root = self.root.write().await;
        let from = root.child(&from).await?;
        let to = root.child(&to).await?;
        if disk::try_exists(&to).await.map_err(status)? {
            return Err(StatusCode::Failure);
        }
        disk::rename(from, to).await.map_err(status)?;
        Ok(ok(id))
    }
}

#[tokio::test]
async fn confines_paths_and_validates_handles() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let mut files = Files::new(prepare(temp.path(), false)?);
    for path in [
        "/../outside",
        "/projects/../../outside",
        r"..\outside",
        "C:/outside",
        "file:stream",
        "/",
    ] {
        let result = files.mkdir(1, path.into(), FileAttributes::default()).await;
        assert!(matches!(result, Err(StatusCode::PermissionDenied)));
    }
    assert!(files
        .rename(2, "/notes.md".into(), "../notes.md".into())
        .await
        .is_err());
    assert!(files.stat(3, "/notes.md".into()).await.is_ok());
    assert!(files.lstat(4, "/projects".into()).await.is_ok());
    assert!(files
        .read(5, SftpHandle::from("../notes.md"), 0, 100)
        .await
        .is_err());
    Ok(())
}
