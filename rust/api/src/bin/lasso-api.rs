use lasso_api::Query;
use lasso_api::wire::{self, read_frame, write_frame};
use std::io::Write;
fn main() -> anyhow::Result<()> {
    let guard = match (
        std::env::var_os("LASSO_PRIVATE_GUARD_ROOT"),
        std::env::var("LASSO_PRIVATE_GUARD_TOKEN"),
        std::env::var("LASSO_PRIVATE_GUARD_ID"),
    ) {
        (None, Err(std::env::VarError::NotPresent), Err(std::env::VarError::NotPresent)) => None,
        (Some(root), Ok(token), Ok(id)) => Some((
            lasso_state::acquire_worker_guard(std::path::Path::new(&root), &token, &id)?,
            id,
        )),
        _ => anyhow::bail!("incomplete private worker guard"),
    };
    let epoch = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("private API epoch required"))?
        .parse::<u64>()?;
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let extended = std::env::var(wire::NEGOTIATE).as_deref() == Ok("1");
    let mut ready = serde_json::json!({"protocol":1,"epoch":epoch,"pid":std::process::id()});
    if let Some((_, id)) = &guard {
        ready["guard"] = id.clone().into();
    }
    let limit = if extended {
        ready["maxFrame"] = wire::MAX.into();
        ready["auditReader"] = true.into();
        wire::MAX
    } else {
        lasso_process::MAX_FRAME
    };
    write_frame(&mut output, &ready)?;
    while let Ok(frame) = read_frame(&mut input, limit) {
        let q: Query = serde_json::from_slice(&frame)?;
        anyhow::ensure!(q.epoch == epoch, "stale API generation");
        let mut result = q.decide()?;
        let encoded = serde_json::to_vec(&result)?;
        if encoded.len() >= limit {
            result.status = 413;
            result.effect = None;
            result.result = serde_json::json!({"error":"projection_limit"});
            write_frame(&mut output, &result)?;
        } else {
            output.write_all(&encoded)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}
