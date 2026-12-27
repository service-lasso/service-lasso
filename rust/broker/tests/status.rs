use lasso_broker::{Auth, Client, Error, Kind, Options, Status, Target, resolve};
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpListener,
};
const TOKEN: &str = "synthetic-test-only-credential";
const BODY: &str = r#"{"serviceId":"@secretsbroker","outcome":"ready","key":{"available":true,"secretCount":2,"keyId":"hidden"},"payload":"never returned"}"#;
fn good() -> Status {
    Status {
        ready: true,
        key_available: true,
        secret_count: 2,
    }
}
fn client(t: Target, auth: Auth) -> Client {
    Client::new(t, auth, TOKEN, Duration::from_secs(3)).unwrap()
}
async fn peer(mut conn: impl AsyncRead + AsyncWrite + Unpin, bearer: bool, reply: &str) {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        assert!(request.len() < 8192);
        request.push(conn.read_u8().await.unwrap());
    }
    let request = String::from_utf8(request).unwrap().to_lowercase();
    assert!(request.starts_with("get /v1/management/lifecycle/status http/1.1\r\n"));
    assert!(request.contains("\r\nhost: 127.0.0.1\r\n"));
    assert_eq!(request.matches(TOKEN).count(), 1);
    let expected = if bearer {
        "authorization: bearer "
    } else {
        "x-secretsbroker-token: "
    };
    assert!(request.contains(&format!("\r\n{expected}{TOKEN}\r\n")));
    let _ = conn.write_all(reply.as_bytes()).await;
    let _ = conn.flush().await;
}
fn frame(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}
async fn local() -> (TcpListener, Target) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let t = resolve(Options {
        running: true,
        runtime_port: Some(l.local_addr().unwrap().port()),
        manifest_port: Some(1),
        ..Default::default()
    })
    .unwrap();
    (l, t)
}
async fn send(response: &str) -> Result<Status, Error> {
    let (l, t) = local().await;
    let c = client(t, Auth::TokenHeader);
    let (_, r) = tokio::join!(
        async { peer(l.accept().await.unwrap().0, false, response).await },
        c.status()
    );
    r
}
#[tokio::test]
async fn real_tcp_only_safe_data() {
    let out = send(&frame(BODY)).await.unwrap();
    assert_eq!(out, good());
    assert_eq!(
        serde_json::to_string(&out).unwrap(),
        r#"{"ready":true,"keyAvailable":true,"secretCount":2}"#
    );
    let chunk = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
        BODY.len(),
        BODY
    );
    assert_eq!(send(&chunk).await.unwrap(), good());
}
#[tokio::test]
async fn failure_shapes_are_closed() {
    assert_eq!(
        send("HTTP/1.1 403 Denied\r\nContent-Length: 0\r\n\r\n").await,
        Err(Error::Denied)
    );
    assert_eq!(
        send(
            "HTTP/1.1 307 Found\r\nLocation: https://example.invalid\r\nContent-Length: 0\r\n\r\n"
        )
        .await,
        Err(Error::InvalidResponse)
    );
    for body in [
        "{".to_string(),
        BODY.replace("ready", "foreign"),
        BODY.replace("@secretsbroker", "other"),
        BODY.replace("2,", "-3,"),
        BODY.replace("\"available\"", "\"available\":false,\"available\""),
    ] {
        assert_eq!(send(&frame(&body)).await, Err(Error::InvalidResponse))
    }
    assert!(send("not a frame\r\n\r\n").await.is_err());
    assert!(
        send("HTTP/1.1 200 OK\r\nContent-Length: 77\r\n\r\n{}")
            .await
            .is_err()
    );
    assert_eq!(
        send(&frame(&"x".repeat(1048577))).await,
        Err(Error::TooLarge)
    );
}
#[tokio::test]
async fn timeout_drops_transport() {
    let (l, t) = local().await;
    let c = Client::new(t, Auth::Bearer, TOKEN, Duration::from_millis(250)).unwrap();
    let server = async {
        let mut io = l.accept().await.unwrap().0;
        let mut data = Vec::new();
        tokio::time::timeout(Duration::from_secs(3), io.read_to_end(&mut data))
            .await
            .unwrap()
            .unwrap();
        assert!(data.ends_with(b"\r\n\r\n"));
    };
    let (r, ()) = tokio::join!(c.status(), server);
    assert_eq!(r, Err(Error::Timeout));
}
#[test]
fn reject_invalid_or_remote_configuration() {
    for path in [
        r"\\remote\pipe\name",
        "//remote/pipe/name",
        "//./pipe/../name",
        "//./pipe/",
        "//./pipe/bad\n",
    ] {
        assert!(
            resolve(Options {
                operator: Some(lasso_broker::Ipc::Pipe(path)),
                manifest_port: Some(8080),
                ..Default::default()
            })
            .is_err()
        );
    }
    for path in ["relative", "/tmp/../other", "//foreign/path", "/tmp/\0x"] {
        assert!(
            resolve(Options {
                socket: Some(path),
                manifest_port: Some(8080),
                ..Default::default()
            })
            .is_err()
        );
    }
    assert!(resolve(Options::default()).is_err());
    let t = resolve(Options {
        manifest_port: Some(8080),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(t.kind(), Kind::LoopbackHttp);
    assert!(
        Client::new(
            t,
            Auth::Bearer,
            "invalid-header-credential\r\nextra",
            Duration::from_secs(1)
        )
        .is_err()
    );
}
#[cfg(unix)]
#[tokio::test]
async fn real_unix() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.sock");
    let l = tokio::net::UnixListener::bind(&path).unwrap();
    let config = || {
        resolve(Options {
            socket: path.to_str(),
            manifest_port: Some(1),
            ..Default::default()
        })
        .unwrap()
    };
    let c = client(config(), Auth::Bearer);
    let (_, r) = tokio::join!(
        async { peer(l.accept().await.unwrap().0, true, &frame(BODY)).await },
        c.status()
    );
    assert_eq!(r.unwrap(), good());
    drop(l);
    assert_eq!(c.status().await, Err(Error::Unavailable));
}
#[cfg(windows)]
#[tokio::test]
async fn real_pipe() {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = format!(r"\\.\pipe\lasso-status-test-{}", std::process::id());
    let mut pipe = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&name)
        .unwrap();
    let t = resolve(Options {
        pipe: Some(&name),
        manifest_port: Some(1),
        ..Default::default()
    })
    .unwrap();
    let c = client(t, Auth::Bearer);
    let server = async {
        pipe.connect().await.unwrap();
        peer(&mut pipe, true, &frame(BODY)).await;
    };
    let (_, r) = tokio::join!(server, c.status());
    assert_eq!(r.unwrap(), good());
}

#[tokio::test(flavor = "current_thread")]
async fn inventory_reads_one_fixed_route_and_returns_no_peer_extras() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = resolve(Options {
        manifest_port: Some(listener.local_addr().unwrap().port()),
        ..Default::default()
    })
    .unwrap();
    let c = client(target, Auth::TokenHeader);
    let server = async {
        let (mut conn, _) = listener.accept().await.unwrap();
        let mut raw = vec![];
        while !raw.ends_with(b"\r\n\r\n") {
            assert!(raw.len() < 8192);
            raw.push(conn.read_u8().await.unwrap());
        }
        let request = String::from_utf8(raw).unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /v1/management/secrets http/1.1\r\n"));
        assert!(request.contains(&format!("\r\nx-secretsbroker-token: {TOKEN}\r\n")));
        let body = r#"{"outcome":"ready","results":[{"ref":"api/db","sourceId":"management:edit","state":"present","value":"PRIVATE","owner":"PRIVATE"}],"extra":"PRIVATE"}"#;
        conn.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    };
    let (result, ()) = tokio::join!(c.inventory(), server);
    let rows = result.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].provider, "management:edit");
    assert!(!format!("{rows:?}").contains("PRIVATE"));
}
#[cfg(target_os = "linux")]
#[tokio::test]
async fn owned_unix_connection_checks_peer_before_sending() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("owned.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let make = |pid| {
        client(
            resolve(Options {
                socket: path.to_str(),
                ..Default::default()
            })
            .unwrap(),
            Auth::Bearer,
        )
        .require_unix_pid(pid)
    };
    assert!(make(0).is_err());
    let other = make(std::process::id() + 1).unwrap();
    let (empty, result) = tokio::join!(
        async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut byte = [0; 1];
            socket.read(&mut byte).await.unwrap()
        },
        other.status()
    );
    assert_eq!(empty, 0);
    assert!(matches!(result, Err(Error::Unavailable)));
    let owned = make(std::process::id()).unwrap();
    let (_, result) = tokio::join!(
        async { peer(listener.accept().await.unwrap().0, true, &frame(BODY)).await },
        owned.status()
    );
    assert_eq!(result.unwrap(), good());
}
