//! Disposable candidate that passes one real private health challenge before exiting.
use lasso_api::Query;
use lasso_process::{read_frame, write_frame};
fn main() -> anyhow::Result<()> {
    let epoch = std::env::args().nth(1).unwrap().parse::<u64>()?;
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    write_frame(
        &mut output,
        &serde_json::json!({"protocol":1,"epoch":epoch,"pid":std::process::id()}),
    )?;
    let q: Query = serde_json::from_slice(&read_frame(&mut input)?)?;
    write_frame(&mut output, &q.decide()?)?;
    std::thread::sleep(std::time::Duration::from_millis(80));
    std::process::exit(7);
}
