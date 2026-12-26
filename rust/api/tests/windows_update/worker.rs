//! Test-only worker, self-terminating from a marker in its disposable version directory.
use lasso_api::Query;
use lasso_process::{read_frame, write_frame};
fn main() -> anyhow::Result<()> {
    let epoch: u64 = std::env::args().nth(1).unwrap().parse()?;
    let marker = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("exit-update-fixture");
    // A recovered copy still announces readiness so its real exit is accounted
    // once per authorized epoch, rather than simulating a spawn failure.
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    write_frame(
        &mut output,
        &serde_json::json!({"protocol":1,"epoch":epoch,"pid":std::process::id()}),
    )?;
    std::thread::spawn(move || {
        loop {
            if marker.is_file() {
                std::thread::sleep(std::time::Duration::from_millis(250));
                std::process::exit(7);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    loop {
        let q: Query = serde_json::from_slice(&read_frame(&mut input)?)?;
        write_frame(&mut output, &q.decide()?)?;
    }
}
