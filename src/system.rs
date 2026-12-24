// SPDX-License-Identifier: GPL-3.0-only

//! What the status bar tells about the computer behind the active tab:
//! distribution, processor, memory and disk. For a local terminal that is this
//! computer; for an SSH one, the server, asked over the connection of the tab.

use crate::connections::ssh::SshTarget;
use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::{
    ffi::CString,
    fs,
    io::{Read, Write},
    mem::MaybeUninit,
    os::unix::ffi::OsStringExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Time between the first two readings, which the processor usage needs.
const FIRST: Duration = Duration::from_millis(700);
/// Time between readings after that.
const INTERVAL: Duration = Duration::from_secs(5);
/// Points the processor or memory usage has to move to be shown again: every
/// report redraws the window, and an idle computer always moves a little.
const STEP: u8 = 3;
/// A server that takes longer is not answering.
const REMOTE_TIMEOUT: Duration = Duration::from_secs(10);
/// Failures in a row before leaving a server alone: it may allow no second
/// channel, or run no commands.
const REMOTE_FAILURES: u32 = 3;
/// Longest distribution name shown.
const NAME_MAX: usize = 32;
/// Starts what the server answers, after anything its shell prints by itself.
const MARKER: &str = "termora-system-v1";

/// Read by `sh` on the server. It only reads, and leaves nothing running.
const SCRIPT: &str = "\
LC_ALL=C; export LC_ALL
echo termora-system-v1
cat /etc/os-release 2>/dev/null || cat /usr/lib/os-release 2>/dev/null
echo @@
head -n 1 /proc/stat 2>/dev/null
echo @@
cat /proc/meminfo 2>/dev/null
echo @@
df -Pk / 2>/dev/null
";

/// Whose usage to read.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Source {
    Local,
    /// The server of a connection, with the arguments for `ssh`.
    Remote(u64, Vec<String>),
}

impl Source {
    /// The connection it belongs to; none for this computer.
    pub fn connection(&self) -> Option<u64> {
        match self {
            Self::Local => None,
            Self::Remote(id, _) => Some(*id),
        }
    }
}

/// Whole percentages, as shown; what could not be read is left out.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub distribution: Option<String>,
    pub cpu: Option<u8>,
    pub memory: Option<u8>,
    pub disk: Option<u8>,
}

impl Report {
    /// Whether it is worth replacing `shown`.
    fn differs(&self, shown: &Self) -> bool {
        let moved = |now: Option<u8>, shown: Option<u8>| match (now, shown) {
            (Some(now), Some(shown)) => now.abs_diff(shown) >= STEP,
            _ => now != shown,
        };
        self.distribution != shown.distribution
            || self.disk != shown.disk
            || moved(self.cpu, shown.cpu)
            || moved(self.memory, shown.memory)
    }
}

/// One reading. The processor counts time since the boot.
#[derive(Debug, Default, PartialEq)]
struct Sample {
    distribution: Option<String>,
    cpu: Option<CpuTimes>,
    memory: Option<u8>,
    disk: Option<u8>,
}

/// Arguments of an `ssh` that runs `sh` over the connection a tab keeps at
/// `control`. Without that connection it fails: it never makes one of its own.
pub fn remote_args(target: &SshTarget, control: &Path) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-T".into(),
        "-a".into(),
        "-x".into(),
        "-S".into(),
        control.to_string_lossy().into_owned(),
    ];
    for option in [
        "ControlMaster=no",
        "ProxyCommand=false",
        "BatchMode=yes",
        // From the user's configuration, these are for the terminal.
        "ClearAllForwardings=yes",
        "RemoteCommand=none",
    ] {
        args.extend(["-o".into(), option.into()]);
    }
    let direct = SshTarget {
        // Would contradict the ProxyCommand; the connection has it.
        proxy_jump: String::new(),
        ..target.clone()
    };
    args.extend(direct.args(None));
    args.push("sh".into());
    args
}

/// Name of this computer's distribution, from the host when inside Flatpak.
fn distribution() -> Option<String> {
    let paths: &[&str] = if crate::host::flatpak_id().is_some() {
        &["/run/host/os-release"]
    } else {
        &["/etc/os-release", "/usr/lib/os-release"]
    };
    let text = paths
        .iter()
        .find_map(|path| fs::read_to_string(path).ok())?;
    parse_distribution(&text)
}

/// The shorter of the two names: one of them often carries the version or the
/// edition. A server may answer anything, so only plain, short text is taken.
fn parse_distribution(os_release: &str) -> Option<String> {
    let field = |name: &str| {
        os_release.lines().find_map(|line| {
            let value = line.strip_prefix(name)?.strip_prefix('=')?;
            let value: String = value
                .trim()
                .trim_matches(['"', '\''])
                .chars()
                .filter(|c| c.is_alphanumeric() || " .-_/+()".contains(*c))
                .take(NAME_MAX)
                .collect();
            (!value.is_empty()).then_some(value)
        })
    };
    [field("PRETTY_NAME"), field("NAME")]
        .into_iter()
        .flatten()
        .min_by_key(|name| name.chars().count())
}

/// Reads `source` in a thread of its own and sends what changed, until the
/// receiver is gone.
pub fn watch(source: &Source) -> UnboundedReceiver<(Option<u64>, Report)> {
    let (sender, receiver) = unbounded();
    let source = source.clone();
    let spawned =
        thread::Builder::new()
            .name("termora-system".into())
            .spawn(move || match &source {
                Source::Local => {
                    let distribution = distribution();
                    let disk = disk_path();
                    follow(&source, &sender, || {
                        Some(Sample {
                            distribution: distribution.clone(),
                            cpu: fs::read_to_string("/proc/stat")
                                .ok()
                                .and_then(|text| parse_cpu_times(&text)),
                            memory: fs::read_to_string("/proc/meminfo")
                                .ok()
                                .and_then(|text| memory_usage(&text)),
                            disk: disk.as_ref().and_then(disk_usage),
                        })
                    });
                }
                Source::Remote(_, args) => follow(&source, &sender, || {
                    parse_remote(&run_remote(args, || sender.is_closed())?)
                }),
            });
    if let Err(err) = spawned {
        log::warn!("failed to start reading the system usage: {err}");
    }
    receiver
}

fn follow(
    source: &Source,
    sender: &UnboundedSender<(Option<u64>, Report)>,
    read: impl Fn() -> Option<Sample>,
) {
    let mut before = None;
    let mut last = Report::default();
    let mut failures = 0;
    loop {
        let sample = read();
        if sender.is_closed() {
            return;
        }
        failures = if sample.is_some() { 0 } else { failures + 1 };
        // Nothing is shown rather than old numbers.
        let sample = sample.unwrap_or_default();
        let report = Report {
            distribution: sample.distribution,
            cpu: before
                .zip(sample.cpu)
                .and_then(|(before, now)| cpu_usage(before, now)),
            memory: sample.memory,
            disk: sample.disk,
        };
        let wait = if before.is_none() && sample.cpu.is_some() {
            FIRST
        } else {
            INTERVAL
        };
        before = sample.cpu;
        if report.differs(&last) {
            last = report.clone();
            if sender
                .unbounded_send((source.connection(), report))
                .is_err()
            {
                return;
            }
        }
        if failures == REMOTE_FAILURES {
            return;
        }
        thread::sleep(wait);
        if sender.is_closed() {
            return;
        }
    }
}

/// Runs the script on the server; none if it fails, takes too long or
/// `cancelled` says nobody waits for it.
fn run_remote(args: &[String], cancelled: impl Fn() -> bool) -> Option<String> {
    let (program, args) = crate::host::command("ssh", args, &Default::default());
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Smaller than the pipe, as the answer is: neither side waits.
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(SCRIPT.as_bytes()).is_ok());
    let started = Instant::now();
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break sent && status.success(),
            Ok(None) if started.elapsed() < REMOTE_TIMEOUT && !cancelled() => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .filter(|_| success)?
        .take(64 * 1024)
        .read_to_end(&mut output)
        .ok()?;
    Some(String::from_utf8_lossy(&output).into_owned())
}

/// None if the server did not run the script; parts it could not read, like
/// `/proc` outside Linux, are left out.
fn parse_remote(output: &str) -> Option<Sample> {
    let (_, answer) = output.split_once(MARKER)?;
    let mut parts = answer.split("@@\n");
    let mut next = || parts.next().unwrap_or_default();
    Some(Sample {
        distribution: parse_distribution(next()),
        cpu: parse_cpu_times(next()),
        memory: memory_usage(next()),
        disk: parse_df(next()),
    })
}

/// The line of `df -Pk` after its header.
fn parse_df(text: &str) -> Option<u8> {
    // Device names may have spaces: the numbers are counted from the end.
    let mut fields = text.lines().nth(1)?.split_whitespace().rev().skip(2);
    let available: u64 = fields.next()?.parse().ok()?;
    let used: u64 = fields.next()?.parse().ok()?;
    disk_percent(used, available)
}

/// The system disk. Inside Flatpak the root is the runtime, so the one with
/// the home directory.
fn disk_path() -> Option<CString> {
    let path = if crate::host::flatpak_id().is_some() {
        std::env::var_os("HOME")?
    } else {
        "/".into()
    };
    CString::new(path.into_vec()).ok()
}

/// Busy and total time of all processors since the boot.
type CpuTimes = (u64, u64);

fn parse_cpu_times(stat: &str) -> Option<CpuTimes> {
    // user nice system idle iowait irq softirq steal; the guest times after
    // them are already part of user and nice.
    let times = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .take(8)
        .map(|time| time.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    let idle = times.get(3)? + times.get(4)?;
    let total: u64 = times.iter().sum();
    Some((total - idle, total))
}

fn cpu_usage(before: CpuTimes, now: CpuTimes) -> Option<u8> {
    // The kernel may take back some waiting time.
    percent(now.0.saturating_sub(before.0), now.1.checked_sub(before.1)?)
}

/// What programs cannot get, so caches do not count.
fn memory_usage(meminfo: &str) -> Option<u8> {
    let field = |name: &str| {
        meminfo.lines().find_map(|line| {
            line.strip_prefix(name)?
                .strip_prefix(':')?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    };
    let total = field("MemTotal")?;
    percent(total.saturating_sub(field("MemAvailable")?), total)
}

fn disk_usage(path: &CString) -> Option<u8> {
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends in NUL, and the result is only read on success.
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return None;
        }
        stat.assume_init()
    };
    disk_percent(stat.f_blocks.saturating_sub(stat.f_bfree), stat.f_bavail)
}

/// Like `df`: out of what users can fill, rounded up.
fn disk_percent(used: u64, available: u64) -> Option<u8> {
    let (used, available) = (u128::from(used), u128::from(available));
    let total = used + available;
    (total > 0).then(|| (used * 100).div_ceil(total) as u8)
}

fn percent(part: u64, total: u64) -> Option<u8> {
    (total > 0).then(|| (part as f64 / total as f64 * 100.0).round().min(100.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribution_takes_the_short_name() {
        let name = |text| parse_distribution(text);
        assert_eq!(
            name("NAME=\"CachyOS Linux\"\nPRETTY_NAME=\"CachyOS\"\nID=cachyos\n").as_deref(),
            Some("CachyOS")
        );
        assert_eq!(
            name("PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nNAME=\"Ubuntu\"\n").as_deref(),
            Some("Ubuntu")
        );
        assert_eq!(
            name("NAME=Alpine\nPRETTY_NAME=''\n").as_deref(),
            Some("Alpine")
        );
        assert_eq!(name("ID=x\nVERSION_NAME=y\n"), None);
    }

    #[test]
    fn cpu_counts_waiting_as_idle_and_guests_once() {
        let a = parse_cpu_times("cpu  100 0 100 700 100 0 0 0 50 0\ncpu0 1 1 1 1 1").unwrap();
        assert_eq!(a, (200, 1000));
        let b = parse_cpu_times("cpu  130 0 120 1150 100 0 0 0 80 0\n").unwrap();
        assert_eq!(cpu_usage(a, b), Some(10));
        assert_eq!(cpu_usage(a, a), None, "no time went by");
        assert_eq!(parse_cpu_times(""), None);
    }

    #[test]
    fn small_changes_do_not_redraw() {
        let report = |cpu, memory, disk| Report {
            distribution: None,
            cpu,
            memory,
            disk,
        };
        let shown = report(Some(5), Some(12), Some(27));
        assert!(!report(Some(7), Some(11), Some(27)).differs(&shown));
        assert!(!report(Some(3), Some(14), Some(27)).differs(&shown));
        assert!(report(Some(8), Some(12), Some(27)).differs(&shown));
        assert!(report(Some(5), Some(9), Some(27)).differs(&shown));
        assert!(report(Some(5), Some(12), Some(28)).differs(&shown));
        assert!(report(None, Some(12), Some(27)).differs(&shown));
        assert!(shown.differs(&Report::default()));
    }

    #[test]
    fn memory_leaves_caches_out() {
        let text = "MemTotal:  1000 kB\nMemFree:  100 kB\nMemAvailable:  890 kB\n";
        assert_eq!(memory_usage(text), Some(11));
        assert_eq!(memory_usage("MemTotal: 1000 kB\n"), None);
    }

    #[test]
    fn disk_matches_df() {
        assert_eq!(disk_percent(250, 700), Some(27));
        assert_eq!(disk_percent(0, 0), None);
        assert_eq!(disk_percent(100, 0), Some(100));
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  my disk 1000 250 700 27% /\n";
        assert_eq!(parse_df(df), Some(27));
        assert_eq!(parse_df(""), None);
    }

    #[test]
    fn server_answers_are_not_trusted() {
        // Printed by the server's shell before the script runs.
        let noise = "Welcome!\nMemTotal: 1 kB\n";
        let answer = format!(
            "{noise}{MARKER}\nNAME=\"Deb\x1b[31mian\"\n@@\ncpu  1 0 1 8 0 0 0 0\n@@\n\
             MemTotal: 100 kB\nMemAvailable: 40 kB\n@@\nh\n/dev/x 10 5 5 50% /\n"
        );
        assert_eq!(
            parse_remote(&answer),
            Some(Sample {
                distribution: Some("Deb31mian".into()),
                cpu: Some((2, 10)),
                memory: Some(60),
                disk: Some(50),
            })
        );
        // Not Linux: what it has.
        let bsd = format!("{MARKER}\n@@\n@@\n@@\nh\n/dev/x 10 5 5 50% /\n");
        assert_eq!(
            parse_remote(&bsd),
            Some(Sample {
                disk: Some(50),
                ..Sample::default()
            })
        );
        assert_eq!(parse_remote("This account is restricted.\n"), None);
        assert_eq!(
            parse_distribution(&format!("NAME={}", "x".repeat(500))).map(|n| n.len()),
            Some(NAME_MAX)
        );
    }

    #[test]
    fn the_script_works_here() {
        let output = Command::new("sh").arg("-c").arg(SCRIPT).output().unwrap();
        let sample = parse_remote(&String::from_utf8_lossy(&output.stdout)).unwrap();
        assert!(sample.cpu.is_some() && sample.memory.is_some() && sample.disk.is_some());
    }

    #[test]
    fn remote_reading_only_joins_the_connection_of_the_tab() {
        let target = SshTarget {
            host: "db".into(),
            proxy_jump: "jump".into(),
            ..SshTarget::default()
        };
        let args = remote_args(&target, Path::new("/run/x.sock"));
        for option in ["ControlMaster=no", "ProxyCommand=false", "BatchMode=yes"] {
            assert!(args.contains(&option.to_string()), "{option}");
        }
        assert!(!args.contains(&"-J".to_string()));
        assert_eq!(args[args.len() - 3..], ["--", "db", "sh"]);
    }
}
