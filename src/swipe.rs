//! Talks to Swipe, a self-hosted library. Everything here waits for the network, so it runs on threads.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use ureq::{Agent, Body, SendBody, http};

use crate::settings;

/// What Swipe accepts.
pub const TYPES: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "mp4", "m4v", "webm", "mov",
];

#[derive(Clone, Debug, Deserialize)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Item {
    pub id: i64,
    pub filename: String,
    pub title: String,
    pub folder_id: Option<i64>,
    pub tags: Vec<String>,
    size: u64,
    trashed: bool,
    #[serde(default)]
    duplicate: bool,
}

#[derive(Deserialize)]
struct Library {
    folders: Vec<Folder>,
    items: Vec<Item>,
}

/// Shared between the window and the thread that sends.
#[derive(Default)]
pub struct Progress {
    pub sent: AtomicU64,
    /// Zero until the upload starts.
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

/// What Swipe already has.
pub struct Check {
    pub folders: Vec<Folder>,
    pub found: Option<Found>,
}

pub struct Found {
    pub item: Item,
    /// The very same bytes, not an earlier version of the file.
    pub same: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    New,
    Copy,
    Replace(i64),
}

pub struct Job {
    pub how: How,
    /// Set when the file is in Swipe already, so only its details still have to go.
    pub saved: Option<Item>,
    pub title: String,
    pub folder: Option<i64>,
    pub new_folder: Option<String>,
    pub tags: Vec<String>,
}

/// The parts that worked are kept, so that trying again doesn't repeat them.
#[derive(Default)]
pub struct Sent {
    pub folder: Option<Folder>,
    pub saved: Option<Item>,
    /// Turned up in Swipe after the check. Nothing was changed.
    pub found: Option<Item>,
    pub error: Option<String>,
}

pub struct Swipe {
    address: String,
    agent: Agent,
}

/// Keeps only the server, so an address copied from the browser works too.
pub fn clean_address(typed: &str) -> Result<String, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(String::new());
    }
    let full = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("http://{typed}")
    };
    let address: http::Uri = full.parse().map_err(|_| "That is not a web address.")?;
    match (address.scheme_str(), address.authority()) {
        // shortcut: no https, which needs a TLS library. Add one when someone runs Swipe behind it.
        (Some("http"), Some(server)) => Ok(format!("http://{server}")),
        _ => Err("The address has to start with http://"),
    }
}

impl Swipe {
    pub fn new(address: String) -> Self {
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_per_write(Some(Duration::from_secs(60)))
            // After an upload, Swipe may still compare a large file.
            .timeout_per_read(Some(Duration::from_secs(120)))
            .build()
            .new_agent();
        Self { address, agent }
    }

    fn explain(&self, error: ureq::Error) -> String {
        match error {
            ureq::Error::Json(_) => {
                format!("{} answers, but not the way Swipe does.", self.address)
            }
            _ => format!("Can't reach Swipe at {}.", self.address),
        }
    }

    fn read<T: DeserializeOwned>(
        &self,
        answer: Result<http::Response<Body>, ureq::Error>,
    ) -> Result<T, String> {
        let mut answer = answer.map_err(|error| self.explain(error))?;
        let status = answer.status();
        let body = answer.body_mut().with_config().limit(256 << 20);
        if status.is_success() {
            return body.read_json().map_err(|error| self.explain(error));
        }
        let detail = body.read_json::<Value>().unwrap_or_default();
        Err(match detail["detail"].as_str() {
            Some(detail) => format!("Swipe says: {detail}"),
            None => format!("Swipe answered with error {}.", status.as_u16()),
        })
    }

    pub fn check(&self, path: &Path, progress: &Progress) -> Result<Check, String> {
        let library: Library = self.read(
            self.agent
                .get(format!("{}/api/library", self.address))
                .call(),
        )?;
        let size = fs::metadata(path)
            .map_err(|error| format!("Can't read the file: {error}"))?
            .len();
        let earlier = remembered(path);
        let is_earlier = |item: &Item| Some(&item.filename) == earlier.as_ref();

        let mut items = library.items;
        items.retain(|item| !item.trashed);
        // With several copies in Swipe, the one sent from here comes first.
        items.sort_by_key(|item| !is_earlier(item));
        let mut found = None;
        for item in items.iter().filter(|item| item.size == size) {
            if self.is_same(path, item, progress)? {
                found = Some((item, true));
                break;
            }
        }
        let found = found.or_else(|| Some((items.first().filter(|item| is_earlier(item))?, false)));
        Ok(Check {
            folders: library.folders,
            found: found.map(|(item, same)| Found {
                item: item.clone(),
                same,
            }),
        })
    }

    fn is_same(&self, path: &Path, item: &Item, progress: &Progress) -> Result<bool, String> {
        let address = format!("{}/uploads/{}", self.address, escape(&item.filename));
        let answer = self
            .agent
            .get(address)
            .call()
            .map_err(|error| self.explain(error))?;
        if !answer.status().is_success() {
            // In the library, but its file is gone. Nothing to compare.
            return Ok(false);
        }
        let file = File::open(path).map_err(|error| format!("Can't read the file: {error}"))?;
        same_bytes(file, answer.into_body().into_reader(), &progress.stop)
            .map_err(|_| "Comparing the file with Swipe was interrupted.".into())
    }

    pub fn send(&self, path: &Path, job: Job, progress: &Progress) -> Sent {
        let mut sent = Sent {
            saved: job.saved.clone(),
            ..Sent::default()
        };
        sent.error = self.try_send(path, job, progress, &mut sent).err();
        sent
    }

    fn try_send(
        &self,
        path: &Path,
        job: Job,
        progress: &Progress,
        sent: &mut Sent,
    ) -> Result<(), String> {
        let mut folder = job.folder;
        if let Some(name) = job.new_folder {
            let address = format!("{}/api/folders", self.address);
            let made: Folder =
                self.read(self.agent.post(address).send_json(json!({ "name": name })))?;
            folder = Some(made.id);
            sent.folder = Some(made);
        }
        let item = match job.saved {
            Some(item) => item,
            None => {
                let item = self.upload(path, job.how, folder, progress)?;
                if item.duplicate {
                    sent.found = Some(item);
                    return Ok(());
                }
                sent.saved = Some(item.clone());
                item
            }
        };
        remember(path, &item.filename);

        let details = json!({
            "ids": [item.id], "title": job.title, "folder_id": folder, "tags": job.tags,
        });
        let address = format!("{}/api/items", self.address);
        let changed: Vec<Item> = self.read(self.agent.patch(address).send_json(details))?;
        if changed.is_empty() {
            return Err("That item is no longer in Swipe.".into());
        }
        Ok(())
    }

    fn upload(
        &self,
        path: &Path,
        how: How,
        folder: Option<i64>,
        progress: &Progress,
    ) -> Result<Item, String> {
        let unreadable = |error: io::Error| format!("Can't read the file: {error}");
        let file = File::open(path).map_err(unreadable)?;
        let size = file.metadata().map_err(unreadable)?.len();
        progress.sent.store(0, Ordering::Relaxed);
        progress.total.store(size, Ordering::Relaxed);

        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut request = match how {
            How::Replace(id) => self
                .agent
                .put(format!("{}/api/items/{id}/file", self.address)),
            _ => self.agent.post(format!("{}/api/upload", self.address)),
        }
        .query("name", name)
        .header("Content-Length", size.to_string());
        if how == How::New {
            request = request.query("skip_duplicate", "true");
        }
        if let (false, Some(folder)) = (matches!(how, How::Replace(_)), folder) {
            request = request.query("folder_id", folder.to_string());
        }

        let mut upload = Upload {
            // The size was promised above, so a file that is still growing is cut off there.
            file: file.take(size),
            progress,
            error: None,
        };
        let answer = request.send(SendBody::from_reader(&mut upload));
        if let Some(error) = upload.error {
            return Err(unreadable(error));
        }
        self.read(answer).map_err(|error| {
            // What a server says about a call it doesn't have.
            if matches!(how, How::Replace(_)) && error == "Swipe says: Not Found" {
                "Your Swipe is too old to replace files. Update it, or save a copy.".into()
            } else {
                error
            }
        })
    }
}

struct Upload<'a> {
    file: io::Take<File>,
    progress: &'a Progress,
    error: Option<io::Error>,
}

impl Read for Upload<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.progress.stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        match self.file.read(buffer) {
            Ok(count) => {
                self.progress
                    .sent
                    .fetch_add(count as u64, Ordering::Relaxed);
                Ok(count)
            }
            Err(error) => {
                self.error = Some(error);
                Err(io::Error::other("the file can't be read"))
            }
        }
    }
}

fn same_bytes(one: impl Read, other: impl Read, stop: &AtomicBool) -> io::Result<bool> {
    let (mut one, mut other) = (BufReader::new(one), BufReader::new(other));
    let (mut left, mut right) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        let count = fill(&mut one, &mut left)?;
        if count != fill(&mut other, &mut right)? || left[..count] != right[..count] {
            return Ok(false);
        }
        if count == 0 {
            return Ok(true);
        }
    }
}

/// Reads until the buffer is full or the end is reached. The network gives any amount at a time.
fn fill(from: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut count = 0;
    while count < buffer.len() {
        match from.read(&mut buffer[count..])? {
            0 => break,
            more => count += more,
        }
    }
    Ok(count)
}

fn escape(name: &str) -> String {
    name.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// sent.txt has a line for every file sent: its name inside Swipe, a tab, its path here.
/// Swipe's names are random, so they also tell one Swipe from another.
fn remember(path: &Path, filename: &str) {
    let Some(folder) = settings::folder() else {
        return;
    };
    let written = fs::create_dir_all(&folder)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder.join("sent.txt"))
        })
        .and_then(|mut list| {
            list.write_all(format!("{filename}\t{}\n", path.display()).as_bytes())
        });
    if let Err(error) = written {
        eprintln!("Could not remember what was sent: {error}");
    }
}

fn remembered(path: &Path) -> Option<String> {
    find_sent(
        &fs::read_to_string(settings::folder()?.join("sent.txt")).ok()?,
        path,
    )
}

fn find_sent(list: &str, path: &Path) -> Option<String> {
    let wanted = path.display().to_string().to_lowercase();
    list.lines()
        .rev()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, path)| path.to_lowercase() == wanted)
        .map(|(filename, _)| filename.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(
            clean_address(" server:8000 ").unwrap(),
            "http://server:8000"
        );
        assert_eq!(
            clean_address("http://10.0.0.2:8000/#a").unwrap(),
            "http://10.0.0.2:8000"
        );
        assert_eq!(clean_address("").unwrap(), "");
        assert!(clean_address("https://server").is_err());
        assert!(clean_address("not an address").is_err());
    }

    #[test]
    fn compares_bytes() {
        let go = AtomicBool::new(false);
        let long = vec![7u8; 200_000];
        let mut changed = long.clone();
        changed[199_999] = 8;
        assert!(same_bytes(&long[..], &long[..], &go).unwrap());
        assert!(!same_bytes(&long[..], &changed[..], &go).unwrap());
        assert!(!same_bytes(&long[..], &long[1..], &go).unwrap());
        assert!(same_bytes(&long[..], &long[..], &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn the_last_time_it_was_sent_counts() {
        let list = "one.jpg\tC:\\a.jpg\ntwo.jpg\tC:\\b.jpg\nthree.jpg\tC:\\A.JPG\nrubbish\n";
        assert_eq!(
            find_sent(list, Path::new("C:\\a.jpg")).unwrap(),
            "three.jpg"
        );
        assert_eq!(find_sent(list, Path::new("C:\\c.jpg")), None);
    }

    #[test]
    fn escapes_old_names() {
        assert_eq!(escape("a b#é.png"), "a%20b%23%C3%A9.png");
    }
}
