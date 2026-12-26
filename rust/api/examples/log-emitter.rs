//! Disposable child for the Linux gateway compatibility test.
use std::io::{self, Write};
fn main() {
    let value = std::env::var("PRIVATE_VALUE").expect("synthetic fixture value");
    println!("Bearer\t{value}==");
    eprintln!("bEaReR {value}==");
    io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}
