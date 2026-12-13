//! The background loop that keeps this PC caught up with its peers.
//!
//! The UI never waits for a network. A worker owns its own SQLite connection,
//! wakes every thirty seconds while sync is on, and reports status through a
//! channel. Turning sync off parks the thread rather than stopping it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use storage::Store;

use crate::db;
use crate::sync::client::HttpPeer;
use crate::sync::protocol::PROTOCOL;

const POLL: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
const IDLE: Duration = Duration::from_secs(3600);
pub const PAGE_SIZE: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub peers: usize,
    pub syncing: bool,
    pub last_synced: Option<Instant>,
    pub error: Option<String>,
    /// Rows applied since the UI last drained. Used to refresh the screens.
    pub applied: u64,
}

#[derive(Clone, Debug)]
pub enum Event {
    Status(Status),
}

enum Command {
    Enabled(bool),
    Now,
    Stop,
}

pub struct Service {
    tx: Sender<Command>,
    rx: Receiver<Event>,
    enabled: bool,
    status: Status,
    worker: Option<JoinHandle<()>>,
}

impl Service {
    pub fn new(db_path: PathBuf) -> Self {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("clinic-sync".to_owned())
            .spawn(move || run(db_path, commands, events))
            .ok();
        if worker.is_none() {
            eprintln!("could not start the sync worker");
        }
        Self {
            tx,
            rx,
            enabled: false,
            status: Status::default(),
            worker,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if !enabled {
            self.status = Status::default();
        }
        let _ = self.tx.send(Command::Enabled(enabled));
    }

    pub fn now(&mut self) {
        let _ = self.tx.send(Command::Now);
    }

    pub fn drain(&mut self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        self.worker.take();
    }
}

fn run(db_path: PathBuf, commands: Receiver<Command>, events: Sender<Event>) {
    let mut store = match open_store(&db_path) {
        Ok(store) => store,
        Err(error) => {
            let _ = events.send(Event::Status(Status {
                error: Some(format!("Could not open the sync database: {error}")),
                ..Status::default()
            }));
            return;
        }
    };

    let mut enabled = false;
    let mut backoff = POLL;
    let mut last_synced: Option<Instant> = None;
    let mut applied_total = 0;

    loop {
        let wait = if enabled { backoff } else { IDLE };
        match commands.recv_timeout(wait) {
            Ok(Command::Stop) => return,
            Ok(Command::Enabled(value)) => {
                enabled = value;
                backoff = POLL;
                if !enabled {
                    let _ = events.send(Event::Status(Status::default()));
                    continue;
                }
            }
            Ok(Command::Now) => backoff = POLL,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !enabled {
            continue;
        }

        let outcome = sync_all(&mut store, &events, &mut last_synced, &mut applied_total);
        backoff = if outcome.ok > 0 || outcome.peers == 0 {
            POLL
        } else {
            (backoff * 2).min(MAX_BACKOFF)
        };
    }
}

struct Outcome {
    peers: usize,
    ok: usize,
}

fn sync_all(
    store: &mut Store,
    events: &Sender<Event>,
    last_synced: &mut Option<Instant>,
    applied_total: &mut u64,
) -> Outcome {
    let peers = match db::sync_peers(store.conn()) {
        Ok(peers) => peers,
        Err(error) => {
            let _ = events.send(Event::Status(Status {
                error: Some(format!("Could not read the peer list: {error}")),
                ..Status::default()
            }));
            return Outcome { peers: 0, ok: 0 };
        }
    };

    let _ = events.send(Event::Status(Status {
        peers: peers.len(),
        syncing: true,
        last_synced: *last_synced,
        applied: *applied_total,
        error: None,
    }));

    let mut ok = 0;
    let mut first_error = None;
    for peer in &peers {
        match sync_peer(store, peer) {
            Ok(applied) => {
                ok += 1;
                *applied_total += applied as u64;
            }
            Err(error) => {
                let message = error.to_string();
                let _ = db::save_sync_cursor(
                    store.conn(),
                    &peer.id,
                    peer.last_pulled_seq,
                    Some(&message),
                );
                if first_error.is_none() {
                    first_error = Some(format!("{}: {message}", peer.display_name()));
                }
            }
        }
    }
    if ok > 0 {
        *last_synced = Some(Instant::now());
    }
    let _ = events.send(Event::Status(Status {
        peers: peers.len(),
        syncing: false,
        last_synced: *last_synced,
        applied: *applied_total,
        error: first_error,
    }));
    Outcome {
        peers: peers.len(),
        ok,
    }
}

fn sync_peer(store: &mut Store, peer: &db::SyncPeer) -> Result<usize> {
    let link = HttpPeer::new(&peer.host, peer.port, &peer.token);
    let mut since = peer.last_pulled_seq;
    let mut applied = 0;
    loop {
        let page = link.pull(since, PAGE_SIZE)?;
        if page.protocol != PROTOCOL {
            bail!(
                "peer speaks sync protocol {}, this clinic speaks {PROTOCOL}",
                page.protocol
            );
        }
        let previous = since;
        applied +=
            db::apply_rows(store.conn(), &page.rows).context("applying a page from a peer")?;
        since = page.next_seq;
        // Saved per page: a crash midway replays only the last page, and
        // insert-or-ignore by id makes the replay harmless.
        db::save_sync_cursor(store.conn(), &peer.id, since, None)?;
        if !page.has_more {
            return Ok(applied);
        }
        if since <= previous {
            bail!("the peer said there was more but did not advance the cursor");
        }
    }
}

fn open_store(path: &Path) -> Result<Store> {
    let store = Store::open(path)?;
    store
        .conn()
        .execute_batch("PRAGMA busy_timeout = 500; PRAGMA synchronous = FULL;")
        .context("configuring the sync database connection")?;
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{self, APPLICATION_ID, MIGRATIONS, create_patient};
    use crate::lan::{Listener, Routes};

    fn temp_db(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "clinic-sync-worker-{name}-{}-{:?}.db",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut store = Store::open(&path).expect("open");
        store.claim_application_id(APPLICATION_ID).expect("app id");
        store.migrate(MIGRATIONS).expect("migrate");
        path
    }

    #[test]
    fn a_worker_pulls_a_page_from_a_listening_peer() {
        let token = lan_http::pairing::generate();
        let a_path = temp_db("a");
        {
            let store = Store::open(&a_path).expect("open a");
            create_patient(store.conn(), "Anna", "071", None, "", "").expect("patient");
        }
        let listener = Listener::start(
            0,
            Routes {
                token: token.clone(),
                device_name: "Front desk".to_owned(),
                device_id: "device-a".to_owned(),
            },
            &a_path,
        )
        .expect("listener");

        let b_path = temp_db("b");
        {
            let store = Store::open(&b_path).expect("open b");
            db::sync::add_sync_peer(
                store.conn(),
                "Front desk",
                "127.0.0.1",
                listener.port(),
                &token,
            )
            .expect("peer");
        }

        let mut service = Service::new(b_path.clone());
        service.set_enabled(true);
        service.now();
        let mut applied = 0;
        for _ in 0..50 {
            for event in service.drain() {
                let Event::Status(status) = event;
                applied = applied.max(status.applied);
            }
            if applied > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(applied > 0, "the worker should apply a page");

        let b = Store::open(&b_path).expect("reopen b");
        let count: i64 = b
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM patients WHERE full_name = 'Anna'",
                [],
                |row| row.get(0),
            )
            .expect("count");
        assert_eq!(count, 1);
        drop(service);
        drop(listener);
        let _ = std::fs::remove_file(&a_path);
        let _ = std::fs::remove_file(&b_path);
    }
}
