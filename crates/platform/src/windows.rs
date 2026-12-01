use std::ffi::OsString;
use std::io;
use std::mem::{size_of, size_of_val};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
use windows_sys::Win32::Foundation::{
    FILETIME, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, GetProcessTimes, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::launch::ValidatedLaunch;
use crate::{LaunchSpec, OWNED_TERMINATION_CODE, ProcessIdentity, ProcessIo};

/// The only authority for process inspection or escalation. The job owns descendant cleanup.
pub struct OwnedProcess {
    job: OwnedHandle,
    process: OwnedHandle,
    identity: ProcessIdentity,
}

impl OwnedProcess {
    pub fn identity(&self) -> ProcessIdentity {
        self.identity
    }

    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        let process = self.process.as_raw_handle();
        // SAFETY: the handle belongs to this owner and the zero timeout polls without waiting.
        match unsafe { WaitForSingleObject(process, 0) } {
            WAIT_TIMEOUT => Ok(None),
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: the process handle remains open and code provides writable storage.
                checked(unsafe { GetExitCodeProcess(process, &mut code) })?;
                Ok(Some(code))
            }
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected process wait result")),
        }
    }

    pub fn active_processes(&self) -> io::Result<u32> {
        let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job handle remains open. The buffer has the size for this query class.
        checked(unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut accounting).cast(),
                size_of_val(&accounting) as u32,
                null_mut(),
            )
        })?;
        Ok(accounting.ActiveProcesses)
    }

    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: this handle names the private job that was created for this worker.
        checked(unsafe { TerminateJobObject(self.job.as_raw_handle(), OWNED_TERMINATION_CODE) })
    }
}

/// Validate and launch a worker inside its private Windows job.
///
/// Call from a blocking task on the Tokio runtime that will use the three returned pipes.
pub fn spawn(spec: &LaunchSpec) -> io::Result<(OwnedProcess, ProcessIo)> {
    let mut launch = ValidatedLaunch::new(spec)?;
    let job = create_job()?;
    let (child_stdin, stdin) = pipe()?;
    let (stdout, child_stdout) = pipe()?;
    let (stderr, child_stderr) = pipe()?;
    let child_handles = [
        child_stdin.as_raw_handle(),
        child_stdout.as_raw_handle(),
        child_stderr.as_raw_handle(),
    ];
    make_inheritable(&child_handles)?;
    let jobs = [job.as_raw_handle()];
    let mut attributes = Attributes::new(&child_handles, &jobs)?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: child_handles[0],
            hStdOutput: child_handles[1],
            hStdError: child_handles[2],
            ..STARTUPINFOW::default()
        },
        lpAttributeList: attributes.raw(),
    };
    let mut process_info = PROCESS_INFORMATION::default();
    // SAFETY: UTF-16 strings and the explicit environment are terminated. The command line and
    // process info are writable. The extended startup info, its attribute backing values and all
    // handles remain live. The list restricts inheritance to the three pipe ends and assigns
    // the job at creation, including before any call to resume the suspended worker.
    checked(unsafe {
        CreateProcessW(
            launch.executable.as_ptr(),
            launch.command_line.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_NO_WINDOW
                | CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            launch.environment.as_ptr().cast(),
            launch.cwd.as_ptr(),
            (&raw const startup).cast(),
            &mut process_info,
        )
    })?;
    // SAFETY: successful CreateProcessW returned two newly owned, non-null handles.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process_info.hProcess),
            OwnedHandle::from_raw_handle(process_info.hThread),
        )
    };
    drop(attributes);
    drop((child_stdin, child_stdout, child_stderr));

    // Every error from here closes the private kill-on-close job while the worker is suspended.
    let raw_process = process.as_raw_handle();
    launch.verify_opened_paths(raw_process)?;
    let identity = ProcessIdentity {
        pid: process_info.dwProcessId,
        creation_time: creation_time(raw_process)?,
    };
    let pipes = ProcessIo {
        stdin: Box::pin(ChildStdin::from_std(stdin.into())?),
        stdout: Box::pin(ChildStdout::from_std(stdout.into())?),
        stderr: Box::pin(ChildStderr::from_std(stderr.into())?),
    };
    // SAFETY: thread is the retained handle of this worker's suspended primary thread.
    match unsafe { ResumeThread(thread.as_raw_handle()) } {
        1 => {}
        u32::MAX => return Err(io::Error::last_os_error()),
        _ => return Err(io::Error::other("unexpected worker suspend count")),
    }
    Ok((
        OwnedProcess {
            job,
            process,
            identity,
        },
        pipes,
    ))
}

/// Validate a launch specification without spawning a child process.
pub fn validate_launch(spec: &LaunchSpec) -> io::Result<()> {
    let _ = ValidatedLaunch::new(spec)?;
    Ok(())
}

/// Launch a user-visible terminal window bound to the validated executable, neutral cwd,
/// and per-child environment without capturing terminal output.
pub fn open_scoped_terminal(spec: &LaunchSpec) -> io::Result<ProcessIdentity> {
    // Pass the CRT-quoted argument string as data. No provider value is part of the script.
    // Keep the validated image pinned until Process.Start has opened it in this console.
    const SCRIPT: &str = concat!(
        "$pin = [Microsoft.Win32.SafeHandles.SafeFileHandle]::new([IntPtr][long]$env:AGENT_LENS_TERM_PIN, $true); ",
        "$info = [Diagnostics.ProcessStartInfo]::new($env:AGENT_LENS_TERM_EXE, $env:AGENT_LENS_TERM_ARGS); ",
        "$info.UseShellExecute = $false; ",
        "$env:AGENT_LENS_TERM_PIN = $null; $env:AGENT_LENS_TERM_EXE = $null; $env:AGENT_LENS_TERM_ARGS = $null; ",
        "try { $child = [Diagnostics.Process]::Start($info) } finally { $pin.Dispose() }; ",
        "if ($null -ne $child) { $child.WaitForExit(); $child.Dispose() }",
    );
    let launch = ValidatedLaunch::new(spec)?;
    let pin = launch.pin_executable()?;
    let handles = [pin.as_raw_handle()];
    make_inheritable(&handles)?;
    let mut env = spec.environment.clone();
    env.extend([
        (
            "AGENT_LENS_TERM_EXE".into(),
            launch.executable_path.as_os_str().to_owned(),
        ),
        (
            "AGENT_LENS_TERM_ARGS".into(),
            ValidatedLaunch::terminal_arguments(&spec.args)?,
        ),
        (
            "AGENT_LENS_TERM_PIN".into(),
            (handles[0] as isize).to_string().into(),
        ),
    ]);
    let mut shell = ValidatedLaunch::new(&LaunchSpec {
        executable: powershell_path()?,
        cwd: spec.cwd.clone(),
        args: ["-NoLogo", "-NoProfile", "-NoExit", "-Command", SCRIPT]
            .into_iter()
            .map(OsString::from)
            .collect(),
        environment: env,
    })?;
    let mut attributes = Attributes::new(&handles, &[])?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            ..STARTUPINFOW::default()
        },
        lpAttributeList: attributes.raw(),
    };
    let mut process_info = PROCESS_INFORMATION::default();
    // SAFETY: ValidatedLaunch owns the terminated UTF-16 inputs. The attribute list restricts
    // inheritance to the executable pin, and no standard handles are redirected.
    checked(unsafe {
        CreateProcessW(
            shell.executable.as_ptr(),
            shell.command_line.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_NEW_CONSOLE
                | CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            shell.environment.as_ptr().cast(),
            shell.cwd.as_ptr(),
            (&raw const startup).cast(),
            &mut process_info,
        )
    })?;
    // SAFETY: CreateProcessW returned owned process and thread handles.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process_info.hProcess),
            OwnedHandle::from_raw_handle(process_info.hThread),
        )
    };
    let result = (|| {
        let raw = process.as_raw_handle();
        shell.verify_opened_paths(raw)?;
        let creation_time = creation_time(raw)?;
        // SAFETY: this is the retained primary thread of the just-created suspended shell.
        match unsafe { ResumeThread(thread.as_raw_handle()) } {
            1 => Ok(ProcessIdentity {
                pid: process_info.dwProcessId,
                creation_time,
            }),
            u32::MAX => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected terminal suspend count")),
        }
    })();
    if result.is_err() {
        // SAFETY: the process handle names the suspended shell created above.
        unsafe { TerminateProcess(process.as_raw_handle(), OWNED_TERMINATION_CODE) };
    }
    result
}

fn powershell_path() -> io::Result<PathBuf> {
    let mut units = vec![0; 32_767];
    // SAFETY: the buffer is writable and holds the indicated number of UTF-16 code units.
    let len = unsafe { GetSystemDirectoryW(units.as_mut_ptr(), units.len() as u32) } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= units.len() {
        return Err(io::Error::other("system directory path is too long"));
    }
    Ok(PathBuf::from(OsString::from_wide(&units[..len]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

fn checked(status: i32) -> io::Result<()> {
    if status == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn create_job() -> io::Result<OwnedHandle> {
    // SAFETY: null arguments request a new private job with a non-inheritable handle.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateJobObjectW returned a new handle and transferred ownership.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the job handle remains open and limits is the correct Win32 input layout.
    checked(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    })?;
    Ok(job)
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: read and write are writable out-pointers. Null attributes make both handles
    // non-inheritable; zero requests the system's default buffer size.
    checked(unsafe { CreatePipe(&mut read, &mut write, null(), 0) })?;
    // SAFETY: successful CreatePipe returned two newly owned, non-null handles.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    })
}

fn make_inheritable(handles: &[HANDLE]) -> io::Result<()> {
    for &handle in handles {
        // SAFETY: these pipe handles remain open through process creation.
        checked(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }
    Ok(())
}

fn creation_time(process: HANDLE) -> io::Result<u64> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: process is a retained process handle and each timestamp is writable.
    checked(unsafe {
        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)
    })?;
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

struct Attributes<'a> {
    storage: Vec<usize>,
    _handles: &'a [HANDLE],
    _jobs: &'a [HANDLE],
}

impl<'a> Attributes<'a> {
    fn new(handles: &'a [HANDLE], jobs: &'a [HANDLE]) -> io::Result<Self> {
        let count = if jobs.is_empty() { 1 } else { 2 };
        let mut bytes = 0;
        // SAFETY: a null list is the documented size query and bytes is writable.
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut bytes) };
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0_usize; bytes.div_ceil(size_of::<usize>())];
        // SAFETY: storage is pointer-aligned and has at least the requested number of bytes.
        checked(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), count, 0, &mut bytes)
        })?;
        let mut attributes = Self {
            storage,
            _handles: handles,
            _jobs: jobs,
        };
        // SAFETY: the list is initialized. The input arrays have exactly the supplied sizes
        // and the borrows keep them alive through DeleteProcThreadAttributeList.
        unsafe {
            checked(UpdateProcThreadAttribute(
                attributes.raw(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                null_mut(),
                null(),
            ))?;
            if !jobs.is_empty() {
                checked(UpdateProcThreadAttribute(
                    attributes.raw(),
                    0,
                    PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                    jobs.as_ptr().cast(),
                    size_of_val(jobs),
                    null_mut(),
                    null(),
                ))?;
            }
        }
        Ok(attributes)
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: Attributes owns the initialized list and keeps both attached arrays borrowed.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}
