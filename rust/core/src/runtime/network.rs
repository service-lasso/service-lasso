//! Selected native addresses, without environment or filesystem metadata.
use super::*;

impl Runtime {
    /// Combine with a fresh running observation from this same supervisor.
    /// Selection does not establish that a socket currently listens or is public.
    pub fn owned_network_ports(&self, id: &str) -> Option<&[std::net::SocketAddr]> {
        self.live.get(id).map(|owner| owner.config.ports.as_slice())
    }
}
