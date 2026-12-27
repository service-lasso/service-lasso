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
    finished: bool,
}
#[cfg(unix)]
impl Tree {
    pub fn spawn(spec: &LaunchSpec) -> io::Result<Self> {
        use std::os::unix::process::CommandExt;
        let mut command = command(spec);
        command.process_group(0);
        let child = command.spawn()?;
        Ok(Self {
            child,
            signaled: false,
            finished: false,
        })
    }
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.finished {
            return Ok(());
        }
        if !self.signaled {
            // The unreaped original child pins PID/PGID until this group signal.
            let result = unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
            if result != 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(libc::ESRCH) {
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
#[cfg(all(windows, test))]
#[path = "pty_windows.rs"]
#[allow(dead_code)]
mod pty_windows;

#[cfg(windows)]
struct OwnedJob(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl OwnedJob {
    fn create() -> io::Result<Self> {
        use std::{
            mem::{size_of, zeroed},
            os::windows::io::FromRawHandle,
        };
        use windows_sys::Win32::System::JobObjects::*;
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(raw) });
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
    fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        self.0.as_raw_handle()
    }
    fn assign(&self, process: windows_sys::Win32::Foundation::HANDLE) -> io::Result<()> {
        if unsafe {
            windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(self.raw(), process)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn terminate(&self) -> io::Result<()> {
        if unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.raw(), 1) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn wait_empty(&self) -> io::Result<()> {
        use windows_sys::Win32::System::JobObjects::*;
        loop {
            let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                unsafe { std::mem::zeroed() };
            if unsafe {
                QueryInformationJobObject(
                    self.raw(),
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
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(windows)]
pub struct Tree {
    child: Child,
    job: OwnedJob,
    finished: bool,
}
#[cfg(windows)]
impl Tree {
    pub fn spawn(spec: &LaunchSpec) -> io::Result<Self> {
        use std::{
            mem::{size_of, zeroed},
            os::windows::{io::AsRawHandle, process::CommandExt},
        };
        use windows_sys::Win32::{Foundation::*, System::Threading::*};
        let job = OwnedJob::create()?;
        let mut command = command(spec);
        command.creation_flags(CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        if let Err(error) = job.assign(child.as_raw_handle() as HANDLE) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        // The primary thread is suspended and cannot fork before job assignment.
        use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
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
            return Err(lasso_process::failure("resume assigned process failed"));
        }
        Ok(Self {
            child,
            job,
            finished: false,
        })
    }
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.finished {
            return Ok(());
        }
        self.job.terminate()?;
        self.child.wait()?;
        // Retain the original lease and Job until every assigned member exits.
        self.job.wait_empty()?;
        self.finished = true;
        Ok(())
    }
}
#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = self.stop();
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
