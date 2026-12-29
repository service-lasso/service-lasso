#[cfg(target_os = "macos")]
#[path = "custody_darwin_ordinary.rs"]
mod darwin_ordinary;
#[cfg(target_os = "linux")]
#[path = "pty.rs"]
pub mod pty;
use lasso_process::LaunchSpec;
use std::{
    io,
    process::{Child, Command, Stdio},
};
#[cfg(unix)]
pub struct Tree {
    child: Child,
    signaled: bool,
    dispatch_accepted: bool,
    finished: bool,
    #[cfg(target_os = "macos")]
    darwin_original: Option<darwin_ordinary::Identity>,
}
#[cfg(unix)]
impl Tree {
    pub fn spawn(spec: &LaunchSpec) -> io::Result<Self> {
        Self::spawn_with_input(spec, Stdio::null())
    }
    pub fn spawn_with_input(spec: &LaunchSpec, input: Stdio) -> io::Result<Self> {
        use std::os::unix::process::CommandExt;
        let mut command = command(spec);
        command.stdin(input).process_group(0);
        let child = command.spawn()?;
        #[cfg(target_os = "macos")]
        let darwin_original = darwin_ordinary::Identity::after_new_group(&child);
        Ok(Self {
            child,
            signaled: false,
            dispatch_accepted: false,
            finished: false,
            #[cfg(target_os = "macos")]
            darwin_original,
        })
    }
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }
    pub fn stop_dispatched(&self) -> bool {
        self.dispatch_accepted
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.finished {
            return Ok(());
        }
        if !self.signaled {
            // The unreaped original child pins PID/PGID until this group signal.
            let result = unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
            self.dispatch_accepted = result == 0;
            if result != 0 {
                let e = io::Error::last_os_error();
                let accepted = e.raw_os_error() == Some(libc::ESRCH);
                #[cfg(target_os = "macos")]
                let accepted = accepted
                    || (e.raw_os_error() == Some(libc::EPERM)
                        && self
                            .darwin_original
                            .as_ref()
                            .is_some_and(|original| original.dead_original_alone(&self.child)));
                if !accepted {
                    return Err(e);
                }
            }
            self.signaled = true; // Never signal this numerical PGID after reaping.
        }
        self.child.wait()?;
        #[cfg(target_os = "linux")]
        {
            // This dedicated custodian is a subreaper and spawns only this tree.
            loop {
                let result = unsafe { libc::waitpid(-1, std::ptr::null_mut(), 0) };
                if result < 0 {
                    let error = io::Error::last_os_error();
                    match error.raw_os_error() {
                        Some(libc::ECHILD) => break,
                        Some(libc::EINTR) => continue,
                        _ => return Err(error),
                    }
                }
            }
        }
        self.finished = true;
        Ok(())
    }
}
#[cfg(windows)]
pub struct Tree {
    child: Child,
    dispatch_accepted: bool,
    job: windows_sys::Win32::Foundation::HANDLE,
    finished: bool,
}
#[cfg(windows)]
impl Tree {
    pub fn spawn(spec: &LaunchSpec) -> io::Result<Self> {
        use std::{
            mem::{size_of, zeroed},
            os::windows::{io::AsRawHandle, process::CommandExt},
        };
        use windows_sys::Win32::{
            Foundation::*,
            System::{JobObjects::*, Threading::*},
        };
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            unsafe { CloseHandle(job) };
            return Err(io::Error::last_os_error());
        }
        let mut command = command(spec);
        command.creation_flags(CREATE_SUSPENDED);
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => {
                unsafe { CloseHandle(job) };
                return Err(e);
            }
        };
        if unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) } == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            unsafe { CloseHandle(job) };
            return Err(error);
        }
        // The primary thread is suspended and cannot fork before job assignment.
        use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            unsafe { CloseHandle(job) };
            return Err(error);
        }
        let mut entry: THREADENTRY32 = unsafe { zeroed() };
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut found = false;
        let mut next = unsafe { Thread32First(snapshot, &mut entry) };
        while next != 0 {
            if entry.th32OwnerProcessID == child.id() {
                let thread = unsafe {
                    OpenThread(
                        THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                        0,
                        entry.th32ThreadID,
                    )
                };
                if !thread.is_null() {
                    // Validate the opened object, not the earlier snapshot TID.
                    if unsafe { GetProcessIdOfThread(thread) } == child.id() {
                        found = unsafe { ResumeThread(thread) } != u32::MAX;
                    }
                    unsafe { CloseHandle(thread) };
                }
                break;
            }
            next = unsafe { Thread32Next(snapshot, &mut entry) };
        }
        unsafe { CloseHandle(snapshot) };
        if !found {
            let _ = child.kill();
            let _ = child.wait();
            unsafe { CloseHandle(job) };
            return Err(lasso_process::failure("resume assigned process failed"));
        }
        Ok(Self {
            child,
            job,
            dispatch_accepted: false,
            finished: false,
        })
    }
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }
    pub fn stop_dispatched(&self) -> bool {
        self.dispatch_accepted
    }
    pub fn stop(&mut self) -> io::Result<()> {
        use windows_sys::Win32::System::JobObjects::*;
        if self.finished {
            return Ok(());
        }
        if unsafe { TerminateJobObject(self.job, lasso_process::WINDOWS_STOP_EXIT_CODE) } == 0 {
            return Err(io::Error::last_os_error());
        }
        self.dispatch_accepted = true;
        self.child.wait()?;
        // Termination is asynchronous; retain lease/job until all members exit.
        loop {
            let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                unsafe { std::mem::zeroed() };
            if unsafe {
                QueryInformationJobObject(
                    self.job,
                    JobObjectBasicAccountingInformation,
                    &mut accounting as *mut _ as *mut _,
                    std::mem::size_of_val(&accounting) as u32,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if accounting.ActiveProcesses == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.finished = true;
        Ok(())
    }
}
#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = self.stop();
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job) };
    }
}
#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
fn command(spec: &LaunchSpec) -> Command {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .env_clear()
        .envs(&spec.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}
