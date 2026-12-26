//! Read host and managed process counters inside the gateway, after the policy decision.
use lasso_api::{Decision, Query, Role};
use lasso_native::runtime::Runtime;
use serde_json::{Value as V, json};

pub fn read(rt: &mut Runtime, q: &Query, d: &Decision) -> (u16, V) {
    if q.method != "GET"
        || !matches!(q.role, Role::Admin | Role::Observer)
        || d.status != 200
        || d.effect.is_some()
        || d.result != json!({"resourceSamples":true})
    {
        return (403, json!({"error":"permission_denied"}));
    }
    let query = q.target.split_once('?').map_or("", |(_, s)| s);
    let mut ids = Vec::new();
    for (k, id) in form_urlencoded::parse(query.as_bytes()) {
        if k != "serviceId"
            || ids.len() >= 25
            || !rt.inventory.services.contains_key(id.as_ref())
            || ids.contains(&id)
        {
            return (400, json!({"error":"invalid_request"}));
        }
        ids.push(id);
    }
    #[cfg(target_os = "linux")]
    if let Some(data) = linux::collect(rt, &ids) {
        return (
            200,
            json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,
            "generatedAt":data["observedAt"],"data":data}),
        );
    }
    (503, json!({"error":"resource_samples_unavailable"}))
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{borrow::Cow, fs::read_to_string, sync::OnceLock, time::Instant};
    static SESSION: OnceLock<(Instant, [u8; 16])> = OnceLock::new();

    fn root(rt: &mut Runtime, id: &str, salt: &[u8; 16]) -> Option<V> {
        let before = rt.private_output(id).ok()?;
        if !before.running {
            return None;
        }
        let pid = before.pid;
        let stat = read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let status = read_to_string(format!("/proc/{pid}/status")).ok()?;
        let after = rt.private_output(id).ok()?;
        if !after.running || after.pid != pid {
            return None;
        }
        let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        if fields.first() == Some(&"Z") {
            return None;
        }
        let parse = |i: usize| fields.get(i)?.parse::<u64>().ok();
        let ticks = parse(11)?.checked_add(parse(12)?)?;
        let cpu = ticks
            .checked_mul(1000)?
            .checked_div(rustix::param::clock_ticks_per_second())?;
        let rss = status
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?;
        let epoch = Sha256::new()
            .chain_update(salt)
            .chain_update(pid.to_le_bytes())
            .chain_update(parse(19)?.to_le_bytes())
            .finalize();
        Some(json!({"epoch":&format!("{epoch:x}")[..32],"cpuMs":cpu,"rssKiB":rss}))
    }
    fn devices(network: bool) -> Option<Vec<V>> {
        let s = read_to_string(if network {
            "/proc/net/dev"
        } else {
            "/proc/diskstats"
        })
        .ok()?;
        let mut rows = Vec::new();
        for line in s.lines().skip(if network { 2 } else { 0 }) {
            let parts: Vec<_> = line.split_whitespace().collect();
            let name = if network {
                parts.first()?.strip_suffix(':')?
            } else {
                *parts.get(2)?
            };
            if if network {
                name == "lo"
            } else {
                name.starts_with("loop") || name.starts_with("ram")
            } {
                continue;
            }
            if rows.len() >= 128
                || name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            {
                return None;
            }
            let bytes = |i: usize| {
                parts
                    .get(i)?
                    .parse::<u64>()
                    .ok()?
                    .checked_mul(if network { 1 } else { 512 })
            };
            rows.push(json!({"name":name,"read":bytes(if network{1}else{5})?,"write":bytes(9)?}));
        }
        (!rows.is_empty()).then_some(rows)
    }
    fn cpu() -> Option<V> {
        let s = read_to_string("/proc/stat").ok()?;
        let mut fields = s.lines().next()?.split_whitespace();
        if fields.next()? != "cpu" {
            return None;
        }
        let ticks: Vec<_> = fields
            .take(8)
            .map(|v| v.parse::<u64>())
            .collect::<Result<_, _>>()
            .ok()?;
        let total = ticks.iter().try_fold(0u64, |s, n| s.checked_add(*n))?;
        let busy = total
            .checked_sub(*ticks.get(3)?)?
            .checked_sub(*ticks.get(4)?)?;
        let ms = |v: u64| {
            v.checked_mul(1000)?
                .checked_div(rustix::param::clock_ticks_per_second())
        };
        let cores = s
            .lines()
            .skip(1)
            .take_while(|s| s.starts_with("cpu"))
            .count();
        Some(json!({"totalMs":ms(total)?,"busyMs":ms(busy)?,"cores":cores}))
    }
    pub(super) fn collect(rt: &mut Runtime, ids: &[Cow<'_, str>]) -> Option<V> {
        if SESSION.get().is_none() {
            let mut salt = [0; 16];
            getrandom::fill(&mut salt).ok()?;
            let _ = SESSION.set((Instant::now(), salt));
        }
        let (start, salt) = SESSION.get()?;
        let epoch = Sha256::digest(salt);
        let mem = read_to_string("/proc/meminfo").ok()?;
        let kib = |field: &str| {
            mem.lines()
                .find_map(|l| l.strip_prefix(field))?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        };
        let rows: Vec<_> = ids
            .iter()
            .map(|id| json!({"serviceId":id,"root":root(rt,id,salt)}))
            .collect();
        Some(
            json!({"epoch":&format!("{epoch:x}")[..32],"observedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
            "monotonicMs":start.elapsed().as_millis() as u64,"totalBytes":kib("MemTotal:")?,"freeBytes":kib("MemAvailable:")?,
            "cpu":cpu(),"network":devices(true),"disks":devices(false),"rows":rows}),
        )
    }
}
