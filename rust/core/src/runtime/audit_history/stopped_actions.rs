//! Closed lifecycle return from the verified chain, never the recent suffix alone.
use super::*;
use std::collections::VecDeque;

/// Read only a settled action sequence. The caller still owns catalog and destination checks.
pub fn verified_stopped_actions(
    workspace: &Workspace,
    expected: &lasso_state::Snapshot,
    id: &str,
) -> Result<Vec<String>> {
    let snapshot = workspace.snapshot()?;
    ensure!(snapshot == *expected, "stopped snapshot changed");
    let raw = snapshot.documents.get(KEY).context("missing lifecycle")?;
    let saved: Saved = serde_json::from_value(raw.clone())?;
    ensure!(
        saved.phase == "stopped"
            && raw.get("pending").is_some_and(V::is_null)
            && saved.desired.is_empty()
            && saved.suspended.is_empty()
            && saved
                .receipts
                .values()
                .all(|receipt| receipt.outcome.is_some())
            && raw["owners"] == json!({})
            && saved.launches.len() == 1,
        "unsettled lifecycle"
    );
    let launches = *saved.launches.get(id).context("foreign service")?;
    let (_, rows) = saved.history.verified(workspace)?;
    project(id, snapshot.generation, launches, &saved.audit, rows)
}

fn project(
    id: &str,
    generation: u64,
    launches: u64,
    recent: &VecDeque<V>,
    rows: Vec<V>,
) -> Result<Vec<String>> {
    ensure!(
        !id.is_empty()
            && (2..=lasso_audit::MAX_EVENTS).contains(&rows.len())
            && recent.len() == rows.len().min(128),
        "incomplete history"
    );
    let offset = rows.len() - recent.len();
    let mut actions = Vec::with_capacity(rows.len());
    let mut prior = 0;
    let mut live = false;
    let mut count = 0;
    for (index, mut row) in rows.into_iter().enumerate() {
        ensure!(
            row["chainStatus"] == "verified" && row["sequence"].as_u64() == Some(index as u64 + 1),
            "unverified sequence"
        );
        let revision = row["relatedRevisionId"]
            .as_str()
            .context("revision")?
            .parse::<u64>()?;
        ensure!(revision > prior && revision < generation, "stale revision");
        let action = row["action"].as_str().context("action")?.to_owned();
        let at = row["timestamp"].as_str().context("timestamp")?;
        chrono::DateTime::parse_from_rfc3339(at)?;
        let receipt = json!({"revision":revision,"serviceId":id,"action":action,"at":at,"ok":true});
        let fields = row.as_object_mut().context("event")?;
        for key in ["sequence", "eventHash", "previousHash", "chainStatus"] {
            fields.remove(key);
        }
        ensure!(row == event(&receipt), "unmapped or altered effect");
        if index >= offset {
            let retained = &recent[index - offset];
            ensure!(
                retained["ok"] == true
                    && retained["revision"].as_u64() == Some(revision)
                    && event(retained) == row,
                "recent mismatch"
            );
        }
        match (live, action.as_str()) {
            (false, "start") | (true, "restart") => {
                live = true;
                count += 1;
            }
            (true, "stop") => live = false,
            _ => bail!("invalid action sequence"),
        }
        actions.push(action);
        prior = revision;
    }
    ensure!(!live && count == launches, "unsettled launch count");
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn history() -> (VecDeque<V>, Vec<V>) {
        let mut receipts = VecDeque::new();
        let mut rows = vec![];
        for n in 1..=130 {
            let item = json!({"revision":n,"ok":true,"at":"2026-12-27T00:00:00.000Z","serviceId":"demo","action":if n%2==1{"start"}else{"stop"},"key":"PRIVATE"});
            let mut row = event(&item);
            row["sequence"] = json!(n);
            row["chainStatus"] = json!("verified");
            rows.push(row);
            if n > 2 {
                receipts.push_back(item);
            }
        }
        (receipts, rows)
    }
    #[test]
    fn suffix_alone_cannot_export_a_long_history() {
        let (recent, rows) = history();
        let result = project("demo", 131, 65, &recent, rows.clone()).unwrap();
        assert_eq!(result, ["start", "stop"].repeat(65));
        assert!(project("demo", 131, 64, &recent, rows[2..].to_vec()).is_err());
        assert!(project("demo", 131, 64, &recent, rows.clone()).is_err());
        assert!(project("other", 131, 65, &recent, rows.clone()).is_err());
        assert!(project("demo", 130, 65, &recent, rows.clone()).is_err());
        let mut short = recent.clone();
        short.pop_front();
        assert!(project("demo", 131, 65, &short, rows.clone()).is_err());
        let mut wrong = recent;
        wrong[0]["ok"] = json!(false);
        assert!(project("demo", 131, 65, &wrong, rows).is_err());
    }
    #[test]
    fn earliest_event_must_also_be_a_closed_success() {
        let (recent, rows) = history();
        for (key, value) in [
            ("action", json!("install")),
            ("serviceId", json!("other")),
            ("outcome", json!("failure")),
            ("metadata", json!({"private":true})),
            ("sequence", json!(2)),
            ("chainStatus", json!("broken")),
            ("relatedRevisionId", json!("01")),
            ("timestamp", json!("invalid")),
        ] {
            let mut changed = rows.clone();
            changed[0][key] = value;
            assert!(project("demo", 131, 65, &recent, changed).is_err(), "{key}");
        }
    }
    #[test]
    fn stopped_projection_refuses_unresolved_operations_and_suspension() -> Result<()> {
        use crate::runtime::Receipt;
        for count in [2_u64, 130] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("private");
            drop(lasso_state::create_private_workspace(&path)?);
            let mut workspace = Workspace::open(&path)?;
            let mut life = Saved {
                phase: "stopped".into(),
                root: root.path().join("catalog"),
                digest: "a".repeat(64),
                ..Saved::default()
            };
            let save = |workspace: &mut Workspace, saved: &Saved| -> Result<()> {
                workspace.commit(
                    workspace.generation()?,
                    vec![Change::put(KEY, serde_json::to_value(saved)?)],
                )?;
                Ok(())
            };
            save(&mut workspace, &life)?;
            for n in 1..=count {
                let action = if n % 2 == 1 { "start" } else { "stop" };
                let row = json!({"revision":n,"ok":true,"at":"2026-12-27T00:00:00.000Z",
                    "serviceId":"demo","action":action,"key":format!("operation-{n}")});
                life.history.append(&workspace, &row)?;
                life.audit.push_back(row);
                if life.audit.len() > 128 {
                    life.audit.pop_front();
                }
                life.launches.insert("demo".into(), n.div_ceil(2));
                save(&mut workspace, &life)?;
            }
            let check = |workspace: &Workspace, accepted: bool| -> Result<()> {
                let before = workspace.snapshot()?;
                let result = verified_stopped_actions(workspace, &before, "demo");
                assert!(workspace.snapshot()? == before);
                if accepted {
                    assert_eq!(result?, ["start", "stop"].repeat(count as usize / 2));
                } else {
                    assert!(
                        result.is_err(),
                        "unresolved service exported at {count} actions"
                    );
                }
                Ok(())
            };
            check(&workspace, true)?;
            life.receipts.insert(
                format!("operation-{count}"),
                Receipt {
                    service: "demo".into(),
                    action: "stop".into(),
                    digest: life.digest.clone(),
                    outcome: None,
                },
            );
            save(&mut workspace, &life)?;
            check(&workspace, false)?;
            life.receipts
                .get_mut(&format!("operation-{count}"))
                .unwrap()
                .outcome =
                Some(json!({"installed":true,"configured":true,"running":false}).to_string());
            save(&mut workspace, &life)?;
            check(&workspace, true)?;
            life.receipts.clear();
            life.suspended.insert("demo".into());
            save(&mut workspace, &life)?;
            check(&workspace, false)?;
            life.suspended.clear();
            save(&mut workspace, &life)?;
            check(&workspace, true)?;
        }
        Ok(())
    }
}
