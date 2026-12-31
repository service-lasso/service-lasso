//! Public metadata only. Availability never grants mutation authority.
use crate::Role;
use serde_json::{Value as V, json};

pub fn security(role: Role) -> V {
    let authenticated = matches!(role, Role::Admin | Role::Observer);
    let actor = match role {
        Role::Admin => {
            json!({"authenticated":true,"kind":"local-token","actorId":"local-admin-token","roles":["owner"],"permissions":["*"]})
        }
        Role::Observer => {
            json!({"authenticated":true,"kind":"local-token","actorId":"local-observer-token","roles":["observer"],"permissions":["workspace:read"]})
        }
        _ => json!({"authenticated":false,"kind":null,"actorId":null,"roles":[],"permissions":[]}),
    };
    json!({"auth":{
        "contractVersion":"service-lasso.auth-status.v1",
        "request":{"clientAddress":"127.0.0.1","local":true},
        "policy":{"bindHost":"127.0.0.1","remoteAuthRequired":true,"trustProxyHeaders":false,"zitadelEnabled":false,"localTokenConfigured":true,"localOperatorConfigured":false,"forceSso":false,"firstRunPending":false,"credentialsAcknowledged":true,"identityProviders":[]},
        "actor":actor,"mode":if authenticated {"local-token"} else {"blocked"},
        "blockers":if authenticated {json!([])} else {json!(["authentication_required"])}
    }})
}

// Ordered public bootstrap contract. Membership does not imply installation.
const DEFAULT_SERVICE_IDS: [&str; 12] = [
    "@archive",
    "@java",
    "@localcert",
    "@nginx",
    "@traefik",
    "@node",
    "@python",
    "@secretsbroker",
    "echo-service",
    "@serviceadmin",
    "@tui",
    "@cli",
];

pub fn capabilities(services: &[V]) -> V {
    let mut roles: Vec<_> = services
        .iter()
        .map(|s| {
            let member = s["id"]
                .as_str()
                .is_some_and(|id| DEFAULT_SERVICE_IDS.contains(&id));
            json!({
                "id": s["id"],
                "role": if s["role"] == "provider" { "provider" } else { "service" },
                "enabled": s["enabled"] != false,
                "defaultBaseline": member
            })
        })
        .collect();
    roles.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let group = |id, label, methods: V, prefix, mutating| json!({"id":id,"label":label,"methods":methods,"pathPrefix":prefix,"mutating":mutating});
    json!({"capabilities":{
        "runtime":{"version":env!("SERVICE_LASSO_BUILD_VERSION")},
        "api":{"contractVersion":"service-lasso.runtime-capabilities.v1","endpointGroups":[
            group("health","Health",json!(["GET"]),"/api/health",false),
            group("runtime","Runtime",json!(["GET","POST"]),"/api/runtime",true),
            group("services","Services",json!(["GET","POST"]),"/api/services",true),
            group("dashboard","Dashboard adapter",json!(["GET"]),"/api/dashboard",false),
            group("dependencies","Dependency graph",json!(["GET"]),"/api/dependencies",false),
            group("operator-v2","Operator v2",json!(["GET","POST"]),"/api/operator/v2",true),
            group("operator-mcp","Operator MCP",json!(["POST"]),"/api/mcp",true)
        ]},
        "features":{"serviceDiscovery":true,"lifecycleActions":true,"runtimeOrchestration":false,"dashboardAdapter":true,"serviceMetadata":false,"updates":false,"recovery":false,"setupSteps":false,"dependencyGraph":true,"operatorVariables":false,"operatorNetwork":false,"operatorMetrics":false,"operatorTelemetry":false,"operatorLogShipping":false,"operatorLogs":true,"operatorMcp":true,"serviceFiles":false,"providerConnections":false,"workflowFacade":false,"localRouteGeneration":false,"lanBinding":false,"autostart":false,"monitor":true,"updateScheduler":false},
        "baseline":{"defaultServiceIds":DEFAULT_SERVICE_IDS,"discoveredServiceCount":services.len(),"serviceRoles":roles},
        "compatibility":{"serviceAdmin":{"minimumApiContractVersion":"service-lasso.runtime-capabilities.v1","runtimeApiBaseUrlRequired":true,"supportsDashboardAdapter":true,"supportsSafeSecretMetadataOnly":true,"preferredEndpointGroups":["dashboard","services","operator-v2"],"notes":["Native token-mode discovery; unsupported feature flags remain false.","Provider login and Broker first-run provisioning are unavailable."]}}
    }})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_projects_public_fields_and_distinct_roles() {
        let private = "fixture-private-value";
        let result = capabilities(&[
            json!({"id":"demo","role":"provider","enabled":false,"env":{"SECRET":private},"executable":private}),
        ]);
        assert!(!result.to_string().contains(private));
        assert_eq!(
            result["capabilities"]["baseline"]["serviceRoles"][0],
            json!({"id":"demo","role":"provider","enabled":false,"defaultBaseline":false})
        );
        assert_eq!(
            security(Role::Admin)["auth"]["actor"]["permissions"],
            json!(["*"])
        );
        assert_eq!(
            security(Role::Observer)["auth"]["actor"]["permissions"],
            json!(["workspace:read"])
        );
        for role in [Role::Anonymous, Role::McpReader, Role::AuditReader] {
            assert_eq!(security(role)["auth"]["actor"]["authenticated"], false);
            assert_eq!(security(role)["auth"]["actor"]["permissions"], json!([]));
        }
    }
}
