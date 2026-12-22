use lasso_api::Query;
use lasso_process::{read_frame, write_frame};
fn main() -> anyhow::Result<()> {
    let epoch = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("private API epoch required"))?
        .parse::<u64>()?;
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    write_frame(
        &mut output,
        &serde_json::json!({"protocol":1,"epoch":epoch,"pid":std::process::id()}),
    )?;
    while let Ok(frame) = read_frame(&mut input) {
        let q: Query = serde_json::from_slice(&frame)?;
        anyhow::ensure!(q.epoch == epoch, "stale API generation");
        write_frame(&mut output, &q.decide()?)?;
    }
    Ok(())
}
