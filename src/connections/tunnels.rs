// SPDX-License-Identifier: GPL-3.0-only

//! SSH port forwarding definitions.
//!
//! A session stores its tunnels as one line of comma-separated specs in the
//! OpenSSH syntax prefixed by the kind: `L 8080:db.internal:5432`,
//! `R 9000:localhost:3000`, `D 1080`. Local and dynamic listeners bind to
//! `127.0.0.1` unless an address is given explicitly.

use super::ssh;
use std::net::IpAddr;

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

/// A listen address OpenSSH accepts: an IP, `localhost` or `*`.
pub fn listen_address_ok(address: &str) -> bool {
    address == "localhost" || address == "*" || address.parse::<IpAddr>().is_ok()
}

/// A destination host: a name or address that cannot be read as an option.
pub fn host_ok(host: &str) -> bool {
    ssh::SshTarget {
        host: host.to_string(),
        ..Default::default()
    }
    .validated()
    .is_ok()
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
        if !listen_address_ok(&bind_address) {
            return Err(format!(
                "\"{bind_address}\" is not a listen address (IP, localhost or *)"
            ));
        }
        if let Some((host, _)) = &target
            && !host_ok(host)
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
            if tunnels[..i].iter().any(|b| a.conflicts(b)) {
                return Err(crate::fl!("tunnel-duplicate-port", port = a.bind_port));
            }
        }
        Ok(tunnels)
    }

    /// Both would bind the same port on the same machine: the same address,
    /// or one of them on every address. `-L` and `-D` share this machine;
    /// `-R` binds on the server.
    pub fn conflicts(&self, other: &Self) -> bool {
        let wildcard = |a: &str| matches!(a, "*" | "0.0.0.0" | "::" | "");
        (self.kind == Kind::Remote) == (other.kind == Kind::Remote)
            && self.bind_port == other.bind_port
            && (self.bind_address == other.bind_address
                || wildcard(&self.bind_address)
                || wildcard(&other.bind_address))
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

    /// For listeners on this machine: fails when the port is already taken,
    /// with OpenSSH's wording. Tests use it to see ports taken and released;
    /// the app lets OpenSSH report bind failures in its own words.
    #[cfg(test)]
    pub fn check_local_port(&self) -> Result<(), String> {
        use std::net::{Ipv4Addr, TcpListener};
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
                // OS error texts follow the locale; keep the one OpenSSH prints.
                let reason = if e.kind() == std::io::ErrorKind::AddrInUse {
                    "Address already in use".to_string()
                } else {
                    e.to_string()
                };
                format!("bind [{}]:{}: {reason}", self.bind_address, self.bind_port)
            })
    }
}

pub fn canonical(list: &[Tunnel]) -> String {
    list.iter().map(Tunnel::spec).collect::<Vec<_>>().join(", ")
}

/// Settings in the effective OpenSSH configuration (`ssh -G` output) that
/// would make a tunnel group open ports the app does not show, or detach
/// from the process the app watches. Returns the offending lines.
pub fn unmanaged_settings(effective: &str) -> Vec<String> {
    effective
        .lines()
        .filter(|line| {
            let mut words = line.split_whitespace();
            let key = words.next().unwrap_or_default().to_ascii_lowercase();
            let value = words.next().unwrap_or_default().to_ascii_lowercase();
            matches!(
                key.as_str(),
                "localforward" | "remoteforward" | "dynamicforward"
            ) || (key == "forkafterauthentication" && value == "yes")
        })
        .map(|line| line.trim().to_string())
        .collect()
}

/// Asks OpenSSH for the configuration it would use for `target` (`ssh -G`,
/// which connects nowhere), off the UI thread, and reports what
/// [`unmanaged_settings`] finds in it.
pub fn check_effective_config(
    program: String,
    target: &ssh::SshTarget,
) -> impl Future<Output = Result<Vec<String>, String>> + use<> {
    use cosmic::iced::futures::channel::oneshot;
    let mut args = vec!["-G".to_string()];
    args.extend(target.args(None));
    let (reply, response) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("termora-ssh-config".into())
        .spawn(move || {
            let (program, args) = crate::host::command(&program, &args, &Default::default());
            let result = std::process::Command::new(program)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .map_err(|e| e.to_string())
                .and_then(|out| {
                    if out.status.success() {
                        Ok(unmanaged_settings(&String::from_utf8_lossy(&out.stdout)))
                    } else {
                        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
                    }
                });
            let _ = reply.send(result);
        });
    async move {
        spawned.map_err(|e| e.to_string())?;
        response.await.map_err(|_| "ssh -G stopped".to_string())?
    }
}

/// `address:port` from OpenSSH's "bind [address]:port: Address already in
/// use", or from our own pre-check message.
fn busy_address(details: &str) -> Option<String> {
    let start = details.find("bind [")? + "bind [".len();
    let rest = &details[start..];
    let (address, rest) = rest.split_once("]:")?;
    let port: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!port.is_empty()).then(|| format!("{address}:{port}"))
}

/// A short explanation of why a tunnel group stopped, from OpenSSH's
/// diagnostics. Unknown output gets a generic text: no cause is guessed.
pub fn summary(details: &str) -> String {
    let has = |needle: &str| details.contains(needle);
    // Whichever server of the chain it was: this comes first.
    if has("IDENTIFICATION HAS CHANGED") || has("has changed and you have requested") {
        return crate::fl!("tunnel-error-host-key-changed");
    }
    if has("host key is known") {
        return crate::fl!("tunnel-error-host-key-new");
    }
    // The connection meant to carry this one ended.
    if has("stdio forwarding failed") || has("UNKNOWN port") {
        return crate::fl!("tunnel-error-jump");
    }
    if has("Address already in use") {
        return match busy_address(details) {
            Some(address) => crate::fl!("tunnel-error-port-busy-at", address = address),
            None => crate::fl!("tunnel-error-port-busy"),
        };
    }
    if has("remote port forwarding failed") || has("remote forward failure") {
        crate::fl!("tunnel-error-remote")
    } else if has("Permission denied")
        || has("Too many authentication failures")
        || has("No more authentication methods")
    {
        crate::fl!("tunnel-error-auth")
    } else if has("Connection refused") {
        crate::fl!("tunnel-error-refused")
    } else if has("timed out") {
        crate::fl!("tunnel-error-timeout")
    } else if has("Could not resolve hostname") {
        crate::fl!("tunnel-error-resolve")
    } else if has("Host key verification failed") {
        crate::fl!("tunnel-error-host-key")
    } else {
        crate::fl!("tunnel-error-unknown")
    }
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
        let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = busy.local_addr().unwrap().port();
        let t = Tunnel::parse(&format!("D {port}")).unwrap();
        let error = t.check_local_port().unwrap_err();
        // Our pre-check reads like OpenSSH's own bind failure.
        assert_eq!(
            summary(&error),
            crate::fl!(
                "tunnel-error-port-busy-at",
                address = format!("127.0.0.1:{port}")
            )
        );
        drop(busy);
        assert!(t.check_local_port().is_ok());
    }

    #[test]
    fn conflicts_follow_address_and_side() {
        let t = |s: &str| Tunnel::parse(s).unwrap();
        assert!(
            t("L 8080:a:1").conflicts(&t("D 8080")),
            "same loopback port"
        );
        assert!(
            !t("L 8080:a:1").conflicts(&t("R 8080:a:1")),
            "other machine"
        );
        assert!(!t("L 127.0.0.1:8080:a:1").conflicts(&t("L 127.0.0.2:8080:a:1")));
        assert!(t("L 0.0.0.0:8080:a:1").conflicts(&t("L 127.0.0.2:8080:a:1")));
        assert!(t("D [::]:1080").conflicts(&t("D 127.0.0.1:1080")));
    }

    #[test]
    fn unmanaged_openssh_settings_are_found() {
        let effective = "user leo\nlocalforward [127.0.0.1]:5432 [db]:5432\nexitonforwardfailure no\nforkafterauthentication no\n";
        assert_eq!(
            unmanaged_settings(effective),
            ["localforward [127.0.0.1]:5432 [db]:5432"]
        );
        assert_eq!(
            unmanaged_settings("forkafterauthentication yes\ndynamicforward 1080"),
            ["forkafterauthentication yes", "dynamicforward 1080"]
        );
        assert!(unmanaged_settings("user leo\nport 22").is_empty());
    }

    #[test]
    fn openssh_diagnostics_are_classified_without_guessing() {
        assert_eq!(
            summary(
                "bind [127.0.0.1]:18555: Address already in use\nchannel_setup_fwd_listener_tcpip: cannot listen to port: 18555\nCould not request local forwarding."
            ),
            crate::fl!("tunnel-error-port-busy-at", address = "127.0.0.1:18555")
        );
        assert_eq!(
            summary("Error: remote port forwarding failed for listen port 22"),
            crate::fl!("tunnel-error-remote")
        );
        assert_eq!(
            summary("user@h: Permission denied (publickey)."),
            crate::fl!("tunnel-error-auth")
        );
        assert_eq!(
            summary("ssh: Could not resolve hostname nowhere: Name or service not known"),
            crate::fl!("tunnel-error-resolve")
        );
        assert_eq!(
            summary("Host key verification failed."),
            crate::fl!("tunnel-error-host-key")
        );
        assert_eq!(summary("something odd"), crate::fl!("tunnel-error-unknown"));
    }
}
