//! Canonical OS account metadata, never an environment-supplied identity.
use anyhow::{Result, anyhow, ensure};
use std::{
    sync::{OnceLock, mpsc},
    time::Duration,
};

static USERNAME: OnceLock<Option<String>> = OnceLock::new();

pub fn username() -> Result<&'static str> {
    let name = USERNAME.get_or_init(|| {
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("os-account-lookup".into())
            .spawn(move || {
                let _ = send.send(lookup());
            })
            .ok()?;
        receive.recv_timeout(Duration::from_secs(2)).ok()?.ok()
    });
    name.as_deref()
        .ok_or_else(|| anyhow!("OS account metadata unavailable"))
}

fn validate(name: String) -> Result<String> {
    ensure!(
        !name.is_empty()
            && name.encode_utf16().count() <= 256
            && !name.chars().any(char::is_control),
        "OS account metadata unavailable"
    );
    Ok(name)
}

#[cfg(unix)]
fn lookup() -> Result<String> {
    let mut size = 1024usize;
    while size <= 65536 {
        let mut buffer = vec![0u8; size];
        let mut account = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                account.as_mut_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut result,
            )
        };
        if status == libc::ERANGE {
            size *= 2;
            continue;
        }
        ensure!(
            status == 0 && !result.is_null(),
            "OS account metadata unavailable"
        );
        let account = unsafe { account.assume_init() };
        let offset = (account.pw_name as usize)
            .checked_sub(buffer.as_ptr() as usize)
            .filter(|offset| *offset < buffer.len())
            .ok_or_else(|| anyhow!("OS account metadata unavailable"))?;
        let bytes = &buffer[offset..];
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| anyhow!("OS account metadata unavailable"))?;
        let name = std::str::from_utf8(&bytes[..end])
            .map_err(|_| anyhow!("OS account metadata unavailable"))?;
        return validate(name.to_owned());
    }
    Err(anyhow!("OS account metadata unavailable"))
}

#[cfg(windows)]
fn lookup() -> Result<String> {
    use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;
    let mut buffer = [0u16; 257];
    let mut count = buffer.len() as u32;
    ensure!(
        unsafe { GetUserNameW(buffer.as_mut_ptr(), &mut count) } != 0 && (2..=257).contains(&count),
        "OS account metadata unavailable"
    );
    ensure!(
        buffer[count as usize - 1] == 0,
        "OS account metadata unavailable"
    );
    validate(
        String::from_utf16(&buffer[..count as usize - 1])
            .map_err(|_| anyhow!("OS account metadata unavailable"))?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_projection_comes_from_the_os_and_satisfies_admin_contract() {
        assert_eq!(username().unwrap(), lookup().unwrap());
        assert!(validate(String::new()).is_err());
        assert!(validate("injected\nidentity".into()).is_err());
        assert!(validate("a".repeat(257)).is_err());
    }
}
