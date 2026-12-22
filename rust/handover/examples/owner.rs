//! Test peer. It cannot select a workspace or run a process.
use std::io::{self, Read};
fn main() -> anyhow::Result<()> {
    let mut fixture = lasso_handover::Rehearsal::create()?;
    println!("{}", fixture.path().display());
    let mut cmd = [0; 1];
    while io::stdin().read_exact(&mut cmd).is_ok() {
        let outcome = match cmd[0] {
            b'a' => fixture.acquire(),
            b'r' => fixture.release(),
            b'c' => fixture.check(),
            _ => anyhow::bail!("unexpected command"),
        };
        println!("{}", if outcome.is_ok() { "ok" } else { "refused" });
    }
    Ok(())
}
