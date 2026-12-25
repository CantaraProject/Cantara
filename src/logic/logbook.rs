//! The log: what went wrong, in a file that can be sent to somebody.
//!
//! Cantara is used where nobody watches a terminal. What fails in a service is
//! therefore written to `logs/cantara.log` beside the settings, with the time,
//! and the about page saves all of it as one file.
//!
//! It takes in the messages of `log`, which most of the program uses, and those
//! of `tracing`, which Dioxus uses, and the place of a panic: in a release that
//! ends the program at once, and this is all that is left of it.
//!
//! What identifies somebody or lets somebody in does not belong in a file that
//! is passed on. Passwords and tokens are not logged in the first place;
//! [`without_secrets`] takes out what comes along in an address or a path.
//!
//! In a browser there is no file; its own console has what Dioxus says.

use regex::{Captures, Regex};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use tracing_subscriber::filter::{EnvFilter, LevelFilter, Targets};
use tracing_subscriber::fmt::{self, MakeWriter};
use tracing_subscriber::prelude::*;

/// The file of the program itself.
pub const PROGRAM: &str = "cantara";
/// The file of the process that serves the network. Two processes cannot take
/// turns in one file when it is full.
#[cfg(feature = "desktop")]
pub const NETWORK_HELPER: &str = "cantara-network";

/// How long a file gets before the next is begun. The one before it is kept,
/// and the one before that is not.
const FULL: u64 = 1024 * 1024;

/// How much is remembered until the file is open.
const MOST_WAITING: usize = 64 * 1024;

static BOOK: Mutex<Book> = Mutex::new(Book::closed());

/// Starts taking down what the program says. To be called first.
///
/// The file is opened by [`open`], which on Android can only be done once the
/// window is there; what is said until then is not lost.
pub fn start(name: &'static str) {
    if let Ok(mut book) = BOOK.lock() {
        book.name = name;
    }

    let level = if cfg!(debug_assertions) {
        "debug"
    } else {
        "info"
    };
    // As Dioxus would do it, had nobody else.
    let terminal = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(format!(
            "warn,cantara={level},dioxus={level},hyper_util=warn"
        ))
    });
    let file = fmt::layer()
        .with_ansi(false)
        .with_timer(LocalTime)
        .with_writer(ToTheBook)
        .with_filter(
            Targets::new()
                .with_default(LevelFilter::WARN)
                .with_target("cantara", LevelFilter::INFO),
        );
    let installed = tracing_subscriber::registry()
        .with(fmt::layer().with_filter(terminal))
        .with(file)
        .try_init();
    if let Err(error) = installed {
        eprintln!("there will be no log: {error}");
        return;
    }

    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let trace = std::backtrace::Backtrace::force_capture();
        log::error!("{panic}\n{trace}");
        before(panic);
    }));
    log::info!("{}", about_this_program());
}

/// Opens the file. Does nothing when it is open.
pub fn open() {
    // Asked before the book is locked: finding it out may log something.
    let Some(folder) = folder() else { return };
    let opened = match BOOK.lock() {
        Ok(mut book) if book.file.is_none() => book.open(&folder),
        _ => return,
    };
    if let Err(error) = opened {
        eprintln!("no log can be kept in {}: {error}", folder.display());
    }
}

fn folder() -> Option<PathBuf> {
    Some(crate::logic::settings::get_settings_folder()?.join("logs"))
}

fn about_this_program() -> String {
    format!(
        "Cantara {} on {} ({})",
        crate::logic::about::version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Everything that was taken down, as one text for somebody who is to find out
/// what went wrong.
pub fn collected() -> String {
    let mut text = about_this_program();
    text.push('\n');
    if let Some(folder) = folder() {
        text.push_str(&collected_from(&folder));
    }
    text
}

fn collected_from(folder: &Path) -> String {
    let mut text = String::new();
    for name in ["cantara", "cantara-network"] {
        for file in [older(name), format!("{name}.log")] {
            if let Ok(content) = std::fs::read(folder.join(&file)) {
                text.push_str(&format!("\n===== {file} =====\n"));
                text.push_str(&String::from_utf8_lossy(&content));
            }
        }
    }
    text
}

fn older(name: &str) -> String {
    format!("{name}.old.log")
}

/// The file, and what waits for it.
struct Book {
    name: &'static str,
    file: Option<File>,
    folder: PathBuf,
    length: u64,
    waiting: Vec<u8>,
}

impl Book {
    const fn closed() -> Book {
        Book {
            name: PROGRAM,
            file: None,
            folder: PathBuf::new(),
            length: 0,
            waiting: Vec::new(),
        }
    }

    fn open(&mut self, folder: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        self.folder = folder.to_path_buf();
        let path = folder.join(format!("{}.log", self.name));
        let mut options = File::options();
        options.create(true).append(true);
        // It is about one person's computer, like the settings beside it.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path)?;
        self.length = file.metadata()?.len();
        self.file = Some(file);
        let waiting = std::mem::take(&mut self.waiting);
        self.write(&waiting)
    }

    fn write(&mut self, entry: &[u8]) -> io::Result<()> {
        if self.length > 0 && self.length + entry.len() as u64 > FULL && self.file.is_some() {
            // Closed first: Windows does not move an open file.
            self.file = None;
            std::fs::rename(
                self.folder.join(format!("{}.log", self.name)),
                self.folder.join(older(self.name)),
            )?;
            self.open(&self.folder.clone())?;
        }
        match &mut self.file {
            // Straight to the file, nothing is held back: what was said last
            // before a crash is what matters most.
            Some(file) => {
                file.write_all(entry)?;
                self.length += entry.len() as u64;
            }
            None if self.waiting.len() + entry.len() <= MOST_WAITING => {
                self.waiting.extend_from_slice(entry);
            }
            None => {}
        }
        Ok(())
    }
}

/// The writer the log is given. It comes here with one whole entry at a time.
#[derive(Clone, Copy)]
struct ToTheBook;

impl Write for ToTheBook {
    fn write(&mut self, entry: &[u8]) -> io::Result<usize> {
        let text = without_secrets(&String::from_utf8_lossy(entry));
        // A log that cannot be written is no reason to disturb a service.
        if let Ok(mut book) = BOOK.lock() {
            let _ = book.write(text.as_bytes());
        }
        Ok(entry.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for ToTheBook {
    type Writer = ToTheBook;

    fn make_writer(&self) -> ToTheBook {
        ToTheBook
    }
}

/// The time on the clock in the room, which is what somebody remembers.
struct LocalTime;

impl fmt::time::FormatTime for LocalTime {
    fn format_time(&self, writer: &mut fmt::format::Writer<'_>) -> std::fmt::Result {
        write!(
            writer,
            "{}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
        )
    }
}

/// Takes out what an address or a path says about people: a login in front of
/// a server's name, everything behind the question mark, the token of a shared
/// presentation, and the user's own folder, which is mostly called after them.
fn without_secrets(entry: &str) -> String {
    static ADDRESS: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#"\b(?:https?|wss?)://[^\s"'<>)]+"#).ok());
    static LOGIN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"://[^/?#]*@").ok());
    static TOKEN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"/(s|links)/[^/?#]+").ok());
    static HOME: LazyLock<Option<String>> = LazyLock::new(|| {
        dirs::home_dir()
            .map(|home| home.to_string_lossy().into_owned())
            .filter(|home| home.len() > 1)
    });

    let (Some(address), Some(login), Some(token)) = (&*ADDRESS, &*LOGIN, &*TOKEN) else {
        // The patterns are fixed and tested; without them nothing is safe.
        return String::new();
    };
    let clean = address.replace_all(entry, |found: &Captures| {
        let address = login.replace(&found[0], "://…@");
        let address = token.replace_all(&address, "/$1/…");
        match address.split_once('?') {
            Some((place, _)) => format!("{place}?…"),
            None => address.into_owned(),
        }
    });
    match &*HOME {
        Some(home) => clean
            .replace(home, "~")
            // As `{:?}` writes a path of Windows.
            .replace(&home.replace('\\', "\\\\"), "~"),
        None => clean.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lets_somebody_in_is_not_taken_down() {
        assert_eq!(
            without_secrets("(https://me:pass@songs.example.org/a/b.zip?key=abc) failed"),
            "(https://…@songs.example.org/a/b.zip?…) failed"
        );
        assert_eq!(
            without_secrets("wss://example.org/s/Zm9vYmFy and http://example.org/links/abc: 404"),
            "wss://example.org/s/… and http://example.org/links/… 404"
        );
        let plain = "Amazing Grace? line 3, 50% of /srv/s/songs";
        assert_eq!(without_secrets(plain), plain);
    }

    #[test]
    fn the_users_folder_is_not_named() {
        let home = dirs::home_dir().expect("a home folder");
        let song = home.join("songs").join("a.song");
        let entry = without_secrets(&format!("{} is damaged", song.display()));
        assert!(entry.starts_with('~'), "{entry}");
    }

    /// What is said before the file can be opened is in it afterwards, and
    /// comes first.
    #[test]
    fn nothing_said_early_is_lost() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut book = Book::closed();
        book.write(b"early\n").expect("remembered");
        book.open(&folder.path().join("logs")).expect("opened");
        book.write(b"late\n").expect("written");
        let text = collected_from(&folder.path().join("logs"));
        assert_eq!(text, "\n===== cantara.log =====\nearly\nlate\n");
    }

    /// The log does not grow without end, and what was written last is there.
    #[test]
    fn a_full_file_gives_way_to_a_new_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut book = Book::closed();
        book.open(folder.path()).expect("opened");
        let entry = vec![b'x'; FULL as usize / 4];
        for _ in 0..20 {
            book.write(&entry).expect("written");
        }
        book.write(b"the last\n").expect("written");

        let mut sizes = 0;
        for file in std::fs::read_dir(folder.path()).expect("the folder") {
            let length = file.expect("a file").metadata().expect("its size").len();
            assert!(length <= FULL);
            sizes += 1;
        }
        assert_eq!(sizes, 2);
        assert!(collected_from(folder.path()).ends_with("the last\n"));
    }
}
