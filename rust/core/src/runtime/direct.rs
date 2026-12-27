use super::*;
use lasso_process::DirectStatus;

pub(super) fn enabled(service: &V) -> bool {
    service["stdin"] == json!({"enabled":true,"provider":"direct"})
        || service["stdin"] == json!({"enabled":true})
}

pub(super) fn validate(service: &V) -> Result<()> {
    if service.get("stdin").is_some() {
        ensure!(
            cfg!(target_os = "linux")
                && enabled(service)
                && service.get("terminal").is_none()
                && service["role"] != "provider",
            "unsupported direct stdin policy"
        );
    }
    Ok(())
}

impl Runtime {
    fn exchange_direct(&mut self, id: &str, input: Option<&str>) -> Result<DirectStatus> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "owner unavailable"
        );
        #[cfg(target_os = "linux")]
        if let Some(running) = self.live.get_mut(id)
            && let terminal::Process::Ordinary(service) = &mut running.process
        {
            return Ok(service.direct(input)?);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (id, input);
        Ok(DirectStatus::Unavailable)
    }

    pub fn stdin_capability(&mut self, id: &str) -> Result<V> {
        let service = self.inventory.services.get(id).context("unknown service")?;
        if !enabled(service) {
            return Ok(
                json!({"available":false,"reason":"The runtime has not advertised a safe stdin channel for this service.","policy":"unavailable"}),
            );
        }
        if matches!(
            self.exchange_direct(id, None)?,
            DirectStatus::Available | DirectStatus::Busy
        ) {
            Ok(json!({"available":true,"policy":"allowed","provider":"direct"}))
        } else {
            Ok(
                json!({"available":false,"reason":"No live stdin pipe is attached to this service.","policy":"denied","provider":"direct"}),
            )
        }
    }

    pub fn send_direct(
        &mut self,
        id: &str,
        input: &str,
        revision: u64,
        key: &str,
    ) -> Result<Option<String>> {
        ensure!(
            self.revision == revision
                && lasso_process::valid_direct_input(input)
                && key.len() == 32
                && key.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid stdin request"
        );
        self.audit_ready()?;
        self.broker_effect_allowed()?;
        let allowed = enabled(self.inventory.services.get(id).context("unknown service")?);
        let result = if allowed {
            self.exchange_direct(id, Some(input))?
        } else {
            DirectStatus::Unavailable
        };
        let (accepted, metadata) = match result {
            DirectStatus::Accepted { bytes, appended } => (
                true,
                json!({"byteLength":bytes,"newlineAppended":appended,"policy":"allowed","provider":"direct"}),
            ),
            _ if allowed => (false, json!({"policy":"denied","provider":"direct"})),
            _ => (false, json!({"policy":"unavailable","provider":null})),
        };
        self.record_observation(id, "service.stdin.write", key, accepted, Some(metadata))?;
        Ok(accepted.then(|| format!("native-effect-{revision}")))
    }
}
