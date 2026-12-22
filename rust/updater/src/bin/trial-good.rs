//! Disposable updater acceptance fixture, never selected by an installation.
fn main() {
    println!("ready");
    let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8; 1]);
}
