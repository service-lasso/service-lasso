use lasso_process::{valid_direct_input, DirectStatus as Status};
use std::{io::Write, os::fd::AsRawFd, process::ChildStdin};

pub fn exchange(channel: &mut Option<ChildStdin>, input: Option<String>) -> Status {
    let Some(pipe) = channel.as_mut() else {
        return Status::Unavailable;
    };
    let fd = pipe.as_raw_fd();
    let mut event = libc::pollfd {
        fd,
        events: libc::POLLOUT,
        revents: 0,
    };
    // The pipe is owned here and the service only receives its read end.
    if unsafe { libc::poll(&mut event, 1, 0) } < 0
        || event.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
    {
        *channel = None;
        return Status::Unavailable;
    }
    if event.revents & libc::POLLOUT == 0 {
        return Status::Busy;
    }
    let Some(mut line) = input else {
        return Status::Available;
    };
    if !valid_direct_input(&line) {
        return Status::Unavailable;
    }
    let appended = !line.ends_with('\n');
    if appended {
        line.push('\n');
    }
    // A single writer and nonblocking mode keep stop/status responsive.
    // Above PIPE_BUF, require an empty pipe large enough for the entire frame.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Status::Unavailable;
    }
    if line.len() > libc::PIPE_BUF {
        let mut queued: libc::c_int = 0;
        if unsafe { libc::ioctl(fd, libc::FIONREAD, &mut queued) } != 0
            || queued != 0
            || unsafe { libc::fcntl(fd, libc::F_GETPIPE_SZ) } < line.len() as i32
        {
            return Status::Busy;
        }
    }
    match pipe.write(line.as_bytes()) {
        Ok(bytes) if bytes == line.len() => Status::Accepted { bytes, appended },
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Status::Busy,
        _ => {
            *channel = None;
            Status::Unavailable
        }
    }
}
