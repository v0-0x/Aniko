//! Running programs on Windows, where one and what it starts are kept
//! together by a job.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::{env, io, mem, ptr};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenProcess,
    PROCESS_SUSPEND_RESUME,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::util::windows::{check, registry_text, wide};

/// Where programs may be that aren't in `PATH`: what Sabiko installed, and
/// what was installed since Sabiko started, which only the registry knows.
pub fn usual_folders() -> Vec<PathBuf> {
    let for_all = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let paths = [
        registry_text(HKEY_LOCAL_MACHINE, for_all, "Path"),
        registry_text(HKEY_CURRENT_USER, "Environment", "Path"),
    ];
    let known: Vec<_> = paths.iter().flatten().flat_map(env::split_paths).collect();
    let winget = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let programs = env::var_os("ProgramFiles").map(PathBuf::from).into_iter();
    let own = programs.flat_map(|dir| ["qBittorrent", "Transmission", "mpv"].map(|p| dir.join(p)));
    [
        crate::paths::programs_dir(),
        crate::paths::home().join(r"scoop\shims"),
    ]
    .into_iter()
    .chain(winget.map(|dir| dir.join(r"Microsoft\WinGet\Links")))
    .chain(own)
    .chain(known)
    .collect()
}

/// Has a program for terminals run without one, which would flash up.
pub fn hide(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn set_apart(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

/// Opens a folder in Explorer.
pub fn open(folder: &Path) -> io::Result<()> {
    let folder = wide(folder);
    // SAFETY: a string that ends in a zero, and nothing for what isn't needed.
    let answer = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            wide("open").as_ptr(),
            folder.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Up to 32 it's an error.
    if answer.addr() > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// A program and what it started. They end when this is dropped, and with
/// Sabiko however that ends.
pub struct Group(OwnedHandle);

/// What Windows fills in when it's asked for a job's processes: how many
/// there are, how many of them are listed, and those.
#[repr(C)]
struct Processes {
    all: u32,
    count: u32,
    ids: [usize; 256],
}

impl Group {
    pub fn start(command: &mut Command) -> io::Result<(Child, Self)> {
        let job = job()?;
        // It doesn't start anything before it's in the job.
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        let process = child.as_raw_handle();
        let started = (|| {
            // SAFETY: both handles are open, here and in the next call.
            check(unsafe { AssignProcessToJobObject(job.as_raw_handle(), process) })?;
            if unsafe { NtResumeProcess(process) } < 0 {
                return Err(io::Error::other("it couldn't be resumed"));
            }
            Ok(())
        })();
        match started {
            Ok(()) => Ok((child, Self(job))),
            Err(e) => {
                let _ = child.kill();
                Err(e)
            }
        }
    }

    pub fn pause(&self, is_paused: bool) {
        for id in self.processes() {
            // SAFETY: the handle is checked, then owned. A process that has
            // ended isn't minded.
            unsafe {
                let process = OpenProcess(PROCESS_SUSPEND_RESUME, 0, id);
                if process.is_null() {
                    continue;
                }
                let process = OwnedHandle::from_raw_handle(process);
                if is_paused {
                    NtSuspendProcess(process.as_raw_handle());
                } else {
                    NtResumeProcess(process.as_raw_handle());
                }
            }
        }
    }

    /// The numbers of the first one and all it started.
    fn processes(&self) -> Vec<u32> {
        // SAFETY: an open handle, and room of the size that's said; as many
        // numbers are read as were filled in.
        unsafe {
            let mut list: Processes = mem::zeroed();
            let done = QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicProcessIdList,
                (&raw mut list).cast(),
                size_of_val(&list) as u32,
                ptr::null_mut(),
            );
            let count = if done == 0 { 0 } else { list.count as usize };
            list.ids.iter().take(count).map(|id| *id as u32).collect()
        }
    }

    /// Programs without a window can't be asked.
    pub fn ask_to_stop(&self) -> bool {
        false
    }

    pub fn kill(&self) {
        // SAFETY: the handle is open.
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}

/// A job whose programs end with its last handle.
fn job() -> io::Result<OwnedHandle> {
    // SAFETY: nothing is asked of it but a new handle, which is checked and
    // then owned; the limits are as large as said.
    unsafe {
        let job = CreateJobObjectW(ptr::null(), ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        check(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        Ok(job)
    }
}
