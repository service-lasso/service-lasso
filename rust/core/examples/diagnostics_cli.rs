//! Generated Linux invocation proof only, never installed or live observations.
#[cfg(target_os = "linux")]
use std::io::Read;
use std::io::Write;

fn fail(code: u8) -> u8 {
    let _ = std::io::stderr().write_all(b"diagnostics preview unavailable\n");
    code
}

#[cfg(target_os = "linux")]
fn run() -> u8 {
    use lasso_native::{
        diagnostics_cli::{Binding, Command, MAX_OUTPUT, bounded},
        diagnostics_preview::Metadata,
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame {
        binding: Binding,
        #[serde(deserialize_with = "metadata")]
        metadata: Option<Metadata>,
    }
    fn metadata<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Metadata>, D::Error> {
        serde::Deserialize::deserialize(d)
    }
    let mut args = Vec::new();
    for raw in std::env::args_os().skip(1).take(65) {
        let Ok(value) = raw.into_string() else {
            return fail(2);
        };
        args.push(value);
    }
    if !bounded(&args) {
        return fail(2);
    }
    let Ok(command) = Command::parse(&args) else {
        return fail(1);
    };
    let mut input = Vec::new();
    if std::io::stdin()
        .take(MAX_OUTPUT as u64 + 1)
        .read_to_end(&mut input)
        .is_err()
        || input.len() > MAX_OUTPUT
    {
        return fail(2);
    }
    let Ok(frame) = serde_json::from_slice::<Frame>(&input) else {
        return fail(2);
    };
    let Some(metadata) = frame.metadata else {
        return fail(2);
    };
    let Ok(stdout) = command.render(metadata, frame.binding) else {
        return fail(2);
    };
    let mut output = std::io::stdout().lock();
    if output
        .write_all(stdout.as_bytes())
        .and_then(|()| output.flush())
        .is_err()
    {
        return fail(2);
    }
    0
}

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    let code = run();
    #[cfg(not(target_os = "linux"))]
    let code = fail(2);
    std::process::ExitCode::from(code)
}
