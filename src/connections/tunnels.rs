// SPDX-License-Identifier: GPL-3.0-only

//! SSH port forwarding definitions.
//!
//! A session stores its tunnels as one line of comma-separated specs in the
//! OpenSSH syntax prefixed by the kind: `L 8080:db.internal:5432`,
//! `R 9000:localhost:3000`, `D 1080`. Local and dynamic listeners bind to
//! `127.0.0.1` unless an address is given explicitly.

use super::ssh;
use std::net::{IpAddr, Ipv4Addr, TcpListener};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// `-L`: listen here, connect from the server.
    Local,
    /// `-R`: listen on the server, connect from here.
    Remote,
    /// `-D`: SOCKS proxy listening here.
    Dynamic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tunnel {
    pub kind: Kind,
    pub bind_address: String,
    pub bind_port: u16,
    /// Destination host and port; `None` for dynamic forwarding.
    pub target: Option<(String, u16)>,
}

const LOOPBACK: &str = "127.0.0.1";

fn port(text: &str) -> Result<u16, String> {
    match text.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(crate::fl!("tunnel-invalid-port", value = text)),
    }
}

fn address_ok(address: &str) -> bool {
    address == "localhost" || address == "*" || address.parse::<IpAddr>().is_ok()
}

/// Splits `a:b:c` while keeping bracketed IPv6 addresses together.
fn fields(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut bracket = false;
    for c in text.chars() {
        match c {
            '[' => bracket = true,
            ']' => bracket = false,
            ':' if !bracket => {
                out.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        if c != '[' && c != ']' {
            current.push(c);
        }
    }
    out.push(current);
    out
}

impl Tunnel {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let spec = spec.trim();
        let (kind, rest) = match spec.split_once(char::is_whitespace) {
            Some(("L" | "l", rest)) => (Kind::Local, rest.trim()),
            Some(("R" | "r", rest)) => (Kind::Remote, rest.trim()),
            Some(("D" | "d", rest)) => (Kind::Dynamic, rest.trim()),
            _ => {
                return Err(format!(
                    "\"{spec}\": start with L, R or D, e.g. \"L 8080:host:80\" or \"D 1080\""
                ));
            }
        };
        let parts = fields(rest);
        let (bind_address, bind_port, target) = match (kind, parts.as_slice()) {
            (Kind::Dynamic, [p]) => (LOOPBACK.to_string(), port(p)?, None),
            (Kind::Dynamic, [a, p]) => (a.clone(), port(p)?, None),
            (Kind::Local | Kind::Remote, [p, h, tp]) => {
                (LOOPBACK.to_string(), port(p)?, Some((h.clone(), port(tp)?)))
            }
            (Kind::Local | Kind::Remote, [a, p, h, tp]) => {
                (a.clone(), port(p)?, Some((h.clone(), port(tp)?)))
            }
            _ => return Err(crate::fl!("tunnel-invalid-fields", spec = spec)),
        };
        if !address_ok(&bind_address) {
            return Err(format!(
                "\"{bind_address}\" is not a listen address (IP, localhost or *)"
            ));
        }
        let valid_host = |host: &str| {
            ssh::SshTarget {
                host: host.to_string(),
                ..Default::default()
            }
            .validated()
            .is_ok()
        };
        if let Some((host, _)) = &target
            && !valid_host(host)
        {
            return Err(crate::fl!("tunnel-invalid-host", host = host.as_str()));
        }
        Ok(Self {
            kind,
            bind_address,
            bind_port,
            target,
        })
    }

    /// Parses a comma-separated list; also rejects two listeners on one port.
    pub fn parse_list(text: &str) -> Result<Vec<Self>, String> {
        let tunnels = text
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(Self::parse)
            .collect::<Result<Vec<_>, _>>()?;
        for (i, a) in tunnels.iter().enumerate() {
            if tunnels[..i].iter().any(|b| {
                (a.kind == Kind::Remote) == (b.kind == Kind::Remote) && a.bind_port == b.bind_port
            }) {
                return Err(crate::fl!("tunnel-duplicate-port", port = a.bind_port));
            }
        }
        Ok(tunnels)
    }

    fn host(text: &str) -> String {
        if text.contains(':') {
            format!("[{text}]")
        } else {
            text.to_string()
        }
    }

    /// Canonical spec, as stored.
    pub fn spec(&self) -> String {
        let kind = match self.kind {
            Kind::Local => "L",
            Kind::Remote => "R",
            Kind::Dynamic => "D",
        };
        format!("{kind} {}", self.forward())
    }

    fn forward(&self) -> String {
        let bind = format!("{}:{}", Self::host(&self.bind_address), self.bind_port);
        match &self.target {
            Some((host, port)) => format!("{bind}:{}:{port}", Self::host(host)),
            None => bind,
        }
    }

    /// `ssh` arguments for this tunnel.
    pub fn args(&self) -> [String; 2] {
        let flag = match self.kind {
            Kind::Local => "-L",
            Kind::Remote => "-R",
            Kind::Dynamic => "-D",
        };
        [flag.to_string(), self.forward()]
    }

    /// Listens on loopback only.
    pub fn is_loopback(&self) -> bool {
        self.bind_address == "localhost"
            || self
                .bind_address
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    }

    /// For listeners on this machine: fails when the port is already taken.
    pub fn check_local_port(&self) -> Result<(), String> {
        if self.kind == Kind::Remote {
            return Ok(());
        }
        let ip = match self.bind_address.as_str() {
            "localhost" => IpAddr::V4(Ipv4Addr::LOCALHOST),
            "*" => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            other => other
                .parse()
                .map_err(|_| crate::fl!("tunnel-invalid-address", address = other))?,
        };
        TcpListener::bind((ip, self.bind_port))
            .map(drop)
            .map_err(|e| {
                crate::fl!(
                    "tunnel-port-busy",
                    address = self.bind_address.as_str(),
                    port = self.bind_port,
                    error = e.to_string()
                )
            })
    }
}

pub fn canonical(list: &[Tunnel]) -> String {
    list.iter().map(Tunnel::spec).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_default_to_loopback_and_roundtrip() {
        let list =
            Tunnel::parse_list("L 8080:db.internal:5432, d 1080, R 0.0.0.0:9000:localhost:3000")
                .unwrap();
        assert_eq!(list[0].bind_address, "127.0.0.1");
        assert!(list[0].is_loopback() && list[1].is_loopback());
        assert!(!list[2].is_loopback());
        assert_eq!(
            list[0].args(),
            ["-L".to_string(), "127.0.0.1:8080:db.internal:5432".into()]
        );
        assert_eq!(list[1].args()[1], "127.0.0.1:1080");
        assert_eq!(
            canonical(&list),
            "L 127.0.0.1:8080:db.internal:5432, D 127.0.0.1:1080, R 0.0.0.0:9000:localhost:3000"
        );
        assert_eq!(Tunnel::parse_list(&canonical(&list)).unwrap(), list);
        let v6 = Tunnel::parse("L [::1]:8080:[fd00::2]:80").unwrap();
        assert_eq!(v6.args()[1], "[::1]:8080:[fd00::2]:80");
    }

    #[test]
    fn invalid_specs_and_conflicts_are_rejected() {
        for bad in [
            "8080:h:80",
            "L 0:h:80",
            "L 8080:h",
            "D x",
            "L host:8080:h:80",
            "L 8080:-oX:80",
        ] {
            assert!(Tunnel::parse(bad).is_err(), "{bad}");
        }
        assert!(Tunnel::parse_list("L 8080:a:1, D 8080").is_err());
        // Same port locally and on the server is fine.
        assert!(Tunnel::parse_list("L 8080:a:1, R 8080:b:2").is_ok());
        let busy = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = busy.local_addr().unwrap().port();
        let t = Tunnel::parse(&format!("D {port}")).unwrap();
        assert!(t.check_local_port().is_err());
        drop(busy);
        assert!(t.check_local_port().is_ok());
    }
}
