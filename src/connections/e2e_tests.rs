// SPDX-License-Identifier: GPL-3.0-only

//! End-to-end checks of tunnels and SFTP against a real, local `sshd`.
//!
//! Ignored by default. They need a disposable server and client setup, given
//! through `TERMORA_E2E_DIR` (see `docs/DEVELOPMENT.md`): an `sshd` on
//! 127.0.0.1:22222 accepting `$DIR/id`, an `ssh` wrapper in `$DIR/bin` that
//! adds an isolated client configuration, an HTTP server on 127.0.0.1:18080
//! serving `$DIR/remote`, and a file `$DIR/remote/a b*c.txt` containing `hello`.
//! Run with `cargo test --release e2e_ -- --ignored --test-threads=1`.

use super::{background, broker::Event, sftp, ssh::SshTarget, tunnels::Tunnel};
use cosmic::iced::futures::{channel::mpsc, executor::block_on};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

fn setup() -> Option<(PathBuf, SshTarget)> {
    let dir = PathBuf::from(std::env::var_os("TERMORA_E2E_DIR")?);
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    // SAFETY: these tests run alone (`--test-threads=1`).
    unsafe { std::env::set_var("PATH", path) };
    let target = SshTarget {
        host: "127.0.0.1".into(),
        port: Some(22222),
        identity_file: dir.join("id").display().to_string(),
        ..SshTarget::default()
    }
    .validated()
    .unwrap();
    Some((dir, target))
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn http_get(mut stream: TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .write_all(b"GET /a%20b%2Ac.txt HTTP/1.0\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

/// Retries until the forwarded port answers.
fn eventually<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = f() {
            return value;
        }
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn tunnel_args(target: &SshTarget, tunnels: &[Tunnel]) -> Vec<String> {
    let mut args = target.args(None);
    let destination = args.split_off(args.len() - 2);
    // Same options as the app's tunnel groups.
    args.extend([
        "-v".into(),
        "-N".into(),
        "-T".into(),
        "-o".into(),
        "ExitOnForwardFailure=yes".into(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        "ControlPath=none".into(),
    ]);
    for t in tunnels {
        args.extend(t.args());
    }
    args.extend(destination);
    args
}

#[test]
#[ignore]
fn e2e_tunnels_forward_and_stop() {
    let Some((_, target)) = setup() else { return };
    let (local, dynamic, remote) = (free_port(), free_port(), free_port());
    let tunnels = Tunnel::parse_list(&format!(
        "L {local}:127.0.0.1:18080, D {dynamic}, R {remote}:127.0.0.1:18080"
    ))
    .unwrap();
    for t in &tunnels {
        t.check_local_port().unwrap();
    }
    let (tx, mut rx) = mpsc::unbounded();
    let started = Instant::now();
    let pid = background::spawn(
        1,
        "ssh",
        &tunnel_args(&target, &tunnels),
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(1, 0)),
    )
    .unwrap();

    // Ready is reported once every forwarding, the remote one included, is
    // up: no retries are needed after it.
    assert_eq!(eventually(|| rx.try_recv().ok()), Event::Ready(1));
    println!("tunnel ready after {:?}", started.elapsed());
    // -L
    let body = http_get(TcpStream::connect(("127.0.0.1", local)).unwrap());
    assert!(body.starts_with("HTTP/1.0 200"), "{body:?}");
    // The listener is taken now: a second start must be refused.
    assert!(tunnels[0].check_local_port().is_err());
    // -D: SOCKS5 CONNECT 127.0.0.1:18080
    let mut socks = TcpStream::connect(("127.0.0.1", dynamic)).unwrap();
    socks.write_all(&[5, 1, 0]).unwrap();
    let mut reply = [0u8; 2];
    socks.read_exact(&mut reply).unwrap();
    assert_eq!(reply, [5, 0]);
    socks
        .write_all(&[5, 1, 0, 1, 127, 0, 0, 1, 0x46, 0xa0])
        .unwrap();
    let mut reply = [0u8; 10];
    socks.read_exact(&mut reply).unwrap();
    assert_eq!(reply[1], 0, "SOCKS connect failed");
    assert!(http_get(socks).contains("hello"));
    // -R (the server is this machine, so its listener is reachable here)
    assert!(http_get(TcpStream::connect(("127.0.0.1", remote)).unwrap()).contains("hello"));

    background::stop(pid);
    let event = eventually(|| rx.try_recv().ok());
    assert!(matches!(event, Event::Exited { id: 1, .. }));
    assert!(tunnels[0].check_local_port().is_ok(), "port released");
}

#[test]
#[ignore]
fn e2e_tunnel_conflict_fails_instead_of_half_working() {
    let Some((_, target)) = setup() else { return };
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    // Bypass the pre-check: OpenSSH itself must refuse (ExitOnForwardFailure).
    let tunnels = Tunnel::parse_list(&format!("L {port}:127.0.0.1:18080")).unwrap();
    let (tx, mut rx) = mpsc::unbounded();
    background::spawn(
        2,
        "ssh",
        &tunnel_args(&target, &tunnels),
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(0, 0)),
    )
    .unwrap();
    // Never reported ready: the first event is the exit.
    let event = eventually(|| rx.try_recv().ok());
    let Event::Exited {
        success, message, ..
    } = event
    else {
        panic!("{event:?}")
    };
    assert!(!success);
    assert_eq!(
        super::tunnels::summary(&message),
        crate::fl!(
            "tunnel-error-port-busy-at",
            address = format!("127.0.0.1:{port}")
        ),
        "{message}"
    );
    // The -v trace stays out of the details shown to the user.
    assert!(!message.contains("debug1"), "{message}");
}

#[test]
#[ignore]
fn e2e_remote_forward_refused_is_reported() {
    let Some((_, target)) = setup() else { return };
    // The test server's own port is taken on the server side.
    let port = target.port.unwrap_or(22);
    let tunnels = Tunnel::parse_list(&format!("R {port}:127.0.0.1:18080")).unwrap();
    let (tx, mut rx) = mpsc::unbounded();
    background::spawn(
        4,
        "ssh",
        &tunnel_args(&target, &tunnels),
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(1, 0)),
    )
    .unwrap();
    let event = eventually(|| rx.try_recv().ok());
    let Event::Exited { message, .. } = event else {
        panic!("{event:?}")
    };
    assert_eq!(
        super::tunnels::summary(&message),
        crate::fl!("tunnel-error-remote"),
        "{message}"
    );
}

/// Waits for the next event, failing after 10 s.
fn next_event(rx: &mut mpsc::UnboundedReceiver<Event>) -> Event {
    eventually(|| rx.try_recv().ok())
}

/// No process is left in the group `pid` led.
fn group_gone(pid: u32) -> bool {
    // SAFETY: signal 0 only checks for existence.
    unsafe { libc::kill(-(pid as i32), 0) != 0 }
}

#[test]
#[ignore]
fn e2e_jump_host_ready_means_the_destination_and_stop_ends_the_chain() {
    let Some((_, target)) = setup() else { return };
    // Through the test server to itself, under another name (OpenSSH
    // refuses a jump to the same name as the destination).
    let target = SshTarget {
        host: "localhost".into(),
        proxy_jump: "127.0.0.1:22222".into(),
        ..target
    };
    let local = free_port();
    let tunnels = Tunnel::parse_list(&format!("L {local}:127.0.0.1:18080")).unwrap();
    let mut args = tunnel_args(&target, &tunnels);
    let at = args.len() - 2;
    args.splice(
        at..at,
        ["-o".into(), "HostKeyAlias=[127.0.0.1]:22222".into()],
    );
    let (tx, mut rx) = mpsc::unbounded();
    let pid = background::spawn(
        5,
        "ssh",
        &args,
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(0, 1)),
    )
    .unwrap();
    assert_eq!(next_event(&mut rx), Event::Ready(5));
    // Ready only after the destination's own listener is up.
    assert!(http_get(TcpStream::connect(("127.0.0.1", local)).unwrap()).contains("hello"));
    background::stop(pid);
    assert!(matches!(next_event(&mut rx), Event::Exited { id: 5, .. }));
    eventually(|| group_gone(pid).then_some(()));
    assert!(
        TcpListener::bind(("127.0.0.1", local)).is_ok(),
        "port released"
    );
}

#[test]
#[ignore]
fn e2e_rejected_login_is_reported_as_an_authentication_failure() {
    let Some((_, target)) = setup() else { return };
    // A user the server does not have: every key is refused.
    let target = SshTarget {
        user: "termora-no-such-user".into(),
        ..target
    };
    let tunnels = Tunnel::parse_list(&format!("D {}", free_port())).unwrap();
    let (tx, mut rx) = mpsc::unbounded();
    let env = HashMap::from([("SSH_ASKPASS_REQUIRE".to_string(), "never".to_string())]);
    background::spawn(
        6,
        "ssh",
        &tunnel_args(&target, &tunnels),
        &env,
        tx,
        Some(background::Readiness::new(0, 0)),
    )
    .unwrap();
    let Event::Exited { message, .. } = next_event(&mut rx) else {
        panic!("never ready without a login")
    };
    assert_eq!(
        super::tunnels::summary(&message),
        crate::fl!("tunnel-error-auth"),
        "{message}"
    );
}

#[test]
#[ignore]
fn e2e_unknown_host_key_is_reported_and_not_accepted() {
    let Some((_, target)) = setup() else { return };
    let tunnels = Tunnel::parse_list(&format!("D {}", free_port())).unwrap();
    let mut args = tunnel_args(&target, &tunnels);
    let at = args.len() - 2;
    // A name with no known_hosts entry, under strict checking (the fixture's).
    args.splice(
        at..at,
        ["-o".into(), "HostKeyAlias=termora-unknown-host".into()],
    );
    let (tx, mut rx) = mpsc::unbounded();
    background::spawn(
        8,
        "ssh",
        &args,
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(0, 0)),
    )
    .unwrap();
    let Event::Exited { message, .. } = next_event(&mut rx) else {
        panic!("never ready with an unverified server")
    };
    assert_eq!(
        super::tunnels::summary(&message),
        crate::fl!("tunnel-error-host-key"),
        "{message}"
    );
}

#[test]
#[ignore]
fn e2e_forwardings_from_the_ssh_config_are_found_before_starting() {
    let Some((dir, target)) = setup() else { return };
    let tmp = std::env::temp_dir().join(format!("termora-e2e-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let config = tmp.join("config");
    let base = std::fs::read_to_string(dir.join("ssh_config")).unwrap();
    std::fs::write(
        &config,
        format!("{base}\n  LocalForward 15555 127.0.0.1:80\n"),
    )
    .unwrap();
    let wrapper = tmp.join("ssh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec /usr/bin/ssh -F {} \"$@\"\n",
            config.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let found = block_on(super::tunnels::check_effective_config(
        wrapper.display().to_string(),
        &target,
    ))
    .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("localforward"), "{found:?}");
    // The plain fixture configuration has none.
    assert!(
        block_on(super::tunnels::check_effective_config(
            "ssh".into(),
            &target
        ))
        .unwrap()
        .is_empty()
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
#[ignore]
fn e2e_ipv6_loopback_forward() {
    let Some((_, target)) = setup() else { return };
    let Ok(probe) = TcpListener::bind("[::1]:0") else {
        println!("IPv6 loopback unavailable: skipped");
        return;
    };
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let tunnels = Tunnel::parse_list(&format!("L [::1]:{port}:127.0.0.1:18080")).unwrap();
    assert!(tunnels[0].is_loopback());
    let (tx, mut rx) = mpsc::unbounded();
    let pid = background::spawn(
        7,
        "ssh",
        &tunnel_args(&target, &tunnels),
        &HashMap::new(),
        tx,
        Some(background::Readiness::new(0, 0)),
    )
    .unwrap();
    assert_eq!(next_event(&mut rx), Event::Ready(7));
    assert!(http_get(TcpStream::connect(("::1", port)).unwrap()).contains("hello"));
    background::stop(pid);
    assert!(matches!(next_event(&mut rx), Event::Exited { id: 7, .. }));
}

#[test]
#[ignore]
fn e2e_sftp_browse_edit_and_transfer() {
    let Some((dir, target)) = setup() else { return };
    let control = std::env::temp_dir().join(format!("termora-e2e-{}.sock", std::process::id()));
    let (tx, mut rx) = mpsc::unbounded();
    let started = Instant::now();
    let pid = background::spawn(
        3,
        "ssh",
        &sftp::master_args(&target, &control, None),
        &HashMap::new(),
        tx,
        None,
    )
    .unwrap();
    eventually(|| control.exists().then_some(()));
    println!("control connection ready after {:?}", started.elapsed());
    let args = sftp::batch_args(&target, &control);
    let remote = dir.join("remote").display().to_string();
    let run = |commands: String| block_on(sftp::run(args.clone(), commands));

    let timed = Instant::now();
    let out = run(format!("cd {}\npwd\nls -la\n", sftp::quote(&remote))).unwrap();
    println!("listing over the control connection: {:?}", timed.elapsed());
    assert!(out.contains(&format!("Remote working directory: {remote}")));
    let names: Vec<_> = sftp::parse_listing(&out)
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert!(
        names.contains(&"a b*c.txt".to_string()) && names.contains(&"sub dir".to_string()),
        "{names:?}"
    );

    let weird = sftp::join(&remote, "a b*c.txt");
    // A name the pattern `a b*c.txt` would also match: must stay untouched.
    std::fs::write(dir.join("remote/a bXc.txt"), "decoy").unwrap();
    let renamed = sftp::join(&remote, "re \"named\" [1].txt");
    let new_dir = sftp::join(&remote, "new dir");
    run(format!(
        "mkdir {}\nrename {} {}\nchmod 600 {}\n",
        sftp::quote(&new_dir),
        sftp::quote(&weird),
        sftp::quote(&renamed),
        sftp::quote(&renamed)
    ))
    .unwrap();
    assert!(dir.join("remote/new dir").is_dir());
    assert_eq!(
        std::fs::read_to_string(dir.join("remote/a bXc.txt")).unwrap(),
        "decoy"
    );
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(dir.join("remote/re \"named\" [1].txt"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    // Errors come back as messages, nothing is executed.
    assert!(
        run(format!(
            "rmdir {}\n",
            sftp::quote(&sftp::join(&remote, "missing"))
        ))
        .is_err()
    );

    // Download and upload through quoted paths, as the browser does.
    let local = std::env::temp_dir().join(format!("termora-e2e-get-{}", std::process::id()));
    let transfer = sftp::start_transfer(
        args.clone(),
        format!(
            "get {} {}\n",
            sftp::quote(&renamed),
            sftp::quote(&local.to_string_lossy())
        ),
        Some(local.clone()),
    )
    .unwrap();
    block_on(transfer.done).unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&local).unwrap(), "hello");
    let up = sftp::join(&remote, "uploaded copy.txt");
    let transfer = sftp::start_transfer(
        args.clone(),
        format!(
            "put {} {}\n",
            sftp::quote(&local.to_string_lossy()),
            sftp::quote(&up)
        ),
        None,
    )
    .unwrap();
    block_on(transfer.done).unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("remote/uploaded copy.txt")).unwrap(),
        "hello"
    );

    // Large download: measure throughput, then cancel another one mid-way.
    let big = sftp::join(&remote, "big.bin");
    let size = std::fs::metadata(dir.join("remote/big.bin")).unwrap().len();
    let timed = Instant::now();
    let transfer = sftp::start_transfer(
        args.clone(),
        format!(
            "get {} {}\n",
            sftp::quote(&big),
            sftp::quote(&local.to_string_lossy())
        ),
        Some(local.clone()),
    )
    .unwrap();
    block_on(transfer.done).unwrap().unwrap();
    let elapsed = timed.elapsed();
    println!(
        "download of {size} bytes: {elapsed:?} ({:.0} MiB/s)",
        size as f64 / 1048576.0 / elapsed.as_secs_f64()
    );
    assert_eq!(std::fs::metadata(&local).unwrap().len(), size);
    let transfer = sftp::start_transfer(
        args.clone(),
        format!(
            "get {} {}\n",
            sftp::quote(&big),
            sftp::quote(&local.to_string_lossy())
        ),
        Some(local.clone()),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    background::stop(transfer.pid);
    assert!(
        block_on(transfer.done).unwrap().is_err(),
        "cancelled transfer reports failure"
    );
    assert!(!local.exists(), "a partial download is not left behind");

    // Clean up the remote changes and the control connection.
    run(format!(
        "rename {} {}\nrmdir {}\nrm {}\n",
        sftp::quote(&renamed),
        sftp::quote(&weird),
        sftp::quote(&new_dir),
        sftp::quote(&up)
    ))
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("remote/a bXc.txt")).unwrap(),
        "decoy"
    );
    std::fs::remove_file(dir.join("remote/a bXc.txt")).unwrap();
    let _ = std::fs::remove_file(&local);
    background::stop(pid);
    assert!(matches!(
        eventually(|| rx.try_recv().ok()),
        Event::Exited { id: 3, .. }
    ));
    let _ = std::fs::remove_file(&control);
}
