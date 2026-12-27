//! Dormant ConPTY API boundary. Process creation and Job authority stay separate.
#![cfg(windows)]

#[path = "pty_windows/session.rs"]
mod session;

use std::{
    ffi::c_void,
    fs::File,
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle},
};

type Handle = *mut c_void;
type Console = isize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Coord {
    x: i16,
    y: i16,
}

type Create = unsafe extern "system" fn(Coord, Handle, Handle, u32, *mut Console) -> i32;
type Resize = unsafe extern "system" fn(Console, Coord) -> i32;
type Close = unsafe extern "system" fn(Console);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(
        read: *mut Handle,
        write: *mut Handle,
        attributes: *const c_void,
        size: u32,
    ) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
}

/// Original synchronous anonymous pipe endpoints. A null security descriptor
/// makes both non-inheritable: only the explicit ConPTY association uses them.
pub(crate) struct Pipe {
    pub(crate) read: File,
    pub(crate) write: File,
}

impl Pipe {
    pub(crate) fn create() -> io::Result<Self> {
        let mut read = std::ptr::null_mut();
        let mut write = std::ptr::null_mut();
        // CreatePipe with no OVERLAPPED mode produces synchronous endpoints.
        if unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), 4096) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Successful CreatePipe transfers exactly these original handles.
        Ok(Self {
            read: unsafe { File::from_raw_handle(read) },
            write: unsafe { File::from_raw_handle(write) },
        })
    }
}

/// Loaded only from the already resident Windows system module. Missing APIs do
/// not prevent ordinary process custody from starting on an unsupported host.
pub(crate) struct Api {
    create: Create,
    resize: Resize,
    close: Close,
}

impl Api {
    pub(crate) fn load() -> io::Result<Self> {
        let name: Vec<_> = "kernel32.dll\0".encode_utf16().collect();
        // Kernel32 is a process-lifetime module already required by this binary.
        let module = unsafe { GetModuleHandleW(name.as_ptr()) };
        if module.is_null() {
            return Err(io::Error::last_os_error());
        }
        let resolve = |name: &'static [u8]| -> io::Result<*const c_void> {
            // Every supplied name below is a fixed NUL-terminated byte string.
            let address = unsafe { GetProcAddress(module, name.as_ptr()) };
            if address.is_null() {
                Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "ConPTY unavailable",
                ))
            } else {
                Ok(address)
            }
        };
        // Each export is paired with its documented system ABI signature.
        Ok(Self {
            create: unsafe {
                mem::transmute::<*const c_void, Create>(resolve(b"CreatePseudoConsole\0")?)
            },
            resize: unsafe {
                mem::transmute::<*const c_void, Resize>(resolve(b"ResizePseudoConsole\0")?)
            },
            close: unsafe {
                mem::transmute::<*const c_void, Close>(resolve(b"ClosePseudoConsole\0")?)
            },
        })
    }
}

fn geometry(rows: u16, columns: u16) -> io::Result<Coord> {
    if !(1..=512).contains(&rows) || !(1..=512).contains(&columns) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid terminal geometry",
        ));
    }
    Ok(Coord {
        x: columns as i16,
        y: rows as i16,
    })
}

fn checked_result(result: i32) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::other("ConPTY operation failed"))
    } else {
        Ok(())
    }
}

/// An original console handle; callers must supply held synchronous pipe handles.
/// This type deliberately supplies no launch, attach-by-PID or public activation.
#[must_use = "the original console must be closed while its output is being drained"]
pub(crate) struct PseudoConsole {
    api: Api,
    handle: Console,
}

impl PseudoConsole {
    /// Borrow the original synchronous input-read and output-write endpoints.
    pub(crate) fn create(input: &Pipe, output: &Pipe, rows: u16, columns: u16) -> io::Result<Self> {
        let size = geometry(rows, columns)?;
        let api = Api::load()?;
        let mut handle = 0;
        // No inherited cursor mode: creation cannot depend on an unanswered
        // terminal cursor-position request. The caller owns both pipe handles.
        checked_result(unsafe {
            (api.create)(
                size,
                input.read.as_raw_handle(),
                output.write.as_raw_handle(),
                0,
                &mut handle,
            )
        })?;
        if handle == 0 {
            return Err(io::Error::other("missing ConPTY handle"));
        }
        Ok(Self { api, handle })
    }

    pub(crate) fn resize(&self, rows: u16, columns: u16) -> io::Result<()> {
        let size = geometry(rows, columns)?;
        checked_result(unsafe { (self.api.resize)(self.handle, size) })
    }

    /// Must run concurrently with output draining. Return alone proves neither
    /// pipe EOF nor process exit, including on Windows versions with async close.
    pub(crate) fn close(self) {
        unsafe { (self.api.close)(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_is_checked_before_native_api_access() {
        for (rows, columns) in [(0, 1), (1, 0), (513, 1), (1, 513), (u16::MAX, 80)] {
            assert!(geometry(rows, columns).is_err());
        }
        let value = geometry(36, 120).unwrap();
        assert_eq!((value.x, value.y), (120, 36));
    }

    #[test]
    fn original_synchronous_pipe_delivers_bytes_then_positive_eof() -> io::Result<()> {
        use std::io::{Read, Write};
        let Pipe {
            mut read,
            mut write,
        } = Pipe::create()?;
        write.write_all(b"owned-pipe")?;
        drop(write);
        let mut bytes = Vec::new();
        read.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"owned-pipe");
        assert_eq!(read.read(&mut [0])?, 0);
        Ok(())
    }
}

/// One private input attempt. Neither payload nor partial-delivery counts are a
/// public receipt; any incomplete result must quarantine the controller.
pub(crate) enum Delivery {
    Complete,
    Incomplete,
    Uncertain,
}

struct PrivateBytes(Vec<u8>);
impl Drop for PrivateBytes {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

struct PendingWrite {
    worker: std::thread::JoinHandle<()>,
    reply: std::sync::mpsc::Receiver<bool>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Retains an uncertain original writer until it positively completes. It never
/// closes an in-use file handle or admits a second input after uncertainty.
pub(crate) struct InputWriter {
    pipe: File,
    pending: Option<PendingWrite>,
    quarantined: bool,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CancelSynchronousIo(thread: Handle) -> i32;
}

impl InputWriter {
    pub(crate) fn new(pipe: File) -> Self {
        Self {
            pipe,
            pending: None,
            quarantined: false,
        }
    }

    pub(crate) fn input(&mut self, bytes: Vec<u8>) -> io::Result<Delivery> {
        use std::{
            io::Write,
            sync::{
                atomic::{AtomicBool, Ordering},
                mpsc, Arc,
            },
            time::{Duration, Instant},
        };
        let bytes = PrivateBytes(bytes);
        if self.quarantined || self.pending.is_some() {
            return Err(io::Error::other("terminal input quarantined"));
        }
        if !(1..=48000).contains(&bytes.0.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid terminal input size",
            ));
        }
        let mut pipe = self.pipe.try_clone()?;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&cancel);
        let (send, reply) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("terminal-input".into())
            .spawn(move || {
                let mut offset = 0;
                while offset < bytes.0.len() && !cancelled.load(Ordering::Acquire) {
                    match pipe.write(&bytes.0[offset..]) {
                        Ok(0) => break,
                        Ok(n) => offset += n,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                let _ = send.send(offset == bytes.0.len());
            })?;
        self.pending = Some(PendingWrite {
            worker,
            reply,
            cancel,
        });
        let pending = self.pending.as_ref().unwrap();
        match pending.reply.recv_timeout(Duration::from_millis(400)) {
            Ok(complete) => return Ok(self.completed(complete)),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.quarantined = true;
                return Ok(Delivery::Uncertain);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // Cancellation can race entry into WriteFile. Repeat against the same
        // held original thread handle until an acknowledgement or the bounded
        // cancellation budget, rather than assuming a cancellation call is EOF.
        self.quarantined = true;
        pending.cancel.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            unsafe { CancelSynchronousIo(pending.worker.as_raw_handle()) };
            match pending.reply.recv_timeout(Duration::from_millis(10)) {
                Ok(complete) => return Ok(self.completed(complete)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(Delivery::Uncertain),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(Delivery::Uncertain),
            }
        }
    }

    /// Called while the original Job is being drained. A false answer requires
    /// retaining this owner; dropping a JoinHandle is not a writer-drain proof.
    pub(crate) fn writer_finished(&mut self) -> bool {
        let Some(pending) = self.pending.as_ref() else {
            return true;
        };
        pending
            .cancel
            .store(true, std::sync::atomic::Ordering::Release);
        unsafe { CancelSynchronousIo(pending.worker.as_raw_handle()) };
        if !pending.worker.is_finished() {
            return false;
        }
        let pending = self.pending.take().unwrap();
        pending.worker.join().is_ok()
    }

    fn completed(&mut self, complete: bool) -> Delivery {
        let pending = self.pending.take().unwrap();
        if pending.worker.join().is_err() {
            self.quarantined = true;
            Delivery::Uncertain
        } else if complete {
            Delivery::Complete
        } else {
            self.quarantined = true;
            Delivery::Incomplete
        }
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use std::{
        io::Read,
        time::{Duration, Instant},
    };

    #[test]
    fn one_input_attempt_delivers_exact_bytes_with_an_independent_reader() -> io::Result<()> {
        let Pipe { mut read, write } = Pipe::create()?;
        let expected = vec![b'x'; 48000];
        let reader = std::thread::spawn(move || {
            let mut bytes = vec![0; 48000];
            read.read_exact(&mut bytes)?;
            io::Result::Ok(bytes)
        });
        let mut writer = InputWriter::new(write);
        assert!(matches!(
            writer.input(expected.clone())?,
            Delivery::Complete
        ));
        assert_eq!(reader.join().unwrap()?, expected);
        assert!(writer.writer_finished());
        assert!(writer.input(vec![0; 48001]).is_err());
        Ok(())
    }

    #[test]
    fn backpressure_cancels_original_writer_and_refuses_any_second_input() -> io::Result<()> {
        let Pipe { read, write } = Pipe::create()?;
        let mut writer = InputWriter::new(write);
        let started = Instant::now();
        assert!(!matches!(
            writer.input(vec![b'x'; 48000])?,
            Delivery::Complete
        ));
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(writer.input(vec![b'y']).is_err());
        // Release this original peer, then require positive original-thread exit.
        drop(read);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !writer.writer_finished() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(writer.input(vec![b'z']).is_err());
        Ok(())
    }
}

fn wide(value: &std::ffi::OsStr) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let mut value: Vec<_> = value.encode_wide().collect();
    if value.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "NUL in process declaration",
        ));
    }
    value.push(0);
    Ok(value)
}

// Standard Windows argv quoting. The explicit application path is passed
// separately to CreateProcessW; no shell or executable search participates.
fn quote(value: &std::ffi::OsStr, output: &mut Vec<u16>) -> io::Result<()> {
    let value = wide(value)?;
    output.push(b'"' as u16);
    let mut slashes = 0;
    for &unit in &value[..value.len() - 1] {
        if unit == b'\\' as u16 {
            slashes += 1;
            continue;
        }
        let count = if unit == b'"' as u16 {
            slashes * 2 + 1
        } else {
            slashes
        };
        output.extend(std::iter::repeat_n(b'\\' as u16, count));
        output.push(unit);
        slashes = 0;
    }
    output.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
    output.push(b'"' as u16);
    Ok(())
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CompareStringOrdinal(
        a: *const u16,
        a_len: i32,
        b: *const u16,
        b_len: i32,
        ignore_case: i32,
    ) -> i32;
}

fn environment(values: &std::collections::BTreeMap<String, String>) -> io::Result<PrivateWide> {
    let mut entries = Vec::new();
    for (key, value) in values {
        if key.is_empty() || key.contains('=') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid process environment key",
            ));
        }
        let key = wide(std::ffi::OsStr::new(key))?;
        let value = wide(std::ffi::OsStr::new(value))?;
        if key.len() > 32767 || value.len() > 32767 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "oversized process environment",
            ));
        }
        entries.push((key, value));
    }
    // Windows requires case-insensitive Unicode ordering. Detect ambiguous keys
    // using that same OS comparison rather than Rust Unicode case conversion.
    let compare = |a: &[u16], b: &[u16]| unsafe {
        CompareStringOrdinal(
            a.as_ptr(),
            (a.len() - 1) as i32,
            b.as_ptr(),
            (b.len() - 1) as i32,
            1,
        )
    };
    let mut failed = false;
    entries.sort_by(|a, b| match compare(&a.0, &b.0) {
        1 => std::cmp::Ordering::Less,
        2 => std::cmp::Ordering::Equal,
        3 => std::cmp::Ordering::Greater,
        _ => {
            failed = true;
            std::cmp::Ordering::Equal
        }
    });
    if failed
        || entries
            .windows(2)
            .any(|pair| compare(&pair[0].0, &pair[1].0) != 1)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ambiguous process environment",
        ));
    }
    let mut block = PrivateWide(Vec::new());
    for (key, value) in entries {
        if block.0.len() + key.len() + value.len() + 1 > 32767 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "oversized process environment",
            ));
        }
        block.0.extend_from_slice(&key[..key.len() - 1]);
        block.0.push(b'=' as u16);
        block.0.extend(value);
    }
    block.0.push(0);
    if block.0.len() == 1 {
        block.0.push(0);
    }
    Ok(block)
}

struct PrivateWide(Vec<u16>);
impl Drop for PrivateWide {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

struct Attributes {
    storage: Vec<usize>,
    initialized: bool,
    jobs: Box<[Handle; 1]>,
}
impl Attributes {
    fn new(console: &PseudoConsole, job: &super::OwnedJob) -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::*;
        let mut bytes = 0;
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut bytes) };
        if bytes == 0 || bytes > 65536 {
            return Err(io::Error::other("invalid process attribute capacity"));
        }
        let mut value = Self {
            storage: vec![0; bytes.div_ceil(size_of::<usize>())],
            initialized: false,
            jobs: Box::new([job.raw()]),
        };
        if unsafe { InitializeProcThreadAttributeList(value.raw(), 2, 0, &mut bytes) } == 0 {
            // An uninitialized list must not be passed to Delete.
            return Err(io::Error::last_os_error());
        }
        value.initialized = true;
        if unsafe {
            UpdateProcThreadAttribute(
                value.raw(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                console.handle as *const c_void,
                size_of::<Console>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // Keep the referenced job-handle array live through CreateProcessW and
        // attribute-list deletion. The OS assigns this exact held Job at birth.
        let jobs = value.jobs.as_ptr().cast();
        if unsafe {
            UpdateProcThreadAttribute(
                value.raw(),
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                jobs,
                size_of::<Handle>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(value)
    }
    fn raw(&mut self) -> windows_sys::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                windows_sys::Win32::System::Threading::DeleteProcThreadAttributeList(self.raw())
            };
        }
    }
}

#[cfg(test)]
static FIXTURE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

static NATIVE_SLOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static QUARANTINE: std::sync::Mutex<Vec<ProcessState>> = std::sync::Mutex::new(Vec::new());

struct NativeSlot;
impl NativeSlot {
    fn acquire() -> io::Result<Self> {
        use std::sync::atomic::Ordering;
        NATIVE_SLOT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| io::Error::other("terminal process owner busy or quarantined"))?;
        Ok(Self)
    }
}
impl Drop for NativeSlot {
    fn drop(&mut self) {
        NATIVE_SLOT.store(false, std::sync::atomic::Ordering::Release);
    }
}

struct ProcessState {
    process: std::os::windows::io::OwnedHandle,
    thread: std::os::windows::io::OwnedHandle,
    job: super::OwnedJob,
    assigned: bool,
    finished: bool,
    _slot: NativeSlot,
    #[cfg(test)]
    fail_unassigned_termination: bool,
}
impl ProcessState {
    fn stop(&mut self) -> io::Result<()> {
        use windows_sys::Win32::System::Threading::*;
        if self.finished {
            return Ok(());
        }
        self.job.terminate()?;
        if !self.assigned {
            // A positively exited original unassigned process needs no further
            // termination. A failed termination never releases its handles.
            let observed = unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) };
            #[cfg(test)]
            if observed != 0 && self.fail_unassigned_termination {
                return Err(io::Error::other("controlled original termination refusal"));
            }
            if observed != 0 && unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), u32::MAX) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.job.wait_empty()?;
        self.finished = true;
        Ok(())
    }
}

/// Original child objects and the same Job used by ordinary managed processes.
/// Dormant until the custodian's terminal ownership protocol is composed.
pub(crate) struct NativeProcess {
    state: Option<ProcessState>,
}

impl NativeProcess {
    pub(crate) fn spawn(
        spec: &lasso_process::LaunchSpec,
        console: &PseudoConsole,
    ) -> io::Result<Self> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::*;
        spec.validate()?;
        let program = wide(spec.program.as_os_str())?;
        let cwd = wide(spec.cwd.as_os_str())?;
        let mut command = PrivateWide(Vec::new());
        quote(spec.program.as_os_str(), &mut command.0)?;
        for argument in &spec.args {
            command.0.push(b' ' as u16);
            quote(std::ffi::OsStr::new(argument), &mut command.0)?;
            if command.0.len() >= 32767 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "oversized terminal command",
                ));
            }
        }
        command.0.push(0);
        if command.0.len() > 32767 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "oversized terminal command",
            ));
        }
        let environment = environment(&spec.env)?;
        let slot = NativeSlot::acquire()?;
        let job = super::OwnedJob::create()?;
        let mut attributes = Attributes::new(console, &job)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes.raw();
        let mut original = PROCESS_INFORMATION::default();
        if unsafe {
            CreateProcessW(
                program.as_ptr(),
                command.0.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                environment.0.as_ptr().cast(),
                cwd.as_ptr(),
                &startup.StartupInfo,
                &mut original,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut child = Self {
            state: Some(ProcessState {
                process: unsafe {
                    std::os::windows::io::OwnedHandle::from_raw_handle(original.hProcess)
                },
                thread: unsafe {
                    std::os::windows::io::OwnedHandle::from_raw_handle(original.hThread)
                },
                job,
                assigned: false,
                finished: false,
                _slot: slot,
                #[cfg(test)]
                fail_unassigned_termination: false,
            }),
        };
        let state = child.state.as_mut().unwrap();
        let mut member = 0;
        if unsafe {
            windows_sys::Win32::System::JobObjects::IsProcessInJob(
                state.process.as_raw_handle(),
                state.job.raw(),
                &mut member,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if member == 0 {
            return Err(io::Error::other("terminal process not in original Job"));
        }
        state.assigned = true;
        if unsafe { ResumeThread(state.thread.as_raw_handle()) } != 1 {
            return Err(io::Error::other("resume original terminal process failed"));
        }
        Ok(child)
    }

    pub(crate) fn running(&self) -> io::Result<bool> {
        let state = self.state.as_ref().unwrap();
        match unsafe {
            windows_sys::Win32::System::Threading::WaitForSingleObject(
                state.process.as_raw_handle(),
                0,
            )
        } {
            0 => Ok(false),
            258 => Ok(true),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub(crate) fn stop(&mut self) -> io::Result<()> {
        self.state.as_mut().unwrap().stop()
    }

    /// Only retained original objects can be retried. No PID or external handle
    /// can enter this roster; the admission slot remains held until cleanup.
    pub(crate) fn retry_quarantined() -> io::Result<()> {
        let mut retained = QUARANTINE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(state) = retained.first_mut() {
            state.stop()?;
        }
        retained.clear();
        Ok(())
    }
}
impl Drop for NativeProcess {
    fn drop(&mut self) {
        if let Some(mut state) = self.state.take() {
            if state.stop().is_err() {
                // At most one state can exist: its NativeSlot stays owned here.
                // Keep process, thread and Job handles through unconfirmed cleanup.
                QUARANTINE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(state);
            }
        }
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;
    use std::{collections::BTreeMap, ffi::OsStr};

    #[test]
    fn argv_quoting_preserves_empty_quotes_and_trailing_backslashes() -> io::Result<()> {
        for (input, expected) in [
            ("", "\"\""),
            ("two words", "\"two words\""),
            ("a\"b", "\"a\\\"b\""),
            ("a\\", "\"a\\\\\""),
        ] {
            let mut output = Vec::new();
            quote(OsStr::new(input), &mut output)?;
            assert_eq!(String::from_utf16(&output).unwrap(), expected);
        }
        assert!(quote(OsStr::new("a\0b"), &mut Vec::new()).is_err());
        Ok(())
    }

    #[test]
    fn environment_is_explicit_sorted_and_rejects_windows_key_aliases() -> io::Result<()> {
        assert_eq!(environment(&BTreeMap::new())?.0, [0, 0]);
        let values = BTreeMap::from([("z".into(), "last".into()), ("A".into(), "first".into())]);
        assert_eq!(
            String::from_utf16(&environment(&values)?.0).unwrap(),
            "A=first\0z=last\0\0"
        );
        for values in [
            BTreeMap::from([("PATH".into(), "a".into()), ("path".into(), "b".into())]),
            BTreeMap::from([("".into(), "a".into())]),
            BTreeMap::from([("A=B".into(), "a".into())]),
            BTreeMap::from([("A".into(), "a\0b".into())]),
        ] {
            assert!(environment(&values).is_err());
        }
        Ok(())
    }
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::*;

    // A real original process stays suspended throughout this generated control.
    // It never executes the test runner or inherits the parent's handles/env.
    fn suspended_original(fail_termination: bool) -> io::Result<NativeProcess> {
        let slot = NativeSlot::acquire()?;
        let job = super::super::OwnedJob::create()?;
        let executable = std::env::current_exe()?;
        let program = wide(executable.as_os_str())?;
        let mut command = PrivateWide(Vec::new());
        quote(executable.as_os_str(), &mut command.0)?;
        command.0.push(0);
        let empty_environment = [0_u16, 0];
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut original = PROCESS_INFORMATION::default();
        if unsafe {
            CreateProcessW(
                program.as_ptr(),
                command.0.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                empty_environment.as_ptr().cast(),
                std::ptr::null(),
                &startup,
                &mut original,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(NativeProcess {
            state: Some(ProcessState {
                process: unsafe { OwnedHandle::from_raw_handle(original.hProcess) },
                thread: unsafe { OwnedHandle::from_raw_handle(original.hThread) },
                job,
                assigned: false, // controlled assignment refusal: no resume occurs
                finished: false,
                _slot: slot,
                fail_unassigned_termination: fail_termination,
            }),
        })
    }

    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            for retained in QUARANTINE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter_mut()
            {
                retained.fail_unassigned_termination = false;
            }
            let _ = NativeProcess::retry_quarantined();
        }
    }

    #[test]
    fn refused_assignment_retains_unknown_cleanup_and_accepts_only_positive_original_exit(
    ) -> io::Result<()> {
        let _fixture = FIXTURE_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _cleanup = Cleanup;
        // Ordinary refusal cleanup proves original exit, with no quarantine.
        let child = suspended_original(false)?;
        let original = child.state.as_ref().unwrap().process.try_clone()?;
        drop(child);
        assert_eq!(
            unsafe { WaitForSingleObject(original.as_raw_handle(), 0) },
            0
        );
        assert!(QUARANTINE.lock().unwrap().is_empty());

        // Controlled termination failure retains both original handles and the
        // admission slot. No PID is used to retry or recover this child.
        let child = suspended_original(true)?;
        let original = child.state.as_ref().unwrap().process.try_clone()?;
        drop(child);
        assert_eq!(
            unsafe { WaitForSingleObject(original.as_raw_handle(), 0) },
            258
        );
        assert!(NativeSlot::acquire().is_err());
        assert!(NativeProcess::retry_quarantined().is_err());
        {
            let mut retained = QUARANTINE.lock().unwrap();
            assert_eq!(retained.len(), 1);
            assert!(!retained[0].assigned);
            retained[0].fail_unassigned_termination = false;
        }
        NativeProcess::retry_quarantined()?;
        assert_eq!(
            unsafe { WaitForSingleObject(original.as_raw_handle(), 0) },
            0
        );
        assert!(QUARANTINE.lock().unwrap().is_empty());

        // A separately observed positive exit needs no termination attempt,
        // even when the controlled termination fault remains enabled.
        let child = suspended_original(true)?;
        let state = child.state.as_ref().unwrap();
        assert_ne!(
            unsafe { TerminateProcess(state.process.as_raw_handle(), 1) },
            0
        );
        assert_eq!(
            unsafe { WaitForSingleObject(state.process.as_raw_handle(), 5000) },
            0
        );
        drop(child);
        assert!(QUARANTINE.lock().unwrap().is_empty());
        let slot = NativeSlot::acquire()?;
        drop(slot);
        Ok(())
    }
}
