// SPDX-License-Identifier: GPL-3.0-only

//! The two short-lived modes in which OpenSSH re-executes this binary.
//!
//! They run before any UI, configuration or localization is loaded and exit
//! immediately; see [`super::broker`] for the protocol.

use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::unix::{io::AsRawFd, net::UnixStream},
    time::Duration,
};

/// Per-connection token, set in the environment of the `ssh` process.
pub const TOKEN_ENV: &str = "TERMORA_SSH_TOKEN";
/// Path of the broker socket, set alongside [`TOKEN_ENV`].
pub const BROKER_ENV: &str = "TERMORA_SSH_BROKER";
/// Argument used in the `LocalCommand` hook.
pub const ESTABLISHED_FLAG: &str = "--ssh-established";

/// `LocalCommand` that reports an established connection. OpenSSH runs it with
/// the user's shell after expanding `%` tokens, so both are escaped.
pub fn established_command(exe: &OsStr) -> Option<String> {
    let exe = exe.to_str()?;
    let quoted = shlex::try_quote(exe).ok()?;
    Some(format!("exec {quoted} {ESTABLISHED_FLAG}").replace('%', "%%"))
}

/// Runs a helper mode when this process was started as one.
pub fn dispatch() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(OsStr::new(ESTABLISHED_FLAG)) {
        if let Some(token) = env_token() {
            let _ = request(&format!("ESTABLISHED {token}\n"));
        }
        return Some(0);
    }
    // OpenSSH runs $SSH_ASKPASS with the prompt as the only argument.
    if std::env::var_os(TOKEN_ENV).is_some()
        && std::env::var_os("SSH_ASKPASS_REQUIRE").is_some()
        && args.next().is_none()
    {
        return Some(askpass(first.unwrap_or_default()));
    }
    None
}

fn env_token() -> Option<String> {
    let token = std::env::var(TOKEN_ENV).ok()?;
    token
        .bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then_some(token)
}

fn request(line: &str) -> io::Result<String> {
    let path = std::env::var_os(BROKER_ENV).ok_or_else(|| io::Error::other("no broker"))?;
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(line.as_bytes())?;
    let mut reply = String::new();
    stream.take(4096).read_to_string(&mut reply)?;
    Ok(reply)
}

#[derive(Debug, Eq, PartialEq)]
enum Prompt {
    /// A password or key passphrase: may be answered with the stored secret.
    Secret,
    /// A yes/no question such as an unknown host key.
    Question,
    /// Anything else, e.g. a one-time code.
    Hidden,
}

fn classify(prompt: &str) -> Prompt {
    let lower = prompt.trim().to_lowercase();
    if lower.contains("(yes/no") {
        Prompt::Question
    } else if lower.ends_with("password:") || lower.starts_with("enter passphrase for") {
        Prompt::Secret
    } else {
        Prompt::Hidden
    }
}

fn askpass(prompt: OsString) -> i32 {
    let prompt = prompt.to_string_lossy();
    let mut stdout = io::stdout();
    // OpenSSH sets SSH_ASKPASS_PROMPT for messages that only need acknowledgment
    // ("none") or a yes/no answer through the exit code ("confirm").
    match std::env::var("SSH_ASKPASS_PROMPT").as_deref() {
        Ok("none") => {
            let _ = tty_message(&prompt);
            return 0;
        }
        Ok("confirm") => {
            return match tty_read(&format!("{} [y/N] ", prompt.trim_end()), true) {
                Ok(Some(answer)) if answer.trim().eq_ignore_ascii_case("y") => 0,
                _ => 1,
            };
        }
        _ => {}
    }
    let kind = classify(&prompt);
    if kind == Prompt::Secret
        && let Some(token) = env_token()
    {
        // SAFETY: getppid has no preconditions.
        let parent = unsafe { libc::getppid() };
        if let Ok(reply) = request(&format!("ASK {token} {parent}\n")) {
            let mut reply = reply.into_bytes();
            let answered = reply.starts_with(b"SECRET ") && reply.ends_with(b"\n");
            if answered {
                let ok = stdout.write_all(&reply[7..]).and_then(|()| stdout.flush());
                reply.iter_mut().for_each(|b| *b = 0);
                std::hint::black_box(&reply);
                return if ok.is_ok() { 0 } else { 1 };
            }
        }
    }
    if crate::host::flatpak_id().is_some() {
        return crate::host::ASK_ON_HOST;
    }
    match tty_read(&prompt, kind == Prompt::Question) {
        Ok(Some(mut answer)) => {
            answer.push('\n');
            let ok = stdout
                .write_all(answer.as_bytes())
                .and_then(|()| stdout.flush());
            let mut bytes = answer.into_bytes();
            bytes.iter_mut().for_each(|b| *b = 0);
            std::hint::black_box(&bytes);
            if ok.is_ok() { 0 } else { 1 }
        }
        _ => 1,
    }
}

fn tty_message(text: &str) -> io::Result<()> {
    let mut tty = File::options().write(true).open("/dev/tty")?;
    writeln!(tty, "{}\r", text.trim_end())
}

/// Restores the terminal mode when the prompt ends, however it ends.
struct RawMode {
    fd: i32,
    saved: libc::termios,
}

impl RawMode {
    fn enter(fd: i32) -> io::Result<Self> {
        // SAFETY: zeroed termios is a valid out-parameter for tcgetattr.
        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: fd is an open terminal; `saved` is a valid termios.
        if unsafe { libc::tcgetattr(fd, &raw mut saved) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut raw = saved;
        // Read byte by byte without echo; Ctrl-C arrives as a byte, so the
        // prompt can restore the terminal instead of being killed mid-way.
        raw.c_lflag &= !(libc::ECHO | libc::ICANON | libc::ISIG);
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        // SAFETY: as above.
        if unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &raw const raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd, saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // SAFETY: restores the attributes read in `enter` on the same fd.
        unsafe { libc::tcsetattr(self.fd, libc::TCSAFLUSH, &raw const self.saved) };
    }
}

/// Reads one line from the controlling terminal. `None` when cancelled.
fn tty_read(prompt: &str, echo: bool) -> io::Result<Option<String>> {
    let mut tty = File::options().read(true).write(true).open("/dev/tty")?;
    tty.write_all(prompt.as_bytes())?;
    let mode = RawMode::enter(tty.as_raw_fd())?;
    let mut line: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    let result = loop {
        if tty.read(&mut byte)? == 0 {
            break None;
        }
        match byte[0] {
            b'\r' | b'\n' => break Some(()),
            // Ctrl-C, or Ctrl-D on an empty line.
            0x03 => break None,
            0x04 if line.is_empty() => break None,
            0x7f | 0x08 => {
                if line.pop().is_some() && echo {
                    tty.write_all(b"\x08 \x08")?;
                }
            }
            // Ctrl-U
            0x15 => {
                if echo {
                    for _ in 0..line.len() {
                        tty.write_all(b"\x08 \x08")?;
                    }
                }
                line.iter_mut().for_each(|b| *b = 0);
                line.clear();
            }
            b if b >= 0x20 || b == b'\t' => {
                line.push(b);
                if echo {
                    tty.write_all(&byte)?;
                }
            }
            _ => {}
        }
    };
    drop(mode);
    tty.write_all(b"\r\n")?;
    let answer = result.map(|()| String::from_utf8_lossy(&line).into_owned());
    line.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&line);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_are_classified_conservatively() {
        assert_eq!(classify("deploy@db's password: "), Prompt::Secret);
        assert_eq!(classify("Password:"), Prompt::Secret);
        assert_eq!(
            classify("Enter passphrase for key '/home/u/.ssh/id_ed25519': "),
            Prompt::Secret
        );
        assert_eq!(
            classify("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
            Prompt::Question
        );
        assert_eq!(classify("Verification code: "), Prompt::Hidden);
        assert_eq!(classify("Password expired, new password? "), Prompt::Hidden);
    }

    #[test]
    fn local_command_quotes_the_path_and_escapes_tokens() {
        let command = established_command(OsStr::new("/opt/my apps/100%/termora")).unwrap();
        assert_eq!(
            command,
            "exec '/opt/my apps/100%%/termora' --ssh-established"
        );
    }
}
