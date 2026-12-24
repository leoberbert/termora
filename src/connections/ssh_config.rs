// SPDX-License-Identifier: GPL-3.0-only

//! What `~/.ssh/config` gives a host, read without running anything.
//!
//! Only used to show where a session's values come from: OpenSSH applies the
//! file by itself when connecting. A value that depends on something this
//! reader does not evaluate (`Match`, `Include`) is reported as unknown, never
//! guessed.

/// One line of the file, in order.
#[derive(Clone, Debug)]
enum Line {
    Host(Vec<String>),
    /// `true` for `Match all`, the only criterion that needs no evaluation.
    Match(bool),
    Include,
    Option(String, String),
}

#[derive(Clone, Debug, Default)]
pub struct Config(Vec<Line>);

/// A setting of the file for one host.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Value {
    /// The file does not set it.
    #[default]
    Unset,
    Known(String),
    /// Set, or possibly set, by something only OpenSSH evaluates.
    Unknown,
}

impl Value {
    pub fn known(&self) -> Option<&str> {
        match self {
            Self::Known(value) => Some(value),
            _ => None,
        }
    }

    /// OpenSSH keeps the first value it finds.
    fn offer(&mut self, value: Self) {
        if *self == Self::Unset {
            *self = value;
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Inherited {
    /// The host is an alias with its own `Host` entry.
    pub alias: bool,
    pub host_name: Value,
    pub user: Value,
    pub port: Value,
    /// Every key, separated by commas: this option accumulates.
    pub identity_file: Value,
    pub proxy_jump: Value,
    pub keepalive: Value,
    pub connect_timeout: Value,
    /// Names of the options that apply, or may apply, and have no field here.
    pub others: Vec<String>,
}

impl Inherited {
    fn slot(&mut self, key: &str) -> Option<&mut Value> {
        Some(match key {
            "hostname" => &mut self.host_name,
            "user" => &mut self.user,
            "port" => &mut self.port,
            "identityfile" => &mut self.identity_file,
            "proxyjump" => &mut self.proxy_jump,
            "serveraliveinterval" => &mut self.keepalive,
            "connecttimeout" => &mut self.connect_timeout,
            _ => return None,
        })
    }
}

/// Splits `Key value` or `Key=value`. `None` for blanks and comments.
pub fn directive(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let separator = |c: char| c.is_whitespace() || c == '=';
    let (key, value) = line.split_once(separator)?;
    Some((key, value.trim_start_matches(separator)))
}

/// OpenSSH's pattern match: `*` is any text, `?` any character.
fn matches(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|skip| matches(rest, &text[skip..])),
        Some((c, rest)) => text
            .split_first()
            .is_some_and(|(t, text)| (*c == b'?' || c == t) && matches(rest, text)),
    }
}

/// A `Host` line applies if a pattern matches and no negated one does.
fn applies(patterns: &[String], host: &str) -> bool {
    let mut found = false;
    for pattern in patterns {
        match pattern.strip_prefix('!') {
            Some(negated) if matches(negated.as_bytes(), host.as_bytes()) => return false,
            Some(_) => {}
            None => found |= matches(pattern.as_bytes(), host.as_bytes()),
        }
    }
    found
}

impl Config {
    pub fn parse(text: &str) -> Self {
        Self(
            text.lines()
                .filter_map(directive)
                .map(|(key, value)| {
                    let words = shlex::split(value).unwrap_or_else(|| vec![value.to_string()]);
                    match key.to_ascii_lowercase().as_str() {
                        "host" => Line::Host(words),
                        "match" => {
                            Line::Match(matches!(&words[..], [w] if w.eq_ignore_ascii_case("all")))
                        }
                        "include" => Line::Include,
                        _ => Line::Option(key.to_string(), words.join(" ")),
                    }
                })
                .collect(),
        )
    }

    /// Whether other files or conditions may add to what is read here.
    pub fn is_partial(&self) -> bool {
        self.0
            .iter()
            .any(|line| matches!(line, Line::Include | Line::Match(false)))
    }

    pub fn inherited(&self, host: &str) -> Inherited {
        /// Whether the lines being read apply to the host.
        #[derive(PartialEq)]
        enum Scope {
            Yes,
            No,
            Maybe,
        }
        let mut found = Inherited::default();
        let mut scope = Scope::Yes;
        for line in &self.0 {
            match line {
                Line::Host(patterns) => {
                    scope = if applies(patterns, host) {
                        found.alias |= patterns.iter().any(|p| p == host);
                        Scope::Yes
                    } else {
                        Scope::No
                    };
                }
                Line::Match(all) => scope = if *all { Scope::Yes } else { Scope::Maybe },
                _ if scope == Scope::No => {}
                Line::Include => {
                    for value in [
                        &mut found.host_name,
                        &mut found.user,
                        &mut found.port,
                        &mut found.identity_file,
                        &mut found.proxy_jump,
                        &mut found.keepalive,
                        &mut found.connect_timeout,
                    ] {
                        value.offer(Value::Unknown);
                    }
                }
                Line::Option(name, text) => {
                    let key = name.to_ascii_lowercase();
                    let sure = scope == Scope::Yes;
                    let Some(slot) = found.slot(&key) else {
                        if !found.others.iter().any(|o| o.eq_ignore_ascii_case(name)) {
                            found.others.push(name.clone());
                        }
                        continue;
                    };
                    match slot {
                        _ if !sure => slot.offer(Value::Unknown),
                        Value::Known(keys) if key == "identityfile" => {
                            keys.push_str(", ");
                            keys.push_str(text);
                        }
                        _ => slot.offer(Value::Known(if key == "hostname" {
                            text.replace("%h", host).replace("%%", "%")
                        } else {
                            text.clone()
                        })),
                    }
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(value: &str) -> Value {
        Value::Known(value.into())
    }

    #[test]
    fn an_alias_inherits_the_first_value_of_every_entry_that_matches() {
        let config = Config::parse(
            "# comment\nHost web !web-old\n  HostName = \"10.0.0.5\"\n  User deploy\n  IdentityFile ~/.ssh/a\n  ForwardAgent yes\n\
             Host db\n  User other\nHost *\n  User nobody\n  Port 2222\n  IdentityFile ~/.ssh/b\n  forwardagent no\n",
        );
        let web = config.inherited("web");
        assert!(web.alias);
        assert_eq!(web.host_name, known("10.0.0.5"));
        assert_eq!(web.user, known("deploy"));
        assert_eq!(web.port, known("2222"));
        assert_eq!(web.identity_file, known("~/.ssh/a, ~/.ssh/b"));
        assert_eq!(web.proxy_jump, Value::Unset);
        assert_eq!(web.others, ["ForwardAgent"]);
        // An address only gets what the wildcards give, and is no alias.
        let plain = config.inherited("10.0.0.9");
        assert!(!plain.alias);
        assert_eq!(plain.user, known("nobody"));
        assert_eq!(plain.host_name, Value::Unset);
    }

    #[test]
    fn what_only_openssh_can_evaluate_is_not_guessed() {
        let config = Config::parse(
            "Host web\n  User deploy\nMatch exec \"touch /tmp/x\"\n  Port 2200\n  ProxyCommand nc %h\n\
             Host web\n  Port 22\n  Include more.conf\n  ProxyJump gate\n",
        );
        let web = config.inherited("web");
        assert_eq!(web.user, known("deploy"));
        assert_eq!(web.port, Value::Unknown);
        assert_eq!(web.proxy_jump, Value::Unknown);
        assert_eq!(web.others, ["ProxyCommand"]);
        assert!(config.is_partial());
        // An `Include` inside an entry of another host does not reach this one.
        assert_eq!(config.inherited("db").proxy_jump, Value::Unset);
    }

    #[test]
    fn patterns_follow_openssh() {
        let config = Config::parse("Host app-?? !app-99 *.lan\n  HostName %h.example.com\n");
        assert_eq!(
            config.inherited("app-01").host_name,
            known("app-01.example.com")
        );
        assert!(!config.inherited("app-01").alias);
        for other in ["app-1", "app-99", "lan"] {
            assert_eq!(config.inherited(other).host_name, Value::Unset, "{other}");
        }
        assert_ne!(config.inherited("db.lan").host_name, Value::Unset);
    }
}
