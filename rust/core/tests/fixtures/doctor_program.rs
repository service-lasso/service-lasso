use std::{
    fs::OpenOptions,
    io::Write,
    net::TcpListener,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
fn main() {
    let mode = std::env::args().nth(1).unwrap();
    if mode == "leaf" {
        let listener = TcpListener::bind(std::env::var("DOCTOR_TEST_ADDRESS").unwrap()).unwrap();
        for connection in listener.incoming() {
            drop(connection.unwrap());
        }
        return;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open("invocations")
        .unwrap()
        .write_all(b"effect\n")
        .unwrap();
    println!("PRIVATE doctor command output");
    eprintln!("PRIVATE doctor diagnostic");
    match mode.as_str() {
        "success" => (),
        "failure" => std::process::exit(7),
        "tree" => {
            let _child = Command::new(std::env::current_exe().unwrap())
                .arg("leaf")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            loop {
                thread::sleep(Duration::from_millis(10));
            }
        }
        "controlled" => loop {
            if std::path::Path::new("crash").exists() { std::process::exit(7); }
            thread::sleep(Duration::from_millis(10));
        },
        "sleep" => loop {
            thread::sleep(Duration::from_millis(10));
        },
        _ => panic!("unknown generated fixture mode"),
    }
}
