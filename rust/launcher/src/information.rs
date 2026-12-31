use std::process::ExitCode;
include!(concat!(env!("OUT_DIR"), "/identity.rs"));
pub fn run(args: &[String]) -> Option<ExitCode> {
    if args.len() != 1 {
        return None;
    }
    match args[0].as_str() {
        "--version" | "-v" | "version" => {
            println!("{VERSION}");
            Some(ExitCode::SUCCESS)
        }
        "--help" | "-h" | "help" => {
            println!(
                "Service Lasso native launcher {VERSION}\n\nUsage:\n  service-lasso serve [--noautostart] [--auto-approve] [--port NUMBER] [--port-policy POLICY]\n  service-lasso start|restart [--auto-approve] [--port NUMBER] [--port-policy POLICY] [--json]\n  service-lasso stop [--json]\n  service-lasso instance [--generation ID] [--json]\n  service-lasso init-fresh-operator-cache\n  service-lasso cli [client arguments]\n  service-lasso tui [client arguments]\n  service-lasso --version\n\nClients require the verified checkout catalog and an explicit connection.\nFresh cache initialization requires an absent workspace under a private parent; select one with SERVICE_LASSO_WORKSPACE_ROOT.\nRuntime commands accept --services-root PATH and --workspace-root PATH.\nNative start preserves durable autostart; baseline bootstrap remains unqualified.\nThis staged candidate does not replace the installed default."
            );
            Some(ExitCode::SUCCESS)
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_is_build_bound_and_commands_are_closed() {
        assert!(!VERSION.is_empty());
        assert!(!HOST.is_empty());
        assert!(SOURCE.is_empty() || SOURCE.len() == 40);
        assert!(COMPONENT_DIGEST.is_empty() || COMPONENT_DIGEST.len() == 64);
        assert!(run(&[]).is_none());
        assert!(run(&["--version".into(), "extra".into()]).is_none());
        assert!(run(&["--unknown".into()]).is_none());
    }
}
