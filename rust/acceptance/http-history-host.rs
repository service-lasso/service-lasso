//! Managed loopback service for generated HTTP history trials only.
use std::{
    env, fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    time::Duration,
};
fn main() {
    let mut args = env::args().skip(1);
    let port = args.next().unwrap().parse::<u16>().unwrap();
    let root = PathBuf::from(args.next().unwrap());
    assert!(root.is_absolute() && root.join("generated-http-history").is_file());
    let server = TcpListener::bind(("127.0.0.1", port)).unwrap();
    for (n, socket) in server.incoming().enumerate() {
        let mut socket = socket.unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut buf = [0; 2048];
        let Ok(size) = socket.read(&mut buf) else {
            continue;
        };
        if size == 0 {
            continue;
        }
        fs::write(root.join("count"), (n + 1).to_string()).unwrap();
        std::thread::sleep(Duration::from_millis(12));
        let code = if root.join("fail").exists() { 503 } else { 200 };
        let _ = write!(
            socket,
            "HTTP/1.1 {code} Result\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        );
    }
}
