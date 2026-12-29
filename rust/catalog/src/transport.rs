//! Closed transport evidence; raw reqwest errors, URLs and response bodies stay private.
use reqwest::{StatusCode, blocking::Client, header::HeaderMap};
use std::{
    fmt,
    io::Read,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchFailureKind {
    RateLimited,
    UpstreamUnavailable,
    NetworkUnavailable,
    TransportRejected,
    HttpRefused,
    DownloadTooLarge,
}
impl FetchFailureKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::RateLimited => "catalog_rate_limited",
            Self::UpstreamUnavailable => "catalog_upstream_unavailable",
            Self::NetworkUnavailable => "catalog_network_unavailable",
            Self::TransportRejected => "catalog_transport_rejected",
            Self::HttpRefused => "catalog_http_refused",
            Self::DownloadTooLarge => "catalog_download_too_large",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchFailure {
    kind: FetchFailureKind,
    status: Option<u16>,
    attempts: u8,
}
impl FetchFailure {
    pub fn kind(&self) -> FetchFailureKind {
        self.kind
    }
    pub fn status(&self) -> Option<u16> {
        self.status
    }
    pub fn attempts(&self) -> u8 {
        self.attempts
    }
}
impl fmt::Display for FetchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind.code())?;
        if let Some(status) = self.status {
            write!(f, " (HTTP {status})")?;
        }
        write!(f, " after {} attempt(s)", self.attempts)
    }
}
impl std::error::Error for FetchFailure {}
#[derive(Clone, Copy)]
struct Limits {
    budget: Duration,
    backoff: Duration,
    max_wait: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            budget: Duration::from_secs(120),
            backoff: Duration::from_secs(1),
            max_wait: Duration::from_secs(10),
        }
    }
}
pub(super) struct Transport {
    client: Client,
    limits: Limits,
}
impl Transport {
    pub(super) fn operator_metadata(url: &str, headers: HeaderMap) -> crate::Result<Vec<u8>> {
        let client = Self::metadata_builder(headers)
            .https_only(true)
            .build()
            .map_err(|_| crate::invalid("qualification transport unavailable"))?;
        Ok(Self {
            client,
            limits: Limits::default(),
        }
        .get(url, 4 * 1024 * 1024)?)
    }
    fn metadata_builder(headers: HeaderMap) -> reqwest::blocking::ClientBuilder {
        Client::builder()
            .user_agent("service-lasso-native-catalog")
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
    }
    pub(super) fn new() -> crate::Result<Self> {
        Ok(Self {
            client: Client::builder()
                .user_agent("service-lasso-native-catalog")
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(120))
                .https_only(true)
                .redirect(reqwest::redirect::Policy::custom(|a| {
                    if a.previous().len() >= 5 || a.url().scheme() != "https" {
                        a.error("unsafe redirect")
                    } else {
                        a.follow()
                    }
                }))
                .build()
                .map_err(|_| FetchFailure {
                    kind: FetchFailureKind::TransportRejected,
                    status: None,
                    attempts: 0,
                })?,
            limits: Limits::default(),
        })
    }
    pub(super) fn get(&self, url: &str, max: u64) -> std::result::Result<Vec<u8>, FetchFailure> {
        let start = Instant::now();
        let mut attempts = 0;
        loop {
            attempts += 1;
            let remaining = self.limits.budget.saturating_sub(start.elapsed());
            let mut failure = FetchFailure {
                kind: FetchFailureKind::NetworkUnavailable,
                status: None,
                attempts,
            };
            if remaining.is_zero() {
                return Err(failure);
            }
            let mut retry = false;
            let mut wait = self.limits.backoff.saturating_mul(u32::from(attempts));
            match self.client.get(url).timeout(remaining).send() {
                Err(error) => {
                    if error.is_timeout() || error.is_connect() {
                        retry = true;
                    } else {
                        failure.kind = FetchFailureKind::TransportRejected;
                    }
                }
                Ok(response) => {
                    let status = response.status();
                    failure.status = Some(status.as_u16());
                    if status.is_success() {
                        if response.content_length().is_some_and(|n| n > max) {
                            failure.kind = FetchFailureKind::DownloadTooLarge;
                            return Err(failure);
                        }
                        let mut bytes = Vec::new();
                        match response.take(max.saturating_add(1)).read_to_end(&mut bytes) {
                            Ok(_) => {
                                if bytes.len() as u64 > max {
                                    failure.kind = FetchFailureKind::DownloadTooLarge;
                                    return Err(failure);
                                }
                                if start.elapsed() < self.limits.budget {
                                    return Ok(bytes);
                                }
                            }
                            Err(_) => retry = true,
                        }
                    } else if rate_limited(status, response.headers()) {
                        failure.kind = FetchFailureKind::RateLimited;
                        if let Some(delay) = rate_delay(response.headers()) {
                            wait = delay;
                            retry = delay <= self.limits.max_wait;
                        }
                    } else if matches!(status.as_u16(), 408 | 500 | 502 | 503 | 504) {
                        failure.kind = FetchFailureKind::UpstreamUnavailable;
                        retry = true;
                        if let Some(value) = response.headers().get("retry-after") {
                            match value.to_str().ok().and_then(|s| s.parse::<u64>().ok()) {
                                Some(seconds) if seconds <= self.limits.max_wait.as_secs() => {
                                    wait = Duration::from_secs(seconds)
                                }
                                _ => retry = false,
                            }
                        }
                    } else {
                        failure.kind = FetchFailureKind::HttpRefused;
                    }
                }
            }
            if !retry || attempts >= 3 || wait >= self.limits.budget.saturating_sub(start.elapsed())
            {
                return Err(failure);
            }
            thread::sleep(wait);
        }
    }
}
fn rate_limited(status: StatusCode, headers: &HeaderMap) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && (headers
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0")
                || headers.contains_key("retry-after")))
}
fn rate_delay(headers: &HeaderMap) -> Option<Duration> {
    // GitHub primary limits require the reset boundary, even if another header
    // suggests a shorter delay. Missing/invalid boundaries never permit early retry.
    if headers
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v == "0")
    {
        let reset = headers
            .get("x-ratelimit-reset")?
            .to_str()
            .ok()?
            .parse::<u64>()
            .ok()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let reset_delay = reset.saturating_sub(now).saturating_add(1);
        let retry_delay = match headers.get("retry-after") {
            None => 0,
            Some(value) => value.to_str().ok()?.parse::<u64>().ok()?,
        };
        return Some(Duration::from_secs(reset_delay.max(retry_delay)));
    }
    headers
        .get("retry-after")?
        .to_str()
        .ok()?
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    fn accept_before(listener: &TcpListener) -> std::net::TcpStream {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    stream
                        .set_write_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    return stream;
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(3) =>
                {
                    thread::sleep(Duration::from_millis(2))
                }
                _ => panic!("fixture request deadline"),
            }
        }
    }
    #[test]
    fn metadata_authority_never_follows_same_host_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let url = format!("{origin}/release");
        let worker = thread::spawn(move || {
            let mut stream = accept_before(&listener);
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                bytes.push(byte[0]);
                assert!(bytes.len() < 8192);
            }
            assert!(
                String::from_utf8(bytes)
                    .unwrap()
                    .to_lowercase()
                    .contains("authorization: bearer private-marker")
            );
            write!(stream,"HTTP/1.1 302 Found\r\nLocation: {origin}/asset\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            drop(stream);
            thread::sleep(Duration::from_millis(100));
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        });
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer private-marker".parse().unwrap());
        let client = Transport::metadata_builder(headers)
            .no_proxy()
            .build()
            .unwrap();
        let error = Transport {
            client,
            limits: Limits::default(),
        }
        .get(&url, 1024)
        .unwrap_err();
        assert_eq!(error.status(), Some(302));
        assert!(!format!("{error:?} {error}").contains("private-marker"));
        worker.join().unwrap();
    }
    fn trial(
        responses: Vec<String>,
    ) -> (Transport, String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/PRIVATE_FIXTURE_PATH?token=PRIVATE_FIXTURE_QUERY",
            listener.local_addr().unwrap()
        );
        let count = Arc::new(AtomicUsize::new(0));
        let observed = count.clone();
        let handle = thread::spawn(move || {
            for response in responses {
                let mut stream = accept_before(&listener);
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(
                    line,
                    "GET /PRIVATE_FIXTURE_PATH?token=PRIVATE_FIXTURE_QUERY HTTP/1.1\r\n"
                );
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }
                observed.fetch_add(1, Ordering::SeqCst);
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        // Only this private test constructor permits loopback HTTP and a fast
        // clock budget. Production has no endpoint or policy override API.
        let transport = Transport {
            client: Client::builder()
                .no_proxy()
                .retry(reqwest::retry::never())
                .build()
                .unwrap(),
            limits: Limits {
                budget: Duration::from_secs(2),
                backoff: Duration::from_millis(1),
                max_wait: Duration::from_secs(10),
            },
        };
        (transport, url, count, handle)
    }
    fn response(status: u16, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status} Fixture\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}",
            body.len()
        )
    }
    #[test]
    fn identical_get_recovers_from_upstream_failure_and_truncated_body() {
        let (transport, url, count, server) = trial(vec![
            response(503, "", "PRIVATE_FIXTURE_BODY"),
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 99\r\n\r\nshort".into(),
            response(200, "", "verified bytes"),
        ]);
        assert_eq!(transport.get(&url, 100).unwrap(), b"verified bytes");
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }
    #[test]
    fn exhaustion_is_bounded_and_errors_do_not_echo_private_material() {
        let (transport, url, count, server) =
            trial(vec![response(502, "", "PRIVATE_FIXTURE_BODY"); 3]);
        let error = transport.get(&url, 100).unwrap_err();
        assert_eq!(error.kind(), FetchFailureKind::UpstreamUnavailable);
        assert_eq!(error.status(), Some(502));
        assert_eq!(error.attempts(), 3);
        assert!(!format!("{error:?} {error}").contains("PRIVATE_FIXTURE"));
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }
    #[test]
    fn terminal_http_size_and_rate_limit_refusals_never_retry() {
        for (status, headers, kind) in [
            (403, "", FetchFailureKind::HttpRefused),
            (404, "", FetchFailureKind::HttpRefused),
            (429, "", FetchFailureKind::RateLimited),
            (
                403,
                "x-ratelimit-remaining: 0\r\n",
                FetchFailureKind::RateLimited,
            ),
            (429, "Retry-After: 60\r\n", FetchFailureKind::RateLimited),
            (
                503,
                "Retry-After: invalid\r\n",
                FetchFailureKind::UpstreamUnavailable,
            ),
            (200, "", FetchFailureKind::DownloadTooLarge),
        ] {
            let (transport, url, count, server) =
                trial(vec![response(status, headers, "PRIVATE_FIXTURE_BODY")]);
            let error = transport.get(&url, 2).unwrap_err();
            assert_eq!(error.kind(), kind);
            assert_eq!(error.attempts(), 1);
            server.join().unwrap();
            assert_eq!(count.load(Ordering::SeqCst), 1);
        }
    }
    #[test]
    fn explicit_short_rate_delay_recovers_but_primary_reset_is_authoritative() {
        let (transport, url, count, server) = trial(vec![
            response(429, "Retry-After: 0\r\n", ""),
            response(200, "", "ok"),
        ]);
        assert_eq!(transport.get(&url, 10).unwrap(), b"ok");
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        let reset = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 100;
        let (transport, url, count, server) = trial(vec![response(
            403,
            &format!(
                "x-ratelimit-remaining: 0\r\nx-ratelimit-reset: {reset}\r\nRetry-After: 0\r\n"
            ),
            "",
        )]);
        assert_eq!(
            transport.get(&url, 10).unwrap_err().kind(),
            FetchFailureKind::RateLimited
        );
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn production_transport_rejects_http_without_disclosing_url() {
        let error = Transport::new()
            .unwrap()
            .get("http://127.0.0.1/PRIVATE_FIXTURE", 10)
            .unwrap_err();
        assert_eq!(error.kind(), FetchFailureKind::TransportRejected);
        assert_eq!(error.attempts(), 1);
        assert!(!error.to_string().contains("PRIVATE_FIXTURE"));
    }
    #[test]
    fn retry_delay_cannot_exceed_wall_budget_and_unknown_length_is_bounded() {
        let (transport, url, count, server) = trial(vec![response(503, "Retry-After: 5\r\n", "")]);
        let start = Instant::now();
        assert_eq!(transport.get(&url, 10).unwrap_err().attempts(), 1);
        assert!(start.elapsed() < Duration::from_secs(1));
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let (transport, url, count, server) = trial(vec![
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nPRIVATE_FIXTURE_BODY".into(),
        ]);
        assert_eq!(
            transport.get(&url, 2).unwrap_err().kind(),
            FetchFailureKind::DownloadTooLarge
        );
        server.join().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn offline_network_failure_has_bounded_attempts_and_safe_evidence() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/PRIVATE_FIXTURE", listener.local_addr().unwrap());
        drop(listener);
        let transport = Transport {
            client: Client::builder()
                .no_proxy()
                .retry(reqwest::retry::never())
                .build()
                .unwrap(),
            limits: Limits {
                budget: Duration::from_secs(10),
                backoff: Duration::from_millis(1),
                max_wait: Duration::from_secs(10),
            },
        };
        // Refused loopback connects can consume about one second on Windows.
        // Give all three attempts room while retaining a bounded overall trial.
        let started = Instant::now();
        let error = transport.get(&url, 10).unwrap_err();
        assert_eq!(error.kind(), FetchFailureKind::NetworkUnavailable);
        assert_eq!(error.attempts(), 3);
        assert!(started.elapsed() < Duration::from_secs(11));
        assert!(!format!("{error:?} {error}").contains("PRIVATE_FIXTURE"));
    }
    #[test]
    fn response_stream_stall_cannot_extend_fetch_budget() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/fixture", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut stream = accept_before(&listener);
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            loop {
                line.clear();
                assert!(
                    reader.read_line(&mut line).unwrap() > 0,
                    "fixture request closed"
                );
                if line == "\r\n" {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nx")
                .unwrap();
            thread::sleep(Duration::from_millis(150));
        });
        let transport = Transport {
            client: Client::builder()
                .no_proxy()
                .retry(reqwest::retry::never())
                .build()
                .unwrap(),
            limits: Limits {
                budget: Duration::from_millis(40),
                backoff: Duration::from_millis(1),
                max_wait: Duration::from_secs(10),
            },
        };
        let start = Instant::now();
        let error = transport.get(&url, 100).unwrap_err();
        assert_eq!(error.kind(), FetchFailureKind::NetworkUnavailable);
        assert_eq!(error.attempts(), 1);
        assert!(start.elapsed() < Duration::from_secs(1));
        server.join().unwrap();
    }
}
