//! Dormant ConPTY API boundary. Process creation and Job authority stay separate.
#![cfg(windows)]

use std::{ffi::c_void, io, mem};

type Handle = *mut c_void;
type Console = isize;

#[repr(C)]
#[derive(Clone, Copy)]
struct Coord {
    x: i16,
    y: i16,
}

type Create = unsafe extern "system" fn(Coord, Handle, Handle, u32, *mut Console) -> i32;
type Resize = unsafe extern "system" fn(Console, Coord) -> i32;
type Close = unsafe extern "system" fn(Console);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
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
    /// Input/output must remain valid synchronous handles through creation.
    pub(crate) unsafe fn create(
        input: Handle,
        output: Handle,
        rows: u16,
        columns: u16,
    ) -> io::Result<Self> {
        let size = geometry(rows, columns)?;
        if input.is_null() || output.is_null() || input as isize == -1 || output as isize == -1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid terminal pipe",
            ));
        }
        let api = Api::load()?;
        let mut handle = 0;
        // No inherited cursor mode: creation cannot depend on an unanswered
        // terminal cursor-position request. The caller owns both pipe handles.
        checked_result(unsafe { (api.create)(size, input, output, 0, &mut handle) })?;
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
        assert!(unsafe {
            PseudoConsole::create(std::ptr::null_mut(), std::ptr::null_mut(), 24, 80)
        }
        .is_err());
    }
}
