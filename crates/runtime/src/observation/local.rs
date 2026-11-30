use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Identity(u64, u64, Option<u64>);

pub(super) struct Directory {
    pub path: PathBuf,
    pub identity: Identity,
    file: File,
    #[cfg(windows)]
    _parent: Option<Arc<Self>>,
}

pub(super) fn rejected() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

pub(super) fn segment(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        !name.is_empty()
            && !name.ends_with(['.', ' '])
            && !name
                .chars()
                .any(|ch| ch.is_control() || r#":*?"<>|/\"#.contains(ch))
            && !matches!(
                name.split('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase()
                    .as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "CONIN$"
                    | "CONOUT$"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
                    | "COM¹"
                    | "COM²"
                    | "COM³"
                    | "LPT¹"
                    | "LPT²"
                    | "LPT³"
            )
    })
}

pub(super) fn absolute(path: &Path) -> bool {
    let mut names = 0;
    path.is_absolute()
        && path.components().all(|component| match component {
            Component::RootDir => true,
            #[cfg(windows)]
            Component::Prefix(prefix) => matches!(
                prefix.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
            ),
            Component::Normal(name) => {
                names += 1;
                segment(name)
            }
            _ => false,
        })
        && names > 0
}

pub(super) fn path_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let path = path.to_string_lossy();
        PathBuf::from(
            path.strip_prefix("\\\\?\\")
                .unwrap_or(&path)
                .replace('/', "\\")
                .to_lowercase(),
        )
    }
    #[cfg(unix)]
    {
        path.to_path_buf()
    }
}

impl Directory {
    pub fn root(path: &Path) -> io::Result<Arc<Self>> {
        if !absolute(path) {
            return Err(rejected());
        }

        let mut components = path.components().peekable();
        let mut top = PathBuf::new();
        while components
            .peek()
            .is_some_and(|item| !matches!(item, Component::Normal(_)))
        {
            top.push(components.next().expect("peeked component").as_os_str());
        }
        let file = open_top(&top)?;
        let mut dir = Arc::new(Self {
            path: top,
            identity: identity(&file, true)?,
            file,
            #[cfg(windows)]
            _parent: None,
        });
        for item in components {
            dir = dir.child(item.as_os_str())?;
        }
        let resolved = fs::canonicalize(&dir.path)?;
        if !absolute(&resolved) || path_key(&resolved) != path_key(&dir.path) {
            return Err(rejected());
        }
        Ok(dir)
    }

    pub fn child(self: &Arc<Self>, name: &OsStr) -> io::Result<Arc<Self>> {
        let (file, id, path) = self.open(name, true, false)?;
        Ok(Arc::new(Self {
            path,
            identity: id,
            file,
            #[cfg(windows)]
            _parent: Some(self.clone()),
        }))
    }

    pub fn descendant(self: &Arc<Self>, relative: &Path) -> io::Result<Arc<Self>> {
        relative
            .components()
            .try_fold(self.clone(), |dir, part| match part {
                Component::Normal(name) => dir.child(name),
                _ => Err(rejected()),
            })
    }

    pub fn open(
        &self,
        name: &OsStr,
        directory: bool,
        read_bytes: bool,
    ) -> io::Result<(File, Identity, PathBuf)> {
        if !segment(name) {
            return Err(rejected());
        }
        let path = self.path.join(name);
        let file = open_child(&self.file, name, &path, directory, read_bytes)?;
        let id = identity(&file, directory)?;
        Ok((file, id, path))
    }

    pub fn entries(&self) -> io::Result<Vec<OsString>> {
        list_entries(&self.file, &self.path)
    }
}

#[cfg(windows)]
fn open_top(path: &Path) -> io::Result<File> {
    require_fixed_disk(path)?;
    open_windows(path, true, false)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn require_fixed_disk(path: &Path) -> io::Result<()> {
    use std::path::Prefix;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(rejected());
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(rejected());
    };
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: the drive root is a NUL-terminated UTF-16 stack buffer.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err(rejected());
    }
    Ok(())
}
#[cfg(windows)]
fn open_child(
    _parent: &File,
    _name: &OsStr,
    path: &Path,
    directory: bool,
    read_bytes: bool,
) -> io::Result<File> {
    open_windows(path, directory, read_bytes)
}

#[cfg(windows)]
fn open_windows(path: &Path, directory: bool, read_bytes: bool) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    let mut options = fs::OpenOptions::new();
    if read_bytes {
        options.read(true);
    } else {
        options.access_mode(FILE_READ_ATTRIBUTES);
    }
    let flags = FILE_FLAG_OPEN_REPARSE_POINT
        | if directory {
            FILE_FLAG_BACKUP_SEMANTICS
        } else {
            0
        };
    // Hold each directory and the leaf without delete sharing until the read finishes.
    options
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(flags)
        .open(path)
}

#[cfg(windows)]
fn identity(file: &File, directory: bool) -> io::Result<Identity> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    };

    if !winapi_util::file::typ(file)?.is_disk() {
        return Err(rejected());
    }
    let info = winapi_util::file::information(file)?;
    let attributes = info.file_attributes() as u32;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.number_of_links() != 1)
        || info.file_index() == 0
    {
        return Err(rejected());
    }
    Ok(Identity(
        info.volume_serial_number(),
        info.file_index(),
        info.creation_time(),
    ))
}

#[cfg(windows)]
fn list_entries(_file: &File, path: &Path) -> io::Result<Vec<OsString>> {
    fs::read_dir(path)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

#[cfg(unix)]
fn open_top(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    Ok(open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?
    .into())
}

#[cfg(unix)]
fn open_child(
    parent: &File,
    name: &OsStr,
    _path: &Path,
    directory: bool,
    read_bytes: bool,
) -> io::Result<File> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, openat, statat};

    let stat = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let kind = FileType::from_raw_mode(stat.st_mode);
    if (!directory && (kind != FileType::RegularFile || stat.st_nlink != 1))
        || (directory && kind != FileType::Directory)
    {
        return Err(rejected());
    }
    let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if directory {
        flags |= OFlags::DIRECTORY;
    }
    #[cfg(target_os = "linux")]
    if !directory && !read_bytes {
        flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    }
    let _ = read_bytes;
    Ok(openat(parent, name, flags, Mode::empty())?.into())
}

#[cfg(unix)]
fn identity(file: &File, directory: bool) -> io::Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    if (directory && !meta.is_dir()) || (!directory && (!meta.is_file() || meta.nlink() != 1)) {
        return Err(rejected());
    }
    Ok(Identity(meta.dev(), meta.ino(), None))
}

#[cfg(unix)]
fn list_entries(file: &File, _path: &Path) -> io::Result<Vec<OsString>> {
    use std::os::unix::ffi::OsStrExt;
    rustix::fs::Dir::read_from(file)?
        .map(|entry| {
            entry
                .map(|entry| OsStr::from_bytes(entry.file_name().to_bytes()).to_os_string())
                .map_err(Into::into)
        })
        .collect()
}
