//! Black-box acceptance for a directory containing only native executables.
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const TIME: Duration = Duration::from_secs(15);
const ADMIN: usize = 0;
const OBSERVER: usize = 1;
const READER: usize = 2;
const AUDITOR: usize = 3;
const UNKNOWN: usize = 4;

struct Stack {
    host: SocketAddr,
    secrets: [String; 5],
    stage: &'static str,
    passed: Vec<&'static str>,
}
impl Stack {
    fn check(&mut self, stage: &'static str) {
        self.passed.push(self.stage);
        self.stage = stage;
    }
    fn http(&self, role: usize, path: &str, body: V, key: &str, expected: u16) -> Result<V> {
        let mut stream = TcpStream::connect_timeout(&self.host, TIME)?;
        stream.set_read_timeout(Some(TIME))?;
        stream.set_write_timeout(Some(TIME))?;
        let (verb, body) = if body.is_null() {
            ("GET", String::new())
        } else {
            ("POST", body.to_string())
        };
        let extra = if key.is_empty() {
            String::new()
        } else {
            format!("Idempotency-Key: {key}\r\n")
        };
        write!(
            stream,
            "{verb} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAuthorization: Bearer {}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.host,
            self.secrets[role],
            body.len()
        )?;
        let mut response = String::new();
        stream.take(2_097_153).read_to_string(&mut response)?;
        ensure!(response.len() <= 2_097_152 && self.secrets.iter().all(|s| !response.contains(s)));
        ensure!(response.starts_with(&format!("HTTP/1.1 {expected} ")));
        let (_, payload) = response.split_once("\r\n\r\n").context("framing")?;
        Ok(serde_json::from_str(payload)?)
    }
    fn rpc(&self, role: usize, method: &str, params: V) -> Result<V> {
        let response = self.http(
            role,
            "/api/mcp",
            json!({"jsonrpc":"2.0","method":method,"params":params,"id":19}),
            "",
            200,
        )?;
        ensure!(
            response["jsonrpc"] == "2.0" && response["id"] == 19 && response.get("error").is_none()
        );
        Ok(response.get("result").context("result")?.clone())
    }
    fn tool(&self, role: usize, name: &str, args: V) -> Result<V> {
        self.rpc(
            role,
            "tools/call",
            json!({"name":format!("service_lasso_{name}"),"arguments":args}),
        )
    }
    fn exercise(&mut self, config: &Path, inject: bool) -> Result<()> {
        let list = "/api/services";
        let start = "/api/services/demo/start";
        let confirm = json!({"confirm":true});
        self.http(UNKNOWN, list, V::Null, "", 401)?;
        self.http(READER, list, V::Null, "", 401)?;
        self.http(ADMIN, "/api/mcp", json!({}), "", 401)?;
        self.http(OBSERVER, start, confirm.clone(), "", 403)?;
        self.http(ADMIN, start, json!({}), "", 400)?;
        ensure!(
            self.http(OBSERVER, list, V::Null, "", 200)?["services"][0]["lifecycle"]["running"]
                == false
        );
        self.check("configuration");
        self.http(
            ADMIN,
            "/api/services/demo/config",
            confirm.clone(),
            "configure",
            200,
        )?;
        let versions = fs::read_dir(config)?.collect::<std::io::Result<Vec<_>>>()?;
        ensure!(versions.len() == 1);
        let config = &versions[0].path().join("runtime/demo.txt");
        ensure!(fs::read_to_string(config)? == self.secrets[UNKNOWN]);
        self.check("start-replay");
        let first = self.http(ADMIN, start, confirm.clone(), "once", 200)?;
        ensure!(first == self.http(ADMIN, start, confirm.clone(), "once", 200)?);
        ensure!(
            self.http(OBSERVER, list, V::Null, "", 200)?["services"][0]["lifecycle"]["running"]
                == true
        );
        if inject {
            self.check("injected-after-start");
            anyhow::bail!("controlled failure")
        }
        self.check("mcp-discovery");
        let reference: V = serde_json::from_str(include_str!("../src/mcp-contracts.json"))?;
        ensure!(self.rpc(READER, "initialize", json!({}))? == reference["init"]);
        ensure!(self.rpc(READER, "ping", json!({}))? == json!({}));
        ensure!(
            self.http(READER, "/api/mcp", json!({"id":1,"method":"ping"}), "", 200)?["error"]["code"]
                == -32600
        );
        for (role, names) in [
            (
                READER,
                &[
                    "list_services",
                    "get_service",
                    "get_health",
                    "dependency_status",
                    "config_drift",
                    "list_routes",
                    "secret_metadata",
                    "diagnostics_summary",
                    "update_status",
                    "recovery_status",
                    "runtime_status",
                ][..],
            ),
            (AUDITOR, &["audit_search"][..]),
        ] {
            let tools = self.rpc(role, "tools/list", json!({}))?;
            let items = tools["tools"].as_array().context("tools")?;
            ensure!(items.len() == names.len());
            for name in names {
                ensure!(
                    items
                        .iter()
                        .any(|v| v["name"] == format!("service_lasso_{name}")
                            && reference["tools"].as_array().unwrap().contains(v))
                );
                let args = if matches!(*name, "get_service" | "config_drift" | "recovery_status") {
                    json!({"serviceId":"demo"})
                } else {
                    json!({})
                };
                let result = self.tool(role, name, args)?;
                let data = &result["structuredContent"];
                ensure!(
                    data["contractVersion"] == "service-lasso-mcp.v1"
                        && data["safety"]["redacted"] == true
                );
                ensure!(
                    serde_json::from_str::<V>(
                        result["content"][0]["text"].as_str().context("content")?
                    )? == *data
                );
                if *name == "get_service" {
                    ensure!(data["service"]["lifecycle"]["running"] == true)
                }
            }
        }
        self.check("mcp-resources");
        for (method, group, field, key) in [
            ("resources/list", "resources", "resources", "uri"),
            (
                "resources/templates/list",
                "templates",
                "resourceTemplates",
                "uriTemplate",
            ),
        ] {
            let found = self.rpc(READER, method, json!({}))?;
            let rows = found[field].as_array().context("resources")?;
            ensure!(self.rpc(AUDITOR, method, json!({}))?[field] == json!([]));
            let mut distinct = std::collections::HashSet::new();
            let expected: &[&str] = if group == "resources" {
                &[
                    "servicelasso://services",
                    "servicelasso://health",
                    "servicelasso://dependencies",
                    "servicelasso://diagnostics",
                    "servicelasso://runtime",
                    "servicelasso://secret-metadata",
                    "servicelasso://routes",
                ]
            } else {
                &[
                    "servicelasso://services/demo",
                    "servicelasso://services/demo/health",
                    "servicelasso://services/demo/dependencies",
                    "servicelasso://services/demo/routes",
                    "servicelasso://services/demo/drift",
                    "servicelasso://services/demo/updates",
                    "servicelasso://services/demo/recovery",
                ]
            };
            ensure!(rows.len() == expected.len());
            for row in rows {
                ensure!(reference[group].as_array().unwrap().contains(row));
                let uri = row[key]
                    .as_str()
                    .context("uri")?
                    .replace("{serviceId}", "demo");
                ensure!(expected.contains(&uri.as_str()) && distinct.insert(uri.clone()));
                let data = self.rpc(READER, "resources/read", json!({"uri":uri}))?;
                let item = &data["contents"][0];
                ensure!(
                    item["uri"] == uri
                        && serde_json::from_str::<V>(item["text"].as_str().context("text")?)?["contractVersion"]
                            == "service-lasso-mcp.v1"
                );
            }
        }
        self.check("mcp-denials");
        for (role, name, args) in [
            (READER, "start_service", json!({"serviceId":"demo"})),
            (READER, "audit_search", json!({})),
            (AUDITOR, "list_services", json!({})),
            (READER, "list_services", json!({"cursor":"01"})),
            (AUDITOR, "audit_search", json!({"limit":0})),
        ] {
            ensure!(self.tool(role, name, args)?["isError"] == true);
        }
        self.check("stop-audit");
        self.http(ADMIN, "/api/services/demo/stop", confirm, "stop", 200)?;
        ensure!(
            self.http(OBSERVER, list, V::Null, "", 200)?["services"][0]["lifecycle"]["running"]
                == false
        );
        let audit = self.tool(AUDITOR, "audit_search", json!({"limit":1}))?;
        ensure!(
            audit["structuredContent"]["pagination"]
                == json!({"total":3,"limit":1,"nextCursor":"1"})
        );
        ensure!(
            self.tool(AUDITOR, "audit_search", json!({"cursor":"1"}))?["structuredContent"]["events"]
                [0]["action"]
                == "start"
        );
        self.check("drift");
        fs::write(config, "operator edit")?;
        self.http(
            ADMIN,
            "/api/services/demo/config",
            json!({"confirm":true}),
            "after-edit",
            409,
        )?;
        ensure!(fs::read_to_string(config)? == "operator edit");
        Ok(())
    }
}

fn run(stack: &mut Stack) -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let bin = std::path::absolute(args.next().context("binary directory")?)?;
    let inject = match args.next() {
        None => false,
        Some(a) if a == "--inject-failure" => true,
        _ => anyhow::bail!("usage"),
    };
    ensure!(args.next().is_none());
    let exe = |name: &str| bin.join(format!("lasso-{name}{}", std::env::consts::EXE_SUFFIX));
    for s in &mut stack.secrets {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("random"))?;
        *s = bytes.iter().map(|v| format!("{v:02x}")).collect();
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root)?);
    let services = tmp.path().join("services");
    let demo = services.join("demo");
    fs::create_dir_all(&demo)?;
    fs::write(demo.join("service.json"),json!({"id":"demo","name":"Demo","executable":exe("process-fixture"),"args":["sleep"],"config":{"files":[{"path":"runtime/demo.txt","content":stack.secrets[UNKNOWN]}]}}).to_string())?;
    let mut cmd = Command::new(exe("gateway"));
    cmd.env_clear().env("PATH", "").current_dir(tmp.path());
    #[cfg(windows)]
    cmd.env(
        "SystemRoot",
        std::env::var_os("SystemRoot").context("system root")?,
    );
    for (name, key) in [
        "SERVICE_LASSO_API_TOKEN",
        "LASSO_OBSERVER_TOKEN",
        "LASSO_MCP_READ_TOKEN",
        "LASSO_MCP_AUDIT_TOKEN",
    ]
    .iter()
    .zip(&stack.secrets)
    {
        cmd.env(name, key);
    }
    let mut child = cmd
        .arg(&root)
        .arg(services)
        .arg(exe("process-custodian"))
        .arg(exe("api"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(output);
        let mut line = String::new();
        if reader.by_ref().take(8192).read_line(&mut line).is_ok() {
            let _ = tx.send(line);
        }
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    let result = (|| -> Result<()> {
        let ready: V = serde_json::from_str(&rx.recv_timeout(TIME)?)?;
        let port = ready["api"]
            .as_str()
            .and_then(|s| s.strip_prefix("http://127.0.0.1:"))
            .context("local port")?
            .parse::<u16>()?;
        stack.host.set_port(port);
        stack.check("authorization");
        stack.exercise(
            &root.join(".service-lasso/native-state/services/run/demo"),
            inject,
        )
    })();
    if result.is_err() && stack.host.port() != 0 {
        let _ = stack.http(
            ADMIN,
            "/api/services/demo/stop",
            json!({"confirm":true}),
            "",
            200,
        );
    }
    drop(child.stdin.take());
    let deadline = Instant::now() + TIME;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = tmp.keep();
                stack.stage = "shutdown";
                anyhow::bail!("unconfirmed shutdown")
            }
        }
    }
    let prior = stack.stage;
    if result.is_ok() {
        stack.passed.push(prior);
    }
    stack.stage = "cleanup";
    drop(lasso_state::Workspace::open(&root)?);
    tmp.close()?;
    stack.passed.push("cleanup");
    stack.stage = prior;
    result
}
fn main() -> std::process::ExitCode {
    let mut stack = Stack {
        host: SocketAddr::from(([127, 0, 0, 1], 0)),
        secrets: Default::default(),
        stage: "bootstrap",
        passed: vec![],
    };
    let ok = run(&mut stack).is_ok();
    println!(
        "{}",
        json!({"suite":"native","passed":stack.passed,"failed":(!ok).then_some(stack.stage),"ok":ok})
    );
    std::process::ExitCode::from(u8::from(!ok))
}
