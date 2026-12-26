//! Closed public security metadata. No request data establishes policy authority.
use lasso_api::{Role, discovery};
use serde_json::{Value, json};
use std::sync::LazyLock;

/// The owner may select this only after actual pre-provisioned token admission.
/// Onboarding and other identity modes have no implied acknowledgment.
pub enum Source {
    PreProvisionedToken(Role),
    Unavailable,
}
const CATALOG_JSON: &str = r#"[
  {
    "kind": "group",
    "rowId": "group-owner",
    "groupId": "owner",
    "label": "Owner",
    "permissions": [
      "*"
    ],
    "requiredForRecovery": true
  },
  {
    "kind": "group",
    "rowId": "group-security-admin",
    "groupId": "security-admin",
    "label": "Security Admin",
    "permissions": [
      "workspace:read",
      "security:manage",
      "audit:read"
    ],
    "requiredForRecovery": true
  },
  {
    "kind": "group",
    "rowId": "group-service-admin",
    "groupId": "service-admin",
    "label": "Service Admin",
    "permissions": [
      "workspace:read",
      "service:install",
      "service:configure",
      "service:start",
      "service:stop",
      "service:restart",
      "service:reload",
      "service:update",
      "service:diagnose",
      "runtime:shutdown"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-operator",
    "groupId": "operator",
    "label": "Operator",
    "permissions": [
      "workspace:read",
      "service:start",
      "service:stop",
      "service:restart",
      "service:reload",
      "service:diagnose",
      "runtime:shutdown"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-viewer",
    "groupId": "viewer",
    "label": "Viewer",
    "permissions": [
      "workspace:read",
      "audit:read"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-backup-operator",
    "groupId": "backup-operator",
    "label": "Backup Operator",
    "permissions": [
      "workspace:read",
      "backup:create",
      "backup:read"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-restore-operator",
    "groupId": "restore-operator",
    "label": "Restore Operator",
    "permissions": [
      "workspace:read",
      "backup:read",
      "backup:restore"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-file-export-operator",
    "groupId": "file-export-operator",
    "label": "File Export Operator",
    "permissions": [
      "workspace:read",
      "files:browse",
      "files:archive",
      "files:export"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-scheduler",
    "groupId": "scheduler",
    "label": "Scheduler",
    "permissions": [
      "workspace:read",
      "schedule:run"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "group",
    "rowId": "group-service-identity",
    "groupId": "service-identity",
    "label": "Service Identity",
    "permissions": [
      "broker:resolve-scoped"
    ],
    "requiredForRecovery": false
  },
  {
    "kind": "permission",
    "rowId": "permission-workspace:read",
    "permissionId": "workspace:read",
    "label": "Workspace visibility",
    "markers": [
      "read-only"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-security:manage",
    "permissionId": "security:manage",
    "label": "Security administration",
    "markers": [
      "elevated",
      "recovery"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-audit:read",
    "permissionId": "audit:read",
    "label": "Audit visibility",
    "markers": [
      "read-only"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-service:install",
    "permissionId": "service:install",
    "label": "Service install",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-service:configure",
    "permissionId": "service:configure",
    "label": "Service configuration",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-service:start",
    "permissionId": "service:start",
    "label": "Service start",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-service:stop",
    "permissionId": "service:stop",
    "label": "Service stop",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-service:restart",
    "permissionId": "service:restart",
    "label": "Service restart",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-service:reload",
    "permissionId": "service:reload",
    "label": "Service reload",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-service:update",
    "permissionId": "service:update",
    "label": "Service update",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-service:diagnose",
    "permissionId": "service:diagnose",
    "label": "Service diagnostics",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-runtime:shutdown",
    "permissionId": "runtime:shutdown",
    "label": "Runtime shutdown",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-backup:create",
    "permissionId": "backup:create",
    "label": "Backup creation",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-backup:read",
    "permissionId": "backup:read",
    "label": "Backup history",
    "markers": [
      "read-only"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-backup:restore",
    "permissionId": "backup:restore",
    "label": "Backup restore",
    "markers": [
      "dangerous",
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-files:browse",
    "permissionId": "files:browse",
    "label": "File browsing",
    "markers": [
      "read-only"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-files:archive",
    "permissionId": "files:archive",
    "label": "File archive",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-files:export",
    "permissionId": "files:export",
    "label": "File export",
    "markers": [
      "elevated"
    ]
  },
  {
    "kind": "permission",
    "rowId": "permission-schedule:run",
    "permissionId": "schedule:run",
    "label": "Scheduled actions",
    "markers": []
  },
  {
    "kind": "permission",
    "rowId": "permission-broker:resolve-scoped",
    "permissionId": "broker:resolve-scoped",
    "label": "Scoped broker access",
    "markers": [
      "elevated"
    ]
  }
]"#;
static CATALOG: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(CATALOG_JSON).expect("closed reference security catalog")
});

pub fn rows(source: Source) -> Option<Vec<Value>> {
    let Source::PreProvisionedToken(role) = source else {
        return None;
    };
    if !matches!(role, Role::Admin | Role::Observer) {
        return None;
    }
    let auth = discovery::security(role);
    let policy = &auth["auth"]["policy"];
    let actor = &auth["auth"]["actor"];
    if actor["authenticated"] != true
        || actor["kind"] != "local-token"
        || policy["firstRunPending"] != false
        || policy["credentialsAcknowledged"] != true
        || policy["identityProviders"] != json!([])
    {
        return None;
    }
    let keys = [
        ("remoteAuthRequired", "remoteAuthRequired"),
        ("trustProxyHeaders", "trustProxyHeaders"),
        ("ssoEnabled", "zitadelEnabled"),
        ("localTokenConfigured", "localTokenConfigured"),
        ("localOperatorConfigured", "localOperatorConfigured"),
        ("forceSso", "forceSso"),
        ("firstRunPending", "firstRunPending"),
        ("credentialsAcknowledged", "credentialsAcknowledged"),
    ];
    let mut row = json!({"kind":"policy","rowId":"runtime-policy"});
    for (out, key) in keys {
        row[out] = json!(policy[key].as_bool()?);
    }
    let admitted = actor["permissions"].as_array()?;
    let mut permissions = Vec::new();
    for item in CATALOG.iter().filter(|r| r["kind"] == "permission") {
        let key = item["permissionId"].as_str()?;
        if admitted.iter().any(|v| v == "*" || v == key) {
            permissions.push(key);
        }
    }
    let mut rows = vec![
        row,
        json!({"kind":"current_actor","rowId":"current-actor","actorKind":"local-token","permissions":permissions}),
    ];
    rows.extend(CATALOG.iter().cloned());
    if rows.len() > 4096
        || rows
            .iter()
            .any(|r| serde_json::to_vec(r).map_or(true, |b| b.len() > 8192))
        || serde_json::to_vec(&rows).ok()?.len() > 4194304
    {
        return None;
    }
    Some(rows)
}
