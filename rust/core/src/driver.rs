//! Local operator transport. The owner retains sole access to inherited pipes.
use crate::runtime::{Request, Runtime};
use anyhow::Result;
use lasso_process::{read_frame, write_frame};
use serde_json::json;
use std::{
    io,
    sync::mpsc::{RecvTimeoutError, sync_channel},
    thread,
    time::{Duration, Instant},
};
pub fn serve(mut runtime: Runtime) -> Result<()> {
    let (tx, rx) = sync_channel(1);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(frame) = read_frame(&mut input) {
            if tx.send(frame).is_err() {
                break;
            }
        }
    });
    let mut out = io::stdout().lock();
    write_frame(
        &mut out,
        &json!({"ok":true,"generation":runtime.revision()}),
    )?;
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            runtime.tick()?;
            next = Instant::now() + Duration::from_millis(250)
        }
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return runtime.shutdown(),
            Ok(frame) => {
                let outcome = serde_json::from_slice::<Request>(&frame)
                    .map_err(anyhow::Error::from)
                    .and_then(|r| runtime.dispatch(r));
                let response = match outcome {
                    Ok(result) => {
                        json!({"ok":true,"generation":runtime.revision(),"result":result})
                    }
                    Err(e) => {
                        json!({"ok":false,"generation":runtime.revision(),"error":e.to_string()})
                    }
                };
                write_frame(&mut out, &response)?;
            }
        }
    }
}
