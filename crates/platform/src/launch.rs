use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io;
use std::mem;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetDriveTypeW, GetFileInformationByHandle, GetFinalPathNameByHandleW,
};
use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;

use crate::LaunchSpec;

const MAX_WINDOWS_PATH_UNITS: usize = 32_767;

pub(crate) struct ValidatedLaunch {
    executable_file: File,
    cwd_file: File,
    pub(crate) executable_path: PathBuf,
    cwd_path: PathBuf,
    pub(crate) executable: Vec<u16>,
    pub(crate) cwd: Vec<u16>,
    pub(crate) command_line: Vec<u16>,
    pub(crate) environment: Vec<u16>,
}

impl ValidatedLaunch {
    pub(crate) fn new(spec: &LaunchSpec) -> io::Result<Self> {
        let (executable_file, executable_path) = open_local_path(&spec.executable, false)?;
        let (cwd_file, cwd_path) = open_local_path(&spec.cwd, true)?;
        Ok(Self {
            executable_file,
            cwd_file,
            executable: wide_z(executable_path.as_os_str())?,
            cwd: wide_z(cwd_path.as_os_str())?,
            command_line: command_line(&executable_path, &spec.args)?,
            environment: environment_block(&spec.environment)?,
            executable_path,
            cwd_path,
        })
    }

    pub(crate) fn pin_executable(&self) -> io::Result<File> {
        self.executable_file.try_clone()
    }

    pub(crate) fn terminal_arguments(args: &[OsString]) -> io::Result<OsString> {
        let mut units = Vec::new();
        append_arguments(&mut units, args)?;
        Ok(OsString::from_wide(
            units.strip_prefix(&[u16::from(b' ')]).unwrap_or(&units),
        ))
    }

    pub(crate) fn verify_opened_paths(&self, process: HANDLE) -> io::Result<()> {
        let mut image = vec![0; MAX_WINDOWS_PATH_UNITS];
        let mut length = image.len() as u32;
        // SAFETY: the process handle is retained by the caller. The buffer holds `length` UTF-16 units.
        if unsafe { QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut length) } == 0 {
            return Err(io::Error::last_os_error());
        }
        image.truncate(length as usize);
        let image = PathBuf::from(OsString::from_wide(&image));
        let (opened_image, _) = open_local_path(&image, false)?;
        let (opened_cwd, _) = open_local_path(&self.cwd_path, true)?;
        if file_identity(&opened_image)? != file_identity(&self.executable_file)?
            || file_identity(&opened_cwd)? != file_identity(&self.cwd_file)?
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "launch paths changed after validation",
            ));
        }
        Ok(())
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn fixed_disk(path: &Path) -> io::Result<()> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(invalid("launch requires an absolute local disk path"));
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(invalid("launch requires an absolute local disk path"));
    };
    if !path.is_absolute() {
        return Err(invalid("launch requires an absolute local disk path"));
    }
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: root is a NUL-terminated drive root.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err(invalid("launch requires a local fixed disk"));
    }
    Ok(())
}

fn open_local_path(path: &Path, directory: bool) -> io::Result<(File, PathBuf)> {
    fixed_disk(path)?;
    if !directory {
        require_exe(path)?;
    }

    // Share reads of the image while pinning it against replacements during process creation.
    // The cwd permits other writes while its directory entry is pinned.
    let mut options = OpenOptions::new();
    options.access_mode(FILE_READ_ATTRIBUTES);
    if directory {
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    } else {
        options.share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
        return Err(invalid(
            "launch requires a native executable and a directory",
        ));
    }
    let resolved = final_path(&file)?;
    fixed_disk(&resolved)?;
    if !directory {
        require_exe(&resolved)?;
    }
    Ok((file, resolved))
}

pub fn canonical_local_directory(path: &Path) -> io::Result<PathBuf> {
    open_local_path(path, true).map(|(_, canonical)| canonical)
}

fn require_exe(path: &Path) -> io::Result<()> {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        Ok(())
    } else {
        Err(invalid("launch requires a native .exe image"))
    }
}

fn final_path(file: &File) -> io::Result<PathBuf> {
    let mut units = vec![0; MAX_WINDOWS_PATH_UNITS];
    // SAFETY: the open file handle and output buffer remain valid during the call.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            units.as_mut_ptr(),
            units.len() as u32,
            0,
        )
    } as usize;
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    if length >= units.len() {
        return Err(invalid("resolved launch path is too long"));
    }
    Ok(PathBuf::from(OsString::from_wide(&units[..length])))
}

fn file_identity(file: &File) -> io::Result<(u32, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file retains the handle and info provides writable storage.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((info.dwVolumeSerialNumber, index))
}

fn wide_z(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = text.encode_wide().collect();
    if units.contains(&0) {
        return Err(invalid("launch strings cannot contain NUL"));
    }
    units.push(0);
    Ok(units)
}

fn command_line(program: &Path, args: &[OsString]) -> io::Result<Vec<u16>> {
    // argv[0] uses the Windows image-name rule. The remaining values use CRT quoting.
    let mut result = vec![u16::from(b'"')];
    result.extend(program.as_os_str().encode_wide());
    result.push(u16::from(b'"'));
    append_arguments(&mut result, args)?;
    result.push(0);
    if result.len() > MAX_WINDOWS_PATH_UNITS {
        return Err(invalid("launch command line is too long"));
    }
    Ok(result)
}

fn append_arguments(result: &mut Vec<u16>, args: &[OsString]) -> io::Result<()> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    for arg in args {
        result.extend([u16::from(b' '), QUOTE]);
        let mut backslashes = 0;
        for unit in arg.encode_wide() {
            match unit {
                0 => return Err(invalid("launch arguments cannot contain NUL")),
                BACKSLASH => {
                    backslashes += 1;
                    continue;
                }
                QUOTE => result.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1)),
                _ => {}
            }
            result.extend(std::iter::repeat_n(BACKSLASH, mem::take(&mut backslashes)));
            result.push(unit);
        }
        result.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
        result.push(QUOTE);
    }
    Ok(())
}

fn environment_block(entries: &[(OsString, OsString)]) -> io::Result<Vec<u16>> {
    // The R0B profile accepts ASCII variable names so ordering and duplicate detection match
    // Windows' case-insensitive environment lookup. Values support the full Windows string type.
    let mut sorted = BTreeMap::new();
    for (key, value) in entries {
        let key = key
            .to_str()
            .filter(|name| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_graphic() && byte != b'=')
            })
            .ok_or_else(|| invalid("invalid profile environment variable name"))?;
        if sorted
            .insert(key.to_ascii_uppercase(), (key, value))
            .is_some()
        {
            return Err(invalid("duplicate profile environment variable"));
        }
    }
    let mut block = Vec::new();
    for (key, value) in sorted.into_values() {
        block.extend(key.encode_utf16());
        block.push(u16::from(b'='));
        block.extend(wide_z(value)?);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}
