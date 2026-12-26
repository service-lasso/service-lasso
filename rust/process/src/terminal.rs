//! Private terminal ownership. Ordinary status never contains terminal bytes.
use super::{failure, LaunchSpec, OwnedService, Request};
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

mod source;
pub use source::SourceBinding;

pub struct OwnedTerminal(OwnedService);
pub struct Screen {
    pub bytes: Vec<u8>,
    pub dropped: u64,
    pub running: bool,
}
pub struct V2Screen {
    pub bytes: Vec<u8>,
    pub dropped: u64,
    pub running: bool,
    pub rows: u16,
    pub cols: u16,
    pub age: Duration,
    pub idle: Duration,
}
pub fn dimensions(rows: u16, cols: u16) -> io::Result<()> {
    if !(1..=1000).contains(&rows) || !(1..=1000).contains(&cols) {
        return Err(failure("invalid terminal dimensions"));
    }
    Ok(())
}
pub fn validate_input(bytes: &[u8]) -> io::Result<()> {
    if !(1..=4096).contains(&bytes.len()) {
        return Err(failure("invalid terminal input length"));
    }
    Ok(())
}
impl OwnedTerminal {
    pub fn start(custodian: &Path, spec: LaunchSpec, rows: u16, cols: u16) -> io::Result<Self> {
        dimensions(rows, cols)?;
        if spec.health.is_some() || !spec.ports.is_empty() {
            return Err(failure("terminal requires process-only readiness"));
        }
        let deadline = Instant::now() + Duration::from_millis(spec.startup_timeout_ms);
        let request = Request::LaunchTerminal(Box::new(spec.clone()), rows, cols);
        let mut service = OwnedService::launch_request(custodian, &spec, deadline, request)?;
        if !service.request_before(Request::Status, deadline)?.running {
            return Err(failure("terminal exited before readiness"));
        }
        Ok(Self(service))
    }
    /// Ordinary status excludes the private screen stream.
    pub fn status(&mut self) -> io::Result<super::Snapshot> {
        self.0.status()
    }
    pub fn read(&mut self) -> io::Result<Screen> {
        let snapshot = self.0.request(Request::Screen)?;
        Ok(Screen {
            bytes: snapshot.stdout,
            dropped: snapshot.stdout_dropped,
            running: snapshot.running,
        })
    }
    /// One explicitly authorized operator-v2 frame. Other interfaces retain 4096.
    pub fn input_v2(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !(1..=48_000).contains(&bytes.len()) {
            return Err(failure("invalid terminal v2 input length"));
        }
        self.0
            .request_before(
                Request::InputV2(bytes.to_vec()),
                Instant::now() + Duration::from_secs(1),
            )
            .map(drop)
    }
    pub fn read_v2(&mut self) -> io::Result<V2Screen> {
        let snapshot = self
            .0
            .request_before(Request::Screen, Instant::now() + Duration::from_millis(400))?;
        let status = snapshot
            .terminal
            .ok_or_else(|| failure("terminal v2 metadata unavailable"))?;
        dimensions(status.rows, status.cols)?;
        if status.idle_ms > status.age_ms {
            return Err(failure("contradictory terminal timing"));
        }
        Ok(V2Screen {
            bytes: snapshot.stdout,
            dropped: snapshot.stdout_dropped,
            running: snapshot.running,
            rows: status.rows,
            cols: status.cols,
            age: Duration::from_millis(status.age_ms),
            idle: Duration::from_millis(status.idle_ms),
        })
    }
    pub fn resize_v2(&mut self, rows: u16, cols: u16) -> io::Result<()> {
        dimensions(rows, cols)?;
        self.0
            .request_before(
                Request::Resize(rows, cols),
                Instant::now() + Duration::from_millis(400),
            )
            .map(drop)
    }
    pub fn resize(&mut self, rows: u16, cols: u16) -> io::Result<()> {
        dimensions(rows, cols)?;
        self.0.request(Request::Resize(rows, cols)).map(drop)
    }
    pub fn input(&mut self, bytes: &[u8]) -> io::Result<()> {
        validate_input(bytes)?;
        self.0.request(Request::Input(bytes.to_vec())).map(drop)
    }
    pub fn stop_snapshot(&mut self) -> io::Result<crate::Snapshot> {
        self.0.stop_snapshot()
    }
    pub fn stop(&mut self) -> io::Result<()> {
        self.0.stop()
    }
}

#[cfg(test)]
mod timing_codec_tests {
    #[test]
    fn optional_private_metadata_preserves_ordinary_snapshot_bytes() {
        let value = crate::Snapshot {
            direct: None,
            output: None,
            terminal: None,
            pid: 7,
            running: true,
            exit_code: None,
            stdout: vec![],
            stderr: vec![],
            stdout_dropped: 0,
            stderr_dropped: 0,
        };
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            r#"{"pid":7,"running":true,"exit_code":null,"stdout":[],"stderr":[],"stdout_dropped":0,"stderr_dropped":0}"#
        );
        let decoded: crate::Snapshot =
            serde_json::from_str(&serde_json::to_string(&value).unwrap()).unwrap();
        assert!(decoded.terminal.is_none());
    }
}
