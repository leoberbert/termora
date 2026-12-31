// SPDX-License-Identifier: GPL-3.0-only

//! Files of this computer, for the file manager of local terminals.
//!
//! Short system commands do the work, off the UI thread, on the host when
//! Termora is sandboxed: Flatpak's own `/tmp`, `/var` or `/usr` are not the
//! ones the terminal shows. The scripts are fixed and paths are arguments of
//! theirs, never part of the text, so no name can become a command.

use crate::connections::sftp::{Entry, failure};
use cosmic::iced::futures::channel::oneshot;
use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
};

/// `$1`: the folder; empty for the home folder. The folder as it is reached
/// (links are kept), then its entries, all ended by NUL.
const LIST: &str = r#"cd -- "${1:-$HOME}" || exit
[ -r . ] || { find . -maxdepth 1 >/dev/null; exit 1; }
printf '%s\0' "$PWD"
find . -mindepth 1 -maxdepth 1 -printf '%Y\t%s\t%T@\t%M\t%u\t%g\t%f\0' 2>/dev/null
exit 0"#;

/// `mv -n` may keep the file and still succeed, so what is left is checked.
const RENAME: &str = r#"if [ -e "$2" ] || [ -L "$2" ]; then exit 17; fi
mv -nT -- "$1" "$2" || exit
if [ -e "$1" ] || [ -L "$1" ]; then exit 17; fi"#;
const TAKEN: i32 = 17;

/// Only empty folders, as on a server; of a link, the link itself.
const DELETE: &str = r#"if [ -d "$1" ] && [ ! -L "$1" ]; then rmdir -- "$1"; else rm -- "$1"; fi"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// The new name belongs to another file; nothing was changed.
    Taken,
    /// What the command said.
    Command(String),
}

/// Lists a folder: its path and entries. `None` for the home folder.
pub fn list(
    path: Option<String>,
) -> impl Future<Output = Result<(String, Vec<Entry>), Error>> + use<> {
    let output = run("sh", script(LIST, [path.unwrap_or_default()]));
    async move { Ok(parse(&output.await?, now())) }
}

pub fn rename(from: String, to: String) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    run("sh", script(RENAME, [from, to]))
}

pub fn mkdir(path: String) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    run("mkdir", vec!["--".into(), path])
}

pub fn chmod(mode: String, path: String) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    run("chmod", vec!["--".into(), mode, path])
}

pub fn delete(path: String) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    run("sh", script(DELETE, [path]))
}

/// Opens a file in the program the desktop has for it.
pub fn open(path: String) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    run("xdg-open", vec![path])
}

fn script<const N: usize>(text: &str, args: [String; N]) -> Vec<String> {
    let mut all = vec!["-c".into(), text.into(), "termora".into()];
    all.extend(args);
    all
}

fn run(
    program: &'static str,
    args: Vec<String>,
) -> impl Future<Output = Result<Vec<u8>, Error>> + use<> {
    let (reply, response) = oneshot::channel();
    let spawned = thread::Builder::new()
        .name("termora-files".into())
        .spawn(move || {
            let _ = reply.send(run_blocking(program, &args));
        });
    async move {
        spawned.map_err(|e| Error::Command(e.to_string()))?;
        response
            .await
            .map_err(|_| Error::Command("file worker stopped".into()))?
    }
}

fn run_blocking(program: &str, args: &[String]) -> Result<Vec<u8>, Error> {
    let (name, args) = crate::host::command(program, args, &Default::default());
    let output = Command::new(name)
        .args(args)
        .stdin(Stdio::null())
        // Ctrl+C where Termora was started is not for a program opened here.
        .process_group(0)
        .output()
        .map_err(|e| Error::Command(format!("{program}: {e}")))?;
    if output.status.success() {
        Ok(output.stdout)
    } else if output.status.code() == Some(TAKEN) && output.stderr.is_empty() {
        Err(Error::Taken)
    } else if output.stderr.is_empty() {
        Err(Error::Command(format!("{program}: {}", output.status)))
    } else {
        Err(Error::Command(failure(&output)))
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn parse(output: &[u8], now: i64) -> (String, Vec<Entry>) {
    let mut records = output
        .split(|b| *b == 0)
        .map(String::from_utf8_lossy)
        .filter(|record| !record.is_empty());
    let cwd = records
        .next()
        .map_or_else(|| "/".into(), |c| c.into_owned());
    let entries = records.filter_map(|record| entry(&record, now)).collect();
    (cwd, entries)
}

fn entry(record: &str, now: i64) -> Option<Entry> {
    // The name comes last: it may have tabs.
    let mut fields = record.splitn(7, '\t');
    let mut next = || fields.next();
    let (kind, size, time, mode) = (next()?, next()?, next()?, next()?);
    let (owner, group, name) = (next()?, next()?, next()?);
    let time: i64 = time.split('.').next()?.parse().unwrap_or(0);
    Some(Entry {
        name: name.to_string(),
        // A link to a folder is entered like one.
        is_dir: kind == "d",
        size: size.parse().unwrap_or(0),
        mode: mode.to_string(),
        owner: owner.to_string(),
        group: group.to_string(),
        modified: date(time, now),
        modified_key: time.max(0) as u64,
    })
}

/// Written as servers do: `Dec 22 14:10`, or the year when not recent.
fn date(time: i64, now: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const HALF_YEAR: i64 = 182 * 24 * 3600;
    // SAFETY: both pointers are valid for the call; `localtime_r` fills `tm`.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return String::new();
        }
        tm
    };
    let month = MONTHS.get(tm.tm_mon as usize).unwrap_or(&"");
    if (now - HALF_YEAR..=now + 3600).contains(&time) {
        format!("{month} {} {:02}:{:02}", tm.tm_mday, tm.tm_hour, tm.tm_min)
    } else {
        format!("{month} {} {}", tm.tm_mday, tm.tm_year + 1900)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::iced::futures::executor::block_on;
    use std::{fs, path::PathBuf};

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("termora-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lists_unusual_names_and_links() {
        let dir = Dir::new("list");
        let names = [
            "a b.txt",
            "$(touch pwned)",
            "-rf",
            "linha\nnova",
            "tab\taqui",
            ".oculto",
        ];
        for name in names {
            fs::write(dir.path(name), "1234").unwrap();
        }
        fs::create_dir(dir.path("pasta")).unwrap();
        std::os::unix::fs::symlink("pasta", dir.path("atalho")).unwrap();
        std::os::unix::fs::symlink("nada", dir.path("quebrado")).unwrap();
        let (cwd, entries) = block_on(list(Some(dir.path("")))).unwrap();
        assert_eq!(cwd.trim_end_matches('/'), dir.0.to_string_lossy());
        assert_eq!(entries.len(), names.len() + 3);
        let find = |name: &str| entries.iter().find(|e| e.name == name).unwrap();
        for name in names {
            assert!(!find(name).is_dir);
            assert_eq!(find(name).size, 4);
        }
        assert!(find("pasta").is_dir && find("atalho").is_dir);
        assert!(find("atalho").mode.starts_with('l'));
        assert!(!find("quebrado").is_dir);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        assert!(matches!(
            block_on(list(Some("/nonexistent/termora".into()))),
            Err(Error::Command(text)) if text.contains("/nonexistent/termora")
        ));
    }

    #[test]
    fn renaming_never_replaces_a_file() {
        let dir = Dir::new("rename");
        fs::write(dir.path("a"), "a").unwrap();
        fs::write(dir.path("b"), "b").unwrap();
        fs::create_dir(dir.path("d")).unwrap();
        for taken in ["b", "d"] {
            let result = block_on(rename(dir.path("a"), dir.path(taken)));
            assert_eq!(result.unwrap_err(), Error::Taken);
        }
        assert_eq!(fs::read_to_string(dir.path("b")).unwrap(), "b");
        block_on(rename(dir.path("a"), dir.path("-n c"))).unwrap();
        assert_eq!(fs::read_to_string(dir.path("-n c")).unwrap(), "a");
    }

    #[test]
    fn deleting_keeps_full_folders_and_what_links_point_to() {
        let dir = Dir::new("delete");
        fs::create_dir(dir.path("cheia")).unwrap();
        fs::write(dir.path("cheia/f"), "f").unwrap();
        std::os::unix::fs::symlink("cheia", dir.path("atalho")).unwrap();
        block_on(delete(dir.path("atalho"))).unwrap();
        assert!(fs::symlink_metadata(dir.path("atalho")).is_err());
        assert!(block_on(delete(dir.path("cheia"))).is_err());
        assert!(fs::exists(dir.path("cheia/f")).unwrap());
        block_on(delete(dir.path("cheia/f"))).unwrap();
        block_on(delete(dir.path("cheia"))).unwrap();
        assert!(!fs::exists(dir.path("cheia")).unwrap());
    }

    #[test]
    fn creates_folders_and_changes_modes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new("mkdir");
        block_on(mkdir(dir.path("nova pasta"))).unwrap();
        assert!(block_on(mkdir(dir.path("nova pasta"))).is_err());
        block_on(chmod("700".into(), dir.path("nova pasta"))).unwrap();
        let mode = fs::metadata(dir.path("nova pasta")).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o700);
    }

    #[test]
    fn old_dates_show_the_year() {
        let now = 1_800_000_000;
        assert!(date(now - 60, now).contains(':'));
        assert!(!date(now - 400 * 24 * 3600, now).contains(':'));
    }
}
