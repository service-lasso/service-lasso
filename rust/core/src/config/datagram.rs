//! Literal, declared loopback datagrams only. A response never proves identity.
use super::*;
use std::net::{Ipv4Addr, UdpSocket};

const MAX: usize = 1024;

fn decimal(s: &str) -> Result<u16> {
    ensure!(s.bytes().all(|b| b.is_ascii_digit()), "invalid UDP port");
    Ok(s.parse()?)
}

pub(super) fn parse(c: &Value, manifest: &Value) -> Result<Health> {
    let port = if let Some(raw) = c.get("address") {
        ensure!(
            c.get("host").is_none() && c.get("port").is_none(),
            "ambiguous UDP target"
        );
        decimal(
            raw.as_str()
                .and_then(|s| s.strip_prefix("127.0.0.1:"))
                .context("invalid UDP address")?,
        )?
    } else {
        ensure!(c["host"] == "127.0.0.1", "invalid UDP host");
        match &c["port"] {
            Value::String(s) => decimal(s)?,
            n => u16::try_from(n.as_u64().context("invalid UDP port")?)?,
        }
    };
    ensure!(
        port > 0
            && manifest["ports"]
                .as_object()
                .is_some_and(|ports| ports.values().any(|n| n.as_u64() == Some(u64::from(port)))),
        "UDP requires a fixed declared port"
    );
    let literal = |key: &str| -> Result<Vec<u8>> {
        let value = c[key].as_str().context("missing UDP literal")?;
        ensure!(
            !value.is_empty() && value.len() <= MAX && !value.contains("${"),
            "unsupported UDP literal"
        );
        Ok(value.as_bytes().to_vec())
    };
    Ok(Health::Udp(
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        literal("send")?,
        literal("expect")?,
    ))
}

pub(super) struct Reply {
    socket: UdpSocket,
    expected: Vec<u8>,
    pub(super) end: Instant,
}
impl Reply {
    pub(super) fn begin(
        addr: SocketAddr,
        send: &[u8],
        expected: &[u8],
        end: Instant,
    ) -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.connect(addr)?;
        socket.set_nonblocking(true)?;
        ensure!(Instant::now() < end, "health deadline");
        ensure!(socket.send(send)? == send.len(), "short datagram");
        Ok(Self {
            socket,
            expected: expected.to_vec(),
            end,
        })
    }
    pub(super) fn advance(&self, nonblocking: bool) -> Result<bool> {
        let left = self
            .end
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .context("health deadline")?;
        if !nonblocking {
            self.socket.set_nonblocking(false)?;
            self.socket.set_read_timeout(Some(left))?;
        }
        // Read one more byte than the largest admitted reply. A matching
        // prefix of an oversized datagram must never satisfy the check.
        let mut bytes = [0; MAX + 1];
        match self.socket.recv(&mut bytes) {
            Ok(n) => {
                ensure!(
                    Instant::now() < self.end && bytes[..n] == self.expected,
                    "UDP response mismatch"
                );
                Ok(true)
            }
            Err(e) if nonblocking && e.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn config(port: u16) -> Value {
        json!({"id":"udp","ports":{"service":port},"healthchecks":[{"type":"udp","host":"127.0.0.1","port":port,"send":"ping","expect":"pong","timeout":5000}]})
    }

    #[test]
    fn no_undeclared_dynamic_or_ambiguous_probes() {
        let m = config(3000);
        assert!(Config::parse(&m).is_ok());
        for (key, value) in [
            ("port", json!(3001)),
            ("port", json!(0)),
            ("port", json!("+3000")),
            ("host", json!("192.0.2.1")),
            ("port", json!("${PORT}")),
            ("address", json!("127.0.0.1:3000")),
            ("send", json!("${SECRET}")),
            ("expect", json!("")),
            ("send", json!("x".repeat(MAX + 1))),
            ("expect", json!("é".repeat(MAX / 2 + 1))),
            ("other", json!(true)),
        ] {
            let mut bad = m.clone();
            bad["healthchecks"][0][key] = value;
            assert!(Config::parse(&bad).is_err(), "{key}");
        }
        let mut absent = m.clone();
        absent.as_object_mut().unwrap().remove("ports");
        assert!(Config::parse(&absent).is_err());
    }
    #[test]
    fn reserve_each_datagram_port_once_and_never_probe_an_existing_listener() {
        let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = peer.local_addr().unwrap();
        let mut m = config(addr.port());
        let duplicate = m["healthchecks"][0].clone();
        m["healthchecks"].as_array_mut().unwrap().push(duplicate);
        let cfg = Config::parse(&m).unwrap();
        assert!(cfg.reserve_udp().is_err());
        peer.set_nonblocking(true).unwrap();
        assert_eq!(
            peer.recv(&mut [0; 16]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        drop(peer);
        let held = cfg.reserve_udp().unwrap();
        assert_eq!(held.len(), 1);
        assert!(UdpSocket::bind(addr).is_err());
        drop(held);
        assert!(UdpSocket::bind(addr).is_ok());
    }
    #[test]
    fn owner_loss_drops_the_pending_datagram_before_deadline() {
        let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let cfg = Config::parse(&config(peer.local_addr().unwrap().port())).unwrap();
        let mut first = true;
        let mut source = None;
        let result = cfg.wait_ready(|| {
            if first {
                first = false;
                return Ok(true);
            }
            let mut buf = [0; 16];
            let (n, addr) = peer.recv_from(&mut buf)?;
            assert_eq!(&buf[..n], b"ping");
            source = Some(addr);
            Ok(false)
        });
        assert_eq!(result.unwrap_err().to_string(), "early service exit");
        assert!(UdpSocket::bind(source.unwrap()).is_ok());
    }
}
