//! Finding other DrOryx PCs on the same LAN.
//!
//! This is a convenience, never a requirement: it fills the Add peer form
//! with an address and port someone can otherwise type. The pairing code is
//! deliberately **not** published — mDNS records are readable by anything on
//! the network. No account, no discovery server, no internet.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, UdpSocket};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

const SERVICE_TYPE: &str = "_droryx._tcp.local.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub id: String,
}

pub struct Service {
    daemon: ServiceDaemon,
    events: Option<mdns_sd::Receiver<ServiceEvent>>,
    found: BTreeMap<String, Nearby>,
    key: Option<(String, u16, String)>,
    error: Option<String>,
}

impl Service {
    pub fn new() -> Self {
        Self {
            daemon: ServiceDaemon::new().expect("mDNS daemon"),
            events: None,
            found: BTreeMap::new(),
            key: None,
            error: None,
        }
    }

    /// Register this PC and start browsing once sync is on.
    pub fn sync(&mut self, name: &str, port: u16, device_id: &str) {
        let key = (name.to_owned(), port, device_id.to_owned());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);

        if let Some(ip) = local_ip() {
            let instance = sanitize(name);
            let properties = [("v", "1"), ("id", device_id), ("name", name)];
            match ServiceInfo::new(
                SERVICE_TYPE,
                &instance,
                &format!("{instance}.local."),
                std::net::IpAddr::V4(ip),
                port,
                &properties[..],
            ) {
                Ok(info) => {
                    if let Err(error) = self.daemon.register(info) {
                        self.error = Some(format!("Could not announce this PC: {error}"));
                    }
                }
                Err(error) => self.error = Some(format!("Could not announce this PC: {error}")),
            }
        } else {
            self.error = Some("No LAN address found; nearby PCs cannot see this one.".to_owned());
        }

        if self.events.is_none() {
            self.events = self.daemon.browse(SERVICE_TYPE).ok();
        }
    }

    /// Drain whatever the mDNS thread has found since the last frame.
    pub fn poll(&mut self, device_id: &str) {
        let Some(events) = self.events.as_ref() else {
            return;
        };
        while let Ok(event) = events.try_recv() {
            if let ServiceEvent::ServiceResolved(service) = event {
                if !service.is_valid() || !service.ty_domain.eq_ignore_ascii_case(SERVICE_TYPE) {
                    continue;
                }
                let id = service
                    .get_properties()
                    .get_property_val_str("id")
                    .unwrap_or_default()
                    .to_owned();
                if id == device_id {
                    continue;
                }
                let Some(address) = service.get_addresses_v4().into_iter().next() else {
                    continue;
                };
                let name = service
                    .get_properties()
                    .get_property_val_str("name")
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        service
                            .get_fullname()
                            .split('.')
                            .next()
                            .unwrap_or("PC")
                            .to_owned()
                    });
                self.found.insert(
                    service.get_fullname().to_owned(),
                    Nearby {
                        name,
                        host: address.to_string(),
                        port: service.get_port(),
                        id,
                    },
                );
            }
        }
    }

    pub fn nearby(&self) -> Vec<Nearby> {
        let mut rows: Vec<Nearby> = self.found.values().cloned().collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.host.cmp(&b.host)));
        rows
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

/// The machine's address on the way out to the LAN. Connecting a UDP socket
/// chooses a route without sending a packet.
fn local_ip() -> Option<Ipv4Addr> {
    for target in ["8.8.8.8:80", "1.1.1.1:80"] {
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
            continue;
        };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(local) = socket.local_addr()
            && let std::net::IpAddr::V4(ip) = local.ip()
            && !ip.is_loopback()
            && !ip.is_unspecified()
        {
            return Some(ip);
        }
    }
    None
}

fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "clinic".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_name_becomes_a_valid_instance() {
        assert_eq!(sanitize("Front desk"), "Front-desk");
        assert_eq!(sanitize("  "), "clinic");
    }
}
