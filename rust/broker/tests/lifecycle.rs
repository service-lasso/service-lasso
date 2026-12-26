use lasso_broker::{Auth, Client, Decision, Error, Options, ResolveRequest, resolve};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
fn request() -> ResolveRequest {
    ResolveRequest {
        request_id: "request-1".into(),
        workspace_id: "fixture".into(),
        service_id: "sample".into(),
        identity_lease: json!({"signature":"fixture-only"}),
        refs: vec!["services/sample/token".into()],
    }
}
async fn exchange(body: Value) -> Result<Vec<Decision>, Error> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        resolve(Options {
            runtime_port: Some(listener.local_addr().unwrap().port()),
            ..Default::default()
        })
        .unwrap(),
        Auth::TokenHeader,
        "disposable-synthetic-token",
        Duration::from_secs(1),
    )
    .unwrap();
    let input_request = request();
    let (_, response) = tokio::join!(
        async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(stream.read_u8().await.unwrap());
                assert!(header.len() < 8192);
            }
            let header = String::from_utf8(header).unwrap().to_ascii_lowercase();
            assert!(header.starts_with("post /v1/resolve http/1.1\r\n"));
            let size: usize = header
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            assert!(size <= 1_048_576);
            let mut data = vec![0; size];
            stream.read_exact(&mut data).await.unwrap();
            let input: Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(input["purpose"], "service_startup");
            assert_eq!(input["serviceId"], "sample");
            let text = body.to_string();
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{text}",
                        text.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        },
        client.resolve(&input_request)
    );
    response
}
#[tokio::test]
async fn resolved_values_remain_private_and_correlated() {
    let rows=exchange(json!({"requestId":"request-1","results":[{"ref":"services/sample/token","outcome":"ready","value":"synthetic-only"}]})).await.unwrap();
    match &rows[0] {
        Decision::Resolved { reference, value } => {
            assert_eq!(reference, "services/sample/token");
            assert_eq!(value.expose(), "synthetic-only")
        }
        _ => panic!("not resolved"),
    }
}
#[tokio::test]
async fn denial_and_malformed_results_do_not_become_values() {
    let rows=exchange(json!({"requestId":"request-1","results":[{"ref":"services/sample/token","outcome":"policy_denied","value":"must-not-return"}]})).await.unwrap();
    assert!(matches!(&rows[0],Decision::Unavailable{outcome,..} if outcome=="policy_denied"));
    for body in [
        json!({"requestId":"other","results":[]}),
        json!({"requestId":"request-1","results":[]}),
        json!({"requestId":"request-1","results":[{"ref":"foreign","outcome":"ready","value":"wrong"}]}),
        json!({"requestId":"request-1","results":[{"ref":"services/sample/token","outcome":"ready"}]}),
    ] {
        assert!(matches!(exchange(body).await, Err(Error::InvalidResponse)));
    }
}
