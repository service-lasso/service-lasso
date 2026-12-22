//! A trial that passes readiness and then dies.
fn main() {
    println!("ready");
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::process::exit(7);
}
