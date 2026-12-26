//! Synthetic selector oracle. Prints only the selected transport class.
use lasso_broker::{Ipc, Options, resolve};
fn main() {
    let mut args = std::env::args().skip(1);
    let pipe = args.next().unwrap();
    let socket = args.next().unwrap();
    let operator = args.next().unwrap();
    let target = resolve(Options {
        pipe: Some(&pipe),
        socket: Some(&socket),
        operator: match operator.as_str() {
            "windows-named-pipe" => Some(Ipc::Pipe(r"\\.\pipe\fixture")),
            "unix-socket" => Some(Ipc::Unix("/fixture.sock")),
            _ => Some(Ipc::Loopback),
        },
        manifest_port: Some(45678),
        ..Default::default()
    })
    .unwrap();
    println!("{}", serde_json::to_string(&target.kind()).unwrap());
}
