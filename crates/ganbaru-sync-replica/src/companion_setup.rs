//! The device side of turning on the relay an always-on anchor server runs beside itself, its
//! companion, which delivers to other people.
//!
//! An admin device asks the anchor over its enrolled connection to run the companion on trial,
//! then checks that the address other people get leads to it. Nothing is written here: the
//! caller proposes the returned configuration, and a trial that no log entry confirms ends by
//! itself.

use crate::anchor_link::{DialError, ServerTarget, dial_server, request_on};
use ganbaru_contacts::{RelayAddress, RelayHost};
use ganbaru_sync_contracts::ids::parse_hex;
use ganbaru_sync_contracts::{Companion, Server};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::pairing::{PairingManager, TlsIdentity};
use ganbaru_sync_network::protocol::anchor::{
    CompanionOutcome, CompanionReason, DEVICE_NEEDS_UPDATE_CODE, NOT_ADMIN_CODE,
    SERVER_NEEDS_UPDATE_CODE,
};
use ganbaru_sync_network::protocol::{ControlMessage, PROTOCOL_VERSION};
use std::net::Ipv6Addr;

/// Where other people reach the server, as the person entered it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicAddress {
    /// A DNS name or an address, with an IPv6 address in brackets.
    pub host: String,
    /// `None` for the port the companion listens on.
    pub port: Option<u16>,
}

impl PublicAddress {
    /// Reads an address with or without a port, or answers `None` for text that is no address
    /// another person could reach.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Ok(address) = RelayAddress::parse(text) {
            return Some(Self {
                host: host_text(&address),
                port: Some(address.port()),
            });
        }
        let host = match text.parse::<Ipv6Addr>() {
            Ok(address) => format!("[{address}]"),
            Err(_) => text.to_string(),
        };
        // Any port completes the host for the check.
        let address = RelayAddress::parse(&format!("{host}:1")).ok()?;
        Some(Self {
            host: host_text(&address),
            port: None,
        })
    }

    fn endpoint(&self, companion_port: u16) -> String {
        format!("{}:{}", self.host, self.port.unwrap_or(companion_port))
    }
}

fn host_text(address: &RelayAddress) -> String {
    match address.host() {
        RelayHost::Name(name) => name.clone(),
        RelayHost::Ip(std::net::IpAddr::V4(address)) => address.to_string(),
        RelayHost::Ip(std::net::IpAddr::V6(address)) => format!("[{address}]"),
    }
}

/// Why the companion could not be turned on. The log is unchanged in every case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompanionSetupError {
    /// The server names no live admin device behind this connection.
    NotAdmin,
    /// The server speaks an older protocol than this device.
    ServerNeedsUpdate,
    /// The server speaks a newer protocol than this device.
    DeviceNeedsUpdate,
    /// This device could not reach the full copy.
    ServerUnreachable(String),
    /// The server did not start the companion.
    Refused(CompanionReason),
    /// The name in the address could not be resolved.
    AddressUnknown(String),
    /// Nothing answers at the address or inside the network of the server.
    AddressClosed(String),
    /// Something that is not this companion answers at the address.
    AddressOfAnother(String),
    /// Anything else, as text for the log.
    Other(String),
}

impl From<String> for CompanionSetupError {
    fn from(detail: String) -> Self {
        Self::Other(detail)
    }
}

/// A companion that runs on trial, ready to be named in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanionOffer {
    /// The server of the vault with the companion beside it.
    pub server: Server,
    /// Whether the address answered from here. When it did not, the companion answered inside
    /// the network of the server.
    pub address_answered: bool,
}

/// The addresses at which the vault's own devices reach the companion of `server` next to the
/// full copy, without the ones that other people also use. They never leave the vault's log.
pub fn inner_endpoints(server: &Server) -> Vec<String> {
    let Some(companion) = &server.companion else {
        return Vec::new();
    };
    let mut inner = Vec::with_capacity(server.endpoints.len());
    for endpoint in &server.endpoints {
        let Some((host, _)) = endpoint.rsplit_once(':') else {
            continue;
        };
        let endpoint = format!("{host}:{}", companion.port);
        if !companion.endpoints.contains(&endpoint) && !inner.contains(&endpoint) {
            inner.push(endpoint);
        }
    }
    inner
}

/// Asks the anchor `server` to run its companion on trial and checks that `address` leads to it.
pub async fn try_companion(
    manager: &PairingManager,
    server: &Server,
    address: &PublicAddress,
    loopback: LoopbackPolicy,
) -> Result<CompanionOffer, CompanionSetupError> {
    let (_, identity) = crate::serve::load_tls_identity(manager).await?;
    let (port, certificate_fingerprint) = start_trial(server, identity, loopback).await?;
    let companion = Companion {
        endpoints: vec![address.endpoint(port)],
        certificate_fingerprint,
        port,
    };
    let server = Server {
        companion: Some(companion.clone()),
        ..server.clone()
    };
    let address_answered = check_address(&server, &companion, loopback).await?;
    Ok(CompanionOffer {
        server,
        address_answered,
    })
}

/// Why the anchor `server` does not run the companion its log names, `None` when it runs or the
/// server could not be asked.
pub async fn refusal(
    manager: &PairingManager,
    server: &Server,
    loopback: LoopbackPolicy,
) -> Option<CompanionReason> {
    let identity = match crate::serve::load_tls_identity(manager).await {
        Ok((_, identity)) => identity,
        Err(error) => {
            eprintln!("sync companion: load the device certificate: {error}");
            return None;
        }
    };
    match start_trial(server, identity, loopback).await {
        Ok(_) => None,
        Err(CompanionSetupError::Refused(reason)) => Some(reason),
        Err(error) => {
            eprintln!("sync companion: ask why it does not run: {error:?}");
            None
        }
    }
}

async fn start_trial(
    server: &Server,
    identity: TlsIdentity,
    loopback: LoopbackPolicy,
) -> Result<(u16, [u8; 32]), CompanionSetupError> {
    let anchor = ServerTarget {
        endpoints: server.endpoints.clone(),
        certificate_fingerprint: server.certificate_fingerprint,
    };
    let mut stream = dial_server(&anchor, Some(identity), loopback)
        .await
        .map_err(|error| match error {
            DialError::Unresolved(detail) | DialError::Unreachable(detail) => {
                CompanionSetupError::ServerUnreachable(detail)
            }
            DialError::Failed(detail) => CompanionSetupError::Other(detail),
        })?;
    let request = ControlMessage::AnchorCompanionStart {
        protocol_version: PROTOCOL_VERSION,
    };
    match request_on(&mut stream, &request).await? {
        ControlMessage::AnchorCompanion {
            outcome:
                CompanionOutcome::Serves {
                    port,
                    certificate_fingerprint,
                },
        } => {
            let fingerprint = parse_hex(&certificate_fingerprint)
                .ok_or_else(|| "the server sent an invalid fingerprint".to_string())?;
            Ok((port, fingerprint))
        }
        ControlMessage::AnchorCompanion {
            outcome: CompanionOutcome::Refused { reason },
        } => Err(CompanionSetupError::Refused(reason)),
        ControlMessage::Error { code, message, .. } => Err(match code.as_str() {
            NOT_ADMIN_CODE => CompanionSetupError::NotAdmin,
            SERVER_NEEDS_UPDATE_CODE => CompanionSetupError::ServerNeedsUpdate,
            DEVICE_NEEDS_UPDATE_CODE => CompanionSetupError::DeviceNeedsUpdate,
            _ => CompanionSetupError::Other(message),
        }),
        _ => Err("the server answered the trial unexpectedly"
            .to_string()
            .into()),
    }
}

/// Whether the public address of `companion` answers with its certificate. Many home routers do
/// not lead a device to their own public address from inside, so an address that accepts no
/// connection is not wrong while the companion answers next to the full copy.
async fn check_address(
    server: &Server,
    companion: &Companion,
    loopback: LoopbackPolicy,
) -> Result<bool, CompanionSetupError> {
    let at = |endpoints| ServerTarget {
        endpoints,
        certificate_fingerprint: companion.certificate_fingerprint,
    };
    let closed = match dial_server(&at(companion.endpoints.clone()), None, loopback).await {
        Ok(_) => return Ok(true),
        Err(DialError::Unresolved(detail)) => {
            return Err(CompanionSetupError::AddressUnknown(detail));
        }
        Err(DialError::Failed(detail)) => {
            return Err(CompanionSetupError::AddressOfAnother(detail));
        }
        Err(DialError::Unreachable(detail)) => detail,
    };
    let inner = inner_endpoints(server);
    if inner.is_empty() {
        return Err(CompanionSetupError::AddressClosed(closed));
    }
    match dial_server(&at(inner), None, loopback).await {
        Ok(_) => Ok(false),
        Err(inner) => Err(CompanionSetupError::AddressClosed(format!(
            "{closed}; next to the full copy: {inner}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_server::identity::RelayIdentity;
    use ganbaru_sync_contracts::ServerMode;
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    /// Completes TLS handshakes on a loopback port until the test ends.
    async fn answering() -> (u16, [u8; 32]) {
        let identity = RelayIdentity::generate().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let acceptor = TlsAcceptor::from(identity.server_config().unwrap());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let _ = acceptor.accept(socket).await;
            }
        });
        (port, identity.fingerprint_bytes())
    }

    async fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }

    /// Checks `public` for a companion that listens on `port` with `certificate_fingerprint`.
    async fn check(
        public: &str,
        port: u16,
        certificate_fingerprint: [u8; 32],
    ) -> Result<bool, CompanionSetupError> {
        let companion = Companion {
            endpoints: vec![public.to_string()],
            certificate_fingerprint,
            port,
        };
        let server = Server {
            companion: Some(companion.clone()),
            ..server(&["127.0.0.1:9"], &[])
        };
        check_address(&server, &companion, LoopbackPolicy::Allow).await
    }

    #[tokio::test]
    async fn an_address_that_leads_to_the_companion_is_confirmed() {
        let (port, fingerprint) = answering().await;
        let public = format!("127.0.0.1:{port}");
        assert_eq!(check(&public, port, fingerprint).await, Ok(true));
        let forwarded = closed_port().await;
        assert_eq!(check(&public, forwarded, fingerprint).await, Ok(true));
    }

    #[tokio::test]
    async fn a_router_that_hides_the_address_from_inside_does_not_stop_it() {
        let (port, fingerprint) = answering().await;
        let public = format!("127.0.0.1:{}", closed_port().await);
        assert_eq!(check(&public, port, fingerprint).await, Ok(false));
    }

    #[tokio::test]
    async fn an_address_where_nothing_answers_is_an_error() {
        let (public, inner) = (closed_port().await, closed_port().await);
        for port in [public, inner] {
            let result = check(&format!("127.0.0.1:{public}"), port, [2; 32]).await;
            assert!(
                matches!(result, Err(CompanionSetupError::AddressClosed(_))),
                "{result:?}"
            );
        }
    }

    #[tokio::test]
    async fn another_server_or_an_unknown_name_is_an_error_even_when_the_companion_runs() {
        let (port, fingerprint) = answering().await;
        let (other, _) = answering().await;
        let result = check(&format!("127.0.0.1:{other}"), port, fingerprint).await;
        assert!(
            matches!(result, Err(CompanionSetupError::AddressOfAnother(_))),
            "{result:?}"
        );
        // The label is longer than DNS allows, so no resolver answers it.
        let unknown = format!("{}.example:443", "a".repeat(64));
        let result = check(&unknown, port, fingerprint).await;
        assert!(
            matches!(result, Err(CompanionSetupError::AddressUnknown(_))),
            "{result:?}"
        );
    }

    fn address(text: &str) -> Option<(String, Option<u16>)> {
        PublicAddress::parse(text).map(|address| (address.host, address.port))
    }

    #[test]
    fn an_address_is_read_with_or_without_a_port() {
        let host = |host: &str, port| Some((host.to_string(), port));
        assert_eq!(
            address(" share.example.org "),
            host("share.example.org", None)
        );
        assert_eq!(
            address("share.example.org:0443"),
            host("share.example.org", Some(443))
        );
        assert_eq!(address("192.168.1.20"), host("192.168.1.20", None));
        assert_eq!(address("100.64.0.9:43824"), host("100.64.0.9", Some(43824)));
        assert_eq!(address("2001:db8::1"), host("[2001:db8::1]", None));
        assert_eq!(address("[2001:db8::1]"), host("[2001:db8::1]", None));
        assert_eq!(address("[2001:db8::1]:80"), host("[2001:db8::1]", Some(80)));
        for text in [
            "",
            "localhost",
            "127.0.0.1",
            "::1",
            "https://share.example.org",
            "share.example.org/path",
            "share.example.org:0",
            "share.example.org:99999",
            "two words",
        ] {
            assert_eq!(address(text), None, "{text}");
        }
    }

    #[test]
    fn a_missing_port_is_the_one_the_companion_listens_on() {
        let endpoint = |text| PublicAddress::parse(text).unwrap().endpoint(43824);
        assert_eq!(endpoint("share.example.org"), "share.example.org:43824");
        assert_eq!(endpoint("share.example.org:443"), "share.example.org:443");
        assert_eq!(endpoint("2001:db8::1"), "[2001:db8::1]:43824");
    }

    fn server(endpoints: &[&str], companion: &[&str]) -> Server {
        let text = |list: &[&str]| list.iter().map(ToString::to_string).collect();
        Server {
            mode: ServerMode::Anchor,
            endpoints: text(endpoints),
            certificate_fingerprint: [1; 32],
            companion: Some(Companion {
                endpoints: text(companion),
                certificate_fingerprint: [2; 32],
                port: 43824,
            }),
        }
    }

    #[test]
    fn own_devices_find_the_companion_next_to_the_full_copy() {
        let home = server(
            &["192.168.1.20:43823", "[fd00::5]:43823", "192.168.1.20:9000"],
            &["share.example.org:443"],
        );
        assert_eq!(
            inner_endpoints(&home),
            ["192.168.1.20:43824", "[fd00::5]:43824"]
        );
        let rented = server(&["203.0.113.4:43823"], &["203.0.113.4:43824"]);
        assert!(
            inner_endpoints(&rented).is_empty(),
            "it is the same address"
        );
        let off = Server {
            companion: None,
            ..home
        };
        assert!(inner_endpoints(&off).is_empty());
    }
}
