// SPDX-License-Identifier: GPL-3.0-only

//! OpenSSH client invocation.
//!
//! Termora does not implement SSH: it runs the system `ssh` in the terminal's
//! PTY. Every saved value is validated and passed as its own argv element, so
//! nothing reaches a shell. Host key verification, `known_hosts`, the agent and
//! `~/.ssh/config` stay under OpenSSH's control.

use std::path::Path;

/// Upper bound for keepalive and connect timeout values, in seconds.
pub const MAX_SECONDS: u32 = 3600;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum AuthMethod {
    /// Whatever OpenSSH and the user's configuration choose (agent, keys, password...).
    #[default]
    Auto,
    PublicKey,
    Password,
}

impl AuthMethod {
    pub const ALL: [Self; 3] = [Self::Auto, Self::PublicKey, Self::Password];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PublicKey => "publickey",
            Self::Password => "password",
        }
    }

    /// Unknown values (e.g. written by a newer version) fall back to `Auto`.
    pub fn parse(value: &str) -> Self {
        match value {
            "publickey" => Self::PublicKey,
            "password" => Self::Password,
            _ => Self::Auto,
        }
    }
}

/// The OpenSSH program a terminal runs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Client {
    /// `ssh`: a remote shell.
    #[default]
    Shell,
    /// `sftp`: its own prompt, with `get`, `put`, `ls`...
    Sftp,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub struct SshTarget {
    pub host: String,
    pub port: Option<u16>,
    pub user: String,
    pub auth: AuthMethod,
    pub identity_file: String,
    /// Comma-separated `[user@]host[:port]` hops, as accepted by `ssh -J`.
    pub proxy_jump: String,
    /// `ServerAliveInterval`, seconds.
    pub keepalive: Option<u32>,
    /// `ConnectTimeout`, seconds.
    pub connect_timeout: Option<u32>,
}

fn host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && !host.starts_with('-')
        && host.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%' | '[' | ']')
        })
}

fn user_ok(user: &str) -> bool {
    user.len() <= 255
        && !user.starts_with('-')
        && !user.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn hop_ok(hop: &str) -> bool {
    match hop.rsplit_once('@') {
        Some((user, host)) => !user.is_empty() && user_ok(user) && host_ok(host),
        None => host_ok(hop),
    }
}

/// The target field a validation error is about, so editors can point at it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetField {
    Host,
    User,
    Port,
    IdentityFile,
    ProxyJump,
    Keepalive,
    Timeout,
}

/// A rejected target: which field and a localized explanation.
#[derive(Clone, Debug)]
pub struct Invalid {
    pub field: TargetField,
    pub message: String,
}

impl SshTarget {
    /// Trims the fields and rejects values OpenSSH could read as options or
    /// that cannot be a host, user, path or hop list.
    pub fn validated(&self) -> Result<Self, Invalid> {
        let invalid = |field, message| Err(Invalid { field, message });
        let host = self.host.trim().to_string();
        if !host_ok(&host) {
            return invalid(TargetField::Host, crate::fl!("ssh-invalid-host"));
        }
        let user = self.user.trim().to_string();
        if !user_ok(&user) {
            return invalid(TargetField::User, crate::fl!("ssh-invalid-user"));
        }
        if self.port == Some(0) {
            return invalid(TargetField::Port, crate::fl!("ssh-invalid-port"));
        }
        let identity_file = self.identity_file.trim().to_string();
        if identity_file.len() > 4096 || identity_file.chars().any(char::is_control) {
            return invalid(
                TargetField::IdentityFile,
                crate::fl!("ssh-invalid-identity"),
            );
        }
        let proxy_jump = self
            .proxy_jump
            .split(',')
            .map(str::trim)
            .filter(|hop| !hop.is_empty())
            .collect::<Vec<_>>();
        if let Some(hop) = proxy_jump.iter().find(|hop| !hop_ok(hop)) {
            return invalid(
                TargetField::ProxyJump,
                crate::fl!("ssh-invalid-jump", hop = hop.to_string()),
            );
        }
        for (field, value) in [
            (TargetField::Keepalive, self.keepalive),
            (TargetField::Timeout, self.connect_timeout),
        ] {
            if value.is_some_and(|v| v == 0 || v > MAX_SECONDS) {
                return invalid(field, crate::fl!("ssh-invalid-seconds", max = MAX_SECONDS));
            }
        }
        Ok(Self {
            host,
            port: self.port,
            user,
            auth: self.auth,
            identity_file,
            proxy_jump: proxy_jump.join(","),
            keepalive: self.keepalive,
            connect_timeout: self.connect_timeout,
        })
    }

    /// `user@host:port`, omitting the parts OpenSSH would default.
    pub fn display(&self) -> String {
        let mut text = String::new();
        if !self.user.is_empty() {
            text.push_str(&self.user);
            text.push('@');
        }
        text.push_str(&self.host);
        if let Some(port) = self.port.filter(|p| *p != 22) {
            text.push(':');
            text.push_str(&port.to_string());
        }
        text
    }

    /// Arguments for `ssh`. `local_command` is run by OpenSSH on this machine
    /// once the connection is established; `%` must already be escaped.
    ///
    /// The target must come from [`SshTarget::validated`].
    pub fn args(&self, local_command: Option<&str>) -> Vec<String> {
        let mut args = Vec::with_capacity(20);
        let mut option = |name: &str, value: &str| {
            args.push("-o".to_string());
            args.push(format!("{name}={value}"));
        };
        if let Some(port) = self.port {
            option("Port", &port.to_string());
        }
        if !self.user.is_empty() {
            option("User", &self.user);
        }
        match self.auth {
            AuthMethod::Auto => {}
            AuthMethod::PublicKey => option("PreferredAuthentications", "publickey"),
            AuthMethod::Password => {
                option("PreferredAuthentications", "keyboard-interactive,password");
            }
        }
        if let Some(seconds) = self.keepalive {
            option("ServerAliveInterval", &seconds.to_string());
        }
        if let Some(seconds) = self.connect_timeout {
            option("ConnectTimeout", &seconds.to_string());
        }
        if let Some(command) = local_command {
            option("PermitLocalCommand", "yes");
            option("LocalCommand", command);
        }
        if !self.identity_file.is_empty() {
            args.push("-i".into());
            args.push(self.identity_file.clone());
            args.push("-o".into());
            args.push("IdentitiesOnly=yes".into());
        }
        if !self.proxy_jump.is_empty() {
            args.push("-J".into());
            args.push(self.proxy_jump.clone());
        }
        // Everything after `--` is the destination, never an option.
        args.push("--".into());
        args.push(self.host.clone());
        args
    }

    /// Arguments for the `ssh` of a terminal, which others may join at the
    /// socket `control` for as long as it runs.
    pub fn shared_args(&self, local_command: Option<&str>, control: &Path) -> Vec<String> {
        let mut args = self.args(local_command);
        let destination = args.split_off(args.len() - 2);
        args.extend([
            "-M".into(),
            "-S".into(),
            control.to_string_lossy().into_owned(),
            "-o".into(),
            "ControlPersist=no".into(),
        ]);
        args.extend(destination);
        args
    }

    /// Arguments for an interactive `sftp`, which takes the same options as
    /// `ssh` but reads what follows a colon in the destination as a path.
    /// It turns `LocalCommand` off, so there is no hook to pass.
    pub fn sftp_args(&self) -> Vec<String> {
        let mut args = self.args(None);
        if let Some(host) = args.last_mut()
            && host.contains(':')
            && !host.starts_with('[')
        {
            *host = format!("[{host}]");
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str) -> SshTarget {
        SshTarget {
            host: host.into(),
            ..SshTarget::default()
        }
    }

    #[test]
    fn options_cannot_be_injected_through_fields() {
        for host in [
            "-oProxyCommand=touch /tmp/x",
            "a b",
            "host;id",
            "$(id)",
            "",
            "h\nx",
        ] {
            assert!(target(host).validated().is_err(), "{host:?}");
        }
        let mut t = target("example.com");
        t.user = "-oProxyCommand=x".into();
        assert!(t.validated().is_err());
        t.user = "root".into();
        t.proxy_jump = "bastion, -oProxyCommand=x".into();
        assert!(t.validated().is_err());
        t.proxy_jump = "ops@bastion:2222 , [fd00::1]:22".into();
        assert_eq!(
            t.validated().unwrap().proxy_jump,
            "ops@bastion:2222,[fd00::1]:22"
        );
        t.keepalive = Some(0);
        assert!(t.validated().is_err());
        t.keepalive = Some(30);
        t.port = Some(0);
        assert!(t.validated().is_err());
    }

    #[test]
    fn args_keep_values_separate_and_end_with_destination() {
        let t = SshTarget {
            host: " db.internal ".into(),
            port: Some(2222),
            user: "deploy".into(),
            auth: AuthMethod::PublicKey,
            identity_file: "~/.ssh/id with space".into(),
            proxy_jump: "jump".into(),
            keepalive: Some(15),
            connect_timeout: Some(5),
        }
        .validated()
        .unwrap();
        let args = t.args(Some("exec 'x' --hook"));
        assert_eq!(args[args.len() - 2..], ["--", "db.internal"]);
        let pairs: Vec<_> = args
            .windows(2)
            .map(|w| (w[0].as_str(), w[1].as_str()))
            .collect();
        for expected in [
            ("-o", "Port=2222"),
            ("-o", "User=deploy"),
            ("-o", "PreferredAuthentications=publickey"),
            ("-o", "ServerAliveInterval=15"),
            ("-o", "ConnectTimeout=5"),
            ("-o", "LocalCommand=exec 'x' --hook"),
            ("-i", "~/.ssh/id with space"),
            ("-J", "jump"),
        ] {
            assert!(pairs.contains(&expected), "{expected:?} in {args:?}");
        }
        assert_eq!(t.display(), "deploy@db.internal:2222");
        // No host key or known_hosts option is ever added.
        assert!(
            !args
                .iter()
                .any(|a| a.contains("HostKey") || a.contains("KnownHosts"))
        );
    }

    #[test]
    fn sftp_never_reads_an_ipv6_address_as_a_path() {
        let args = |host| target(host).validated().unwrap().sftp_args();
        assert_eq!(args("fd00::1"), ["--", "[fd00::1]"]);
        assert_eq!(args("[fd00::1]"), ["--", "[fd00::1]"]);
        assert_eq!(args("db.internal"), ["--", "db.internal"]);
    }

    #[test]
    fn auto_auth_adds_nothing() {
        let args = target("h").validated().unwrap().args(None);
        assert_eq!(args, ["--", "h"]);
    }
}
