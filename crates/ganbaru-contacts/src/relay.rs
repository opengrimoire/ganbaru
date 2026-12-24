//! Typed relay address carried in a contact card.
//!
//! A card is signed by its issuer, not trusted by its reader, so the relay address is untrusted
//! input that a later step dials. Parsing it into [`RelayAddress`] is the only way to build one,
//! which keeps the dialing step from skipping the check.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::card::{CardError, MAX_RELAY_ADDRESS_BYTES};

/// Longest DNS name in text form.
const MAX_DNS_NAME_BYTES: usize = 253;
/// Longest DNS label.
const MAX_DNS_LABEL_BYTES: usize = 63;

/// The host part of a relay address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayHost {
    /// A DNS name in the form it was written, never `localhost` or below it.
    Name(String),
    /// An IP literal that is not loopback, unspecified, multicast, or link-local.
    Ip(IpAddr),
}

/// A relay host and port, with no scheme, path, or userinfo. Private LAN addresses are allowed
/// because a self-hosted relay on the LAN is a supported setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayAddress {
    text: String,
    host: RelayHost,
    port: u16,
}

impl RelayAddress {
    /// Parses `host:port`, with an IPv6 literal in brackets.
    ///
    /// # Errors
    ///
    /// [`CardError::Bounds`] when the text is empty or longer than [`MAX_RELAY_ADDRESS_BYTES`],
    /// and [`CardError::Field`] for anything else that is not a dialable external host and port.
    pub fn parse(text: &str) -> Result<Self, CardError> {
        if text.is_empty() || text.len() > MAX_RELAY_ADDRESS_BYTES {
            return Err(CardError::Bounds);
        }
        if !text.bytes().all(|byte| byte.is_ascii_graphic())
            || text.bytes().any(|byte| b"/@?#\\%".contains(&byte))
        {
            return Err(CardError::Field);
        }
        let (host_text, port_text) = split_host_port(text).ok_or(CardError::Field)?;
        let port = parse_port(port_text).ok_or(CardError::Field)?;
        let host = parse_host(host_text, text.starts_with('['))?;
        Ok(Self {
            text: text.to_string(),
            host,
            port,
        })
    }

    /// The address as written, which is also its card encoding.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The host to resolve or connect to.
    pub fn host(&self) -> &RelayHost {
        &self.host
    }

    /// The port, from 1 to 65535.
    pub fn port(&self) -> u16 {
        self.port
    }
}

fn split_host_port(text: &str) -> Option<(&str, &str)> {
    if let Some(rest) = text.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        return Some((inner, after.strip_prefix(':')?));
    }
    let (host, port) = text.rsplit_once(':')?;
    (!host.contains(':')).then_some((host, port))
}

fn parse_port(text: &str) -> Option<u16> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u16>().ok().filter(|port| *port != 0)
}

fn parse_host(text: &str, bracketed: bool) -> Result<RelayHost, CardError> {
    if bracketed {
        let address: Ipv6Addr = text.parse().map_err(|_| CardError::Field)?;
        return external_ip(IpAddr::V6(address));
    }
    if !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        let address: Ipv4Addr = text.parse().map_err(|_| CardError::Field)?;
        return external_ip(IpAddr::V4(address));
    }
    parse_dns_name(text)
}

fn external_ip(address: IpAddr) -> Result<RelayHost, CardError> {
    let refused = match address {
        IpAddr::V4(v4) => refused_v4(v4),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.segments()[0] & 0xffc0 == 0xfe80
                || v6.to_ipv4_mapped().is_some_and(refused_v4)
        }
    };
    if refused {
        Err(CardError::Field)
    } else {
        Ok(RelayHost::Ip(address))
    }
}

fn refused_v4(address: Ipv4Addr) -> bool {
    address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_link_local()
        || address.is_broadcast()
        || address.octets()[0] == 0
}

fn parse_dns_name(text: &str) -> Result<RelayHost, CardError> {
    if text.len() > MAX_DNS_NAME_BYTES {
        return Err(CardError::Field);
    }
    let lowered = text.to_ascii_lowercase();
    if lowered == "localhost" || lowered.ends_with(".localhost") {
        return Err(CardError::Field);
    }
    let valid_label = |label: &str| {
        !label.is_empty()
            && label.len() <= MAX_DNS_LABEL_BYTES
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if lowered.split('.').all(valid_label) {
        Ok(RelayHost::Name(text.to_string()))
    } else {
        Err(CardError::Field)
    }
}
