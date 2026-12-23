//! Log of what a terminal shows, written to a file as plain text.
//!
//! The bytes are copied between the PTY and the terminal engine, so the engine
//! stays as it is; a thread per log turns them into lines and writes them.
//! Only output is seen: what is typed is there only if the program echoes it.

use crate::fl;
use alacritty_terminal::{
    event::{OnResize, WindowSize},
    tty::{ChildEvent, EventedPty, EventedReadWrite},
    vte,
};
use cosmic::iced::futures::channel::oneshot;
use polling::{Event, PollMode, Poller};
use std::{
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::Duration,
};

/// Reads waiting to be written, of 4 KiB at most each. A disk that falls
/// further behind ends the log; it never holds the terminal back.
const QUEUE: usize = 16 * 1024;
/// A "line" longer than this is written in pieces.
const MAX_LINE: usize = 64 * 1024;

enum Chunk {
    Output(Vec<u8>),
    Columns(usize),
}

struct Active {
    id: u64,
    path: PathBuf,
    queue: SyncSender<Chunk>,
    overrun: Arc<AtomicBool>,
}

/// The log of one terminal, if it has one.
#[derive(Default)]
pub struct LogSlot {
    /// Spares terminals without a log the lock.
    on: AtomicBool,
    columns: AtomicUsize,
    active: Mutex<Option<Active>>,
}

impl LogSlot {
    /// Logs from now on to `path`, after `line`, which is on screen already.
    /// The receiver gets the outcome when the log ends.
    pub fn start(
        &self,
        id: u64,
        path: PathBuf,
        line: &str,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (queue, chunks) = sync_channel(QUEUE);
        let (done, outcome) = oneshot::channel();
        let overrun = Arc::new(AtomicBool::new(false));
        let transcript = Transcript::new(self.columns.load(Ordering::Relaxed), line);
        let writing = Writing::begin();
        let (file, behind) = (path.clone(), overrun.clone());
        thread::spawn(move || {
            let _writing = writing;
            let result = match write_log(&file, &chunks, transcript) {
                Ok(()) if behind.load(Ordering::Acquire) => Err(fl!("session-log-overrun")),
                Ok(()) => Ok(()),
                Err(error) => Err(error.to_string()),
            };
            let _ = done.send(result);
        });
        self.replace(Some(Active {
            id,
            path,
            queue,
            overrun,
        }));
        outcome
    }

    pub fn stop(&self) {
        self.replace(None);
    }

    /// Ends this log, unless another one took its place.
    pub fn stop_if(&self, id: u64) {
        let current = self.active.lock().unwrap().as_ref().map(|log| log.id);
        if current == Some(id) {
            self.stop();
        }
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    pub fn path(&self) -> Option<PathBuf> {
        let active = self.active.lock().unwrap();
        active.as_ref().map(|active| active.path.clone())
    }

    /// Continues the log of the terminal this one takes the place of.
    pub fn take_over(&self, old: &Self) {
        let active = old.active.lock().unwrap().take();
        old.on.store(false, Ordering::Release);
        if active.is_some() {
            self.replace(active);
        }
    }

    fn replace(&self, active: Option<Active>) {
        let mut slot = self.active.lock().unwrap();
        self.on.store(active.is_some(), Ordering::Release);
        *slot = active;
    }

    fn send(&self, chunk: Chunk) {
        let mut slot = self.active.lock().unwrap();
        if let Some(active) = slot.as_ref()
            && let Err(error) = active.queue.try_send(chunk)
        {
            if matches!(error, std::sync::mpsc::TrySendError::Full(_)) {
                active.overrun.store(true, Ordering::Release);
            }
            self.on.store(false, Ordering::Release);
            *slot = None;
        }
    }
}

/// A PTY whose output also goes to a log.
pub struct Tap<P> {
    pub pty: P,
    pub log: Arc<LogSlot>,
}

impl<P: EventedReadWrite> Read for Tap<P> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.pty.reader().read(buf)?;
        if self.log.is_on() && read > 0 {
            self.log.send(Chunk::Output(buf[..read].to_vec()));
        }
        Ok(read)
    }
}

impl<P: EventedReadWrite> EventedReadWrite for Tap<P> {
    type Reader = Self;
    type Writer = P::Writer;

    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        // SAFETY: the caller's guarantee covers the PTY, which lives in `self`.
        unsafe { self.pty.register(poll, interest, mode) }
    }

    fn reregister(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        self.pty.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self {
        self
    }

    fn writer(&mut self) -> &mut P::Writer {
        self.pty.writer()
    }
}

impl<P: EventedPty> EventedPty for Tap<P> {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty.next_child_event()
    }
}

impl<P: OnResize> OnResize for Tap<P> {
    fn on_resize(&mut self, size: WindowSize) {
        let columns = usize::from(size.num_cols);
        self.log.columns.store(columns, Ordering::Relaxed);
        if self.log.is_on() {
            self.log.send(Chunk::Columns(columns));
        }
        self.pty.on_resize(size);
    }
}

static WRITERS: Mutex<usize> = Mutex::new(0);
static WRITER_ENDED: Condvar = Condvar::new();

/// A log being written, counted so that leaving can wait for its end.
struct Writing;

impl Writing {
    fn begin() -> Self {
        *WRITERS.lock().unwrap() += 1;
        Self
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        *WRITERS.lock().unwrap() -= 1;
        WRITER_ENDED.notify_all();
    }
}

/// Waits for stopped logs to reach the disk, for a moment at most.
pub fn wait_for_writers() {
    let writers = WRITERS.lock().unwrap();
    let left = WRITER_ENDED.wait_timeout_while(writers, Duration::from_secs(5), |n| *n > 0);
    if left.is_ok_and(|(_, timeout)| timeout.timed_out()) {
        log::error!("a session log could not be finished in time");
    }
}

/// Opens a file only its owner can read, emptied only once it is known to be
/// a plain one: never what a link leads to, nor a device or pipe.
#[cfg(unix)]
fn open_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        // Opening a pipe nobody reads would wait forever.
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let found = file.metadata()?;
    if !found.is_file() || found.nlink() != 1 {
        return Err(io::Error::other(fl!("session-log-not-plain")));
    }
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.set_len(0)?;
    Ok(file)
}

fn write_log(path: &Path, chunks: &Receiver<Chunk>, mut transcript: Transcript) -> io::Result<()> {
    let mut file = BufWriter::new(open_private(path)?);
    writeln!(file, "# {} {}", fl!("session-log-started"), date_and_time())?;
    let mut parser = vte::Parser::new();
    loop {
        let chunk = match chunks.try_recv() {
            Ok(chunk) => chunk,
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                // Caught up: what was shown is on disk from here on.
                file.flush()?;
                match chunks.recv() {
                    Ok(chunk) => chunk,
                    Err(_) => break,
                }
            }
        };
        match chunk {
            Chunk::Columns(columns) => transcript.columns = columns.max(1),
            Chunk::Output(bytes) => {
                parser.advance(&mut transcript, &bytes);
                file.write_all(transcript.lines.as_bytes())?;
                transcript.lines.clear();
            }
        }
    }
    transcript.end_line_if_any();
    file.write_all(transcript.lines.as_bytes())?;
    writeln!(file, "# {} {}", fl!("session-log-ended"), date_and_time())?;
    file.flush()
}

/// Turns terminal output into lines of text: applies the editing a shell does
/// on its command line and leaves out colors and full-screen programs.
struct Transcript {
    /// Finished lines, each with its line break.
    lines: String,
    /// The current line, which may span several rows of the screen.
    line: Vec<char>,
    cursor: usize,
    /// The cursor waits at the end of a full row.
    at_edge: bool,
    columns: usize,
    full_screen: bool,
    last: Option<char>,
}

impl Transcript {
    fn new(columns: usize, line: &str) -> Self {
        let line: Vec<char> = line.chars().collect();
        Self {
            lines: String::new(),
            cursor: line.len(),
            line,
            at_edge: false,
            columns: columns.max(1),
            full_screen: false,
            last: None,
        }
    }

    fn end_line(&mut self) {
        self.lines.extend(self.line.drain(..));
        self.lines.truncate(self.lines.trim_end_matches(' ').len());
        self.lines.push('\n');
        self.move_to(0);
    }

    fn end_line_if_any(&mut self) {
        if self.line.iter().any(|c| *c != ' ') {
            self.end_line();
        } else {
            self.line.clear();
            self.move_to(0);
        }
    }

    fn row_start(&self) -> usize {
        let at = self.cursor - usize::from(self.at_edge);
        at / self.columns * self.columns
    }

    fn move_to(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.at_edge = false;
    }

    /// Moves within the row, to a column counted from zero.
    fn move_to_column(&mut self, column: usize) {
        self.move_to(self.row_start() + column.min(self.columns - 1));
    }

    fn column(&self) -> usize {
        self.cursor - usize::from(self.at_edge) - self.row_start()
    }

    fn put(&mut self, c: char) {
        if self.line.len() < self.cursor {
            self.line.resize(self.cursor, ' ');
        }
        match self.line.get_mut(self.cursor) {
            Some(cell) => *cell = c,
            None => self.line.push(c),
        }
        self.cursor += 1;
        self.at_edge = self.cursor.is_multiple_of(self.columns);
        self.last = Some(c);
        if self.cursor >= MAX_LINE {
            self.end_line();
        }
    }

    fn blank(&mut self, from: usize, to: usize) {
        let to = to.min(self.line.len());
        if from < to {
            self.line[from..to].fill(' ');
        }
    }
}

impl vte::Perform for Transcript {
    fn print(&mut self, c: char) {
        if !self.full_screen {
            self.put(c);
        }
    }

    fn execute(&mut self, byte: u8) {
        if self.full_screen {
            return;
        }
        match byte {
            b'\n' | 0x0b | 0x0c => {
                let below = self.row_start() + self.columns;
                if below < self.line.len() {
                    // Still inside a line that wrapped.
                    self.move_to(below + self.column());
                } else {
                    self.end_line();
                }
            }
            b'\r' => self.move_to(self.row_start()),
            0x08 => self.move_to_column(self.column().saturating_sub(1)),
            b'\t' => self.move_to_column((self.column() / 8 + 1) * 8),
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &vte::Params,
        intermediates: &[u8],
        ignore: bool,
        action: char,
    ) {
        if ignore {
            return;
        }
        if intermediates == b"?" {
            let screen = params
                .iter()
                .any(|p| matches!(p.first(), Some(47 | 1047 | 1049)));
            if screen && matches!(action, 'h' | 'l') {
                self.full_screen = action == 'h';
            }
            return;
        }
        if self.full_screen || !intermediates.is_empty() {
            return;
        }
        let param = |i: usize| params.iter().nth(i).and_then(|p| p.first()).copied();
        let mode = param(0).unwrap_or(0);
        let n = usize::from(mode.max(1));
        let row = self.row_start();
        let at = row + self.column();
        match action {
            'A' => self.move_to(at - (n * self.columns).min(row)),
            'B' if at + n * self.columns < self.line.len() => self.move_to(at + n * self.columns),
            'C' => self.move_to_column(self.column() + n),
            'D' => self.move_to_column(self.column().saturating_sub(n)),
            'G' | '`' => self.move_to_column(n - 1),
            'H' | 'f' => {
                self.end_line_if_any();
                self.move_to_column(usize::from(param(1).unwrap_or(1).max(1)) - 1);
            }
            'J' if mode == 0 => self.line.truncate(at),
            'J' if mode >= 2 => {
                let column = self.column();
                self.end_line_if_any();
                self.move_to_column(column);
            }
            'K' if mode == 0 && row + self.columns >= self.line.len() => self.line.truncate(at),
            'K' if mode == 0 => self.blank(at, row + self.columns),
            'K' if mode == 1 => self.blank(row, at + 1),
            'K' if mode == 2 => self.blank(row, row + self.columns),
            'P' if at < self.line.len() => {
                self.line.drain(at..(at + n).min(self.line.len()));
            }
            '@' if at < self.line.len() => {
                let blanks = std::iter::repeat_n(' ', n.min(self.columns));
                self.line.splice(at..at, blanks);
            }
            'X' => self.blank(at, at + n),
            'b' => {
                if let Some(c) = self.last {
                    for _ in 0..n {
                        self.put(c);
                    }
                }
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        if intermediates.is_empty() && byte == b'c' {
            self.full_screen = false;
            self.end_line_if_any();
        }
    }
}

pub fn local_now() -> libc::tm {
    // SAFETY: both pointers are valid for the calls; `localtime_r` fills `tm`.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    }
}

fn date_and_time() -> String {
    let t = local_now();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec
    )
}

/// `2026-01-31_093000_name_host.log`, with nothing a file name cannot take.
pub fn file_name(name: &str, host: &str) -> String {
    let when = date_and_time().replace(':', "").replace(' ', "_");
    [when.as_str(), name, host]
        .iter()
        .map(|part| {
            let mut safe = String::new();
            for c in part.trim().chars() {
                if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    safe.push(c);
                } else if !safe.ends_with('_') {
                    safe.push('_');
                }
            }
            safe.trim_matches('_').to_string()
        })
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        + ".log"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(columns: usize, output: &[u8]) -> String {
        let mut transcript = Transcript::new(columns, "");
        let mut parser = vte::Parser::new();
        // In pieces: sequences and characters arrive split.
        for byte in output {
            parser.advance(&mut transcript, &[*byte]);
        }
        transcript.end_line_if_any();
        transcript.lines
    }

    #[test]
    fn colors_and_titles_are_left_out() {
        let output = "\x1b]0;título\x07\x1b[1;32mverde\x1b[0m ação\r\nfim\r\n".as_bytes();
        assert_eq!(text(80, output), "verde ação\nfim\n");
    }

    #[test]
    fn edited_command_lines_read_as_they_ended() {
        assert_eq!(text(80, b"$ lx\x08 \x08s -l\r\n"), "$ ls -l\n");
        assert_eq!(
            text(80, b"$ abd\x08\x1b[1@c\x1b[C\r\n"),
            "$ abcd\n",
            "insertion"
        );
        assert_eq!(text(80, b"10%\r50%\r100%\r\n"), "100%\n", "progress");
        assert_eq!(text(80, b"$ old text\r$ \x1b[Knew\r\n"), "$ new\n");
    }

    #[test]
    fn lines_wider_than_the_screen_stay_whole() {
        // Readline wraps with a space and a return, then goes back up.
        assert_eq!(text(5, b"$ abc \rdef\r\n"), "$ abcdef\n");
        assert_eq!(text(5, b"$ abc \rdef\x1b[A\r$ X\r\n\n"), "$ Xbcdef\n");
        assert_eq!(text(5, b"%    \r \r$ ls\r\n"), "$ ls\n", "zsh's mark");
    }

    #[test]
    fn full_screen_programs_are_left_out() {
        assert_eq!(
            text(
                80,
                b"$ vim\r\n\x1b[?1049h\x1b[2J~ junk\r\n\x1b[?1049l$ ok\r\n"
            ),
            "$ vim\n$ ok\n"
        );
        assert_eq!(
            text(80, b"a\r\n$ clear\r\n\x1b[H\x1b[2J$ b\r\n")
                .lines()
                .last(),
            Some("$ b")
        );
    }

    #[test]
    fn a_log_is_private_and_complete() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("termora-log-{}", std::process::id()));
        let slot = LogSlot::default();
        slot.columns.store(80, Ordering::Relaxed);
        // Replaced, as the user agreed to; readable by others until now.
        std::fs::write(&path, "x".repeat(4096)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut outcome = slot.start(1, path.clone(), "$ ");
        slot.send(Chunk::Output(b"ls\r\nfile\r\n$ ex".to_vec()));
        // Reconnecting: another terminal goes on with it.
        let next = LogSlot::default();
        next.take_over(&slot);
        assert!(!slot.is_on() && next.is_on());
        next.send(Chunk::Output(b"it".to_vec()));
        next.stop();
        let result = loop {
            if let Ok(Some(result)) = outcome.try_recv() {
                break result;
            }
            thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(result, Ok(()));
        let written = std::fs::read_to_string(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        std::fs::remove_file(&path).unwrap();
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(&lines[1..lines.len() - 1], ["$ ls", "file", "$ exit"]);
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn a_log_never_follows_links_nor_opens_pipes() {
        let dir = std::env::temp_dir().join(format!("termora-log-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real");
        std::fs::write(&real, "kept").unwrap();
        std::os::unix::fs::symlink(&real, dir.join("link")).unwrap();
        assert!(open_private(&dir.join("link")).is_err());
        std::fs::hard_link(&real, dir.join("hard")).unwrap();
        assert!(open_private(&dir.join("hard")).is_err());
        let pipe = std::ffi::CString::new(dir.join("pipe").to_str().unwrap()).unwrap();
        // SAFETY: a valid, terminated path.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        assert!(open_private(&dir.join("pipe")).is_err());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_names_are_safe() {
        let name = file_name("PROD / web 01", "::1");
        assert!(name.ends_with("_PROD_web_01_1.log"), "{name}");
        assert!(!name.contains('/') && !name.contains(':'));
    }
}
