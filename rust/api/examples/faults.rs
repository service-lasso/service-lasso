//! Disposable private protocol peer for the fault-isolation integration proof.
use lasso_api::{Effect, Query};
use lasso_process::{read_frame, write_frame};
fn main() -> anyhow::Result<()> {
    let epoch = std::env::args().nth(1).unwrap().parse::<u64>()?;
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    write_frame(
        &mut output,
        &serde_json::json!({"protocol":1,"epoch":epoch,"pid":std::process::id()}),
    )?;
    while let Ok(frame) = read_frame(&mut input) {
        let q: Query = serde_json::from_slice(&frame)?;
        let mut answer = q.decide()?;
        // Only the disposable acceptance copy is named held-health-worker. The
        // controller owns its private directory and arms exactly one reply.
        if q.target == "/api/health" {
            let exe = std::env::current_exe()?;
            let arm = exe.with_file_name("health.armed");
            if exe.file_name() == Some(std::ffi::OsStr::new("held-health-worker")) && arm.is_file()
            {
                std::fs::File::create_new(exe.with_file_name("health.waiting"))?;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
                while arm.try_exists()? {
                    anyhow::ensure!(std::time::Instant::now() < deadline, "fixture not released");
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
        match q.target.as_str() {
            "/api/health?fault=disconnect" if epoch == 1 => std::process::exit(9),
            "/api/services/demo/restart" if epoch == 2 => std::process::exit(9),
            "/api/health?fault=oversized" => {
                answer.result["padding"] = serde_json::json!("a".repeat(lasso_process::MAX_FRAME));
                lasso_api::wire::write_frame(&mut output, &answer)?;
                continue;
            }
            "/api/health?fault=epoch" => answer.epoch += 1,
            "/api/health?fault=revision" => answer.revision += 1,
            "/api/health?fault=identity" => answer.request_id.clear(),
            "/api/health?fault=effect" => {
                answer.effect = Some(Effect {
                    service_id: "demo".into(),
                    action: "stop".into(),
                })
            }
            "/api/health?fault=timeout" => std::thread::sleep(std::time::Duration::from_secs(20)),
            _ => (),
        }
        write_frame(&mut output, &answer)?;
    }
    Ok(())
}
