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
use crate::sync::client::{HttpPeer, friendly};
use crate::sync::protocol::{PROTOCOL, PairRequest};

const POLL: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
const IDLE: Duration = Duration::from_secs(3600);
pub const PAGE_SIZE: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub syncing: bool,
    pub last_synced: Option<Instant>,
    pub error: Option<String>,
    /// Rows applied since the UI last drained. Used to refresh the screens.
    pub applied: u64,
}

#[derive(Clone, Debug)]
pub enum Event {
    Status(Status),
    /// Human words for a finished pairing attempt (success notice or the
    /// reason it failed), shown in Settings where the tap happened.
    PairResult(Result<String, String>),
}

/// Everything the worker needs to pair with one PC on the UI's behalf.
#[derive(Clone, Debug)]
pub struct PairJob {
    pub host: String,
    pub port: u16,
    /// The other PC's code, typed or picked from discovery. Once only.
    pub code: String,
    pub name_hint: String,
    pub my_device_id: String,
    pub my_name: String,
    pub my_host: String,
    pub my_port: u16,
    pub my_token: String,
}

enum Command {
    Enabled(bool),
    Now,
    Pair(PairJob),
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

    pub fn pair(&mut self, job: PairJob) {
        let _ = self.tx.send(Command::Pair(job));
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
            Ok(Command::Pair(job)) => {
                let result = pair_peer(&mut store, &job);
                let paired = result.is_ok();
                let _ = events.send(Event::PairResult(result));
                if paired && enabled {
                    // Land the first pages now, not at the next poll.
                    let _ = sync_all(&mut store, &events, &mut last_synced, &mut applied_total);
                    backoff = POLL;
                }
                continue;
            }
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
                let message = friendly(&error);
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

/// Pair with one PC: the mutual handshake first, and only an older PC
/// without `/v1/pair` falls back to the classic one-way row.
fn pair_peer(store: &mut Store, job: &PairJob) -> Result<String, String> {
    let code = lan_http::pairing::normalize(&job.code)
        .ok_or_else(|| "That pairing code is not valid. Check it on the other PC".to_owned())?;
    if job.my_host.trim().is_empty() {
        return Err(
            "This PC has no LAN address, so the other PC cannot pair back. Check it is on the network"
                .to_owned(),
        );
    }
    let peer = HttpPeer::new(&job.host, job.port, &code);
    let offer = PairRequest {
        protocol: PROTOCOL,
        device_id: job.my_device_id.clone(),
        device_name: job.my_name.clone(),
        host: job.my_host.clone(),
        port: job.my_port,
        token: job.my_token.clone(),
    };
    match peer.pair(&offer) {
        Ok(answer) => {
            let name = if answer.device_name.trim().is_empty() {
                job.name_hint.clone()
            } else {
                answer.device_name
            };
            db::add_or_update_peer(
                store.conn(),
                Some(&answer.device_id),
                &name,
                &job.host,
                job.port,
                &code,
            )
            .map_err(|error| error.to_string())?;
            Ok(format!(
                "Paired with {name}. Both PCs now sync on their own."
            ))
        }
        Err(error) if format!("{error:#}").contains("peer answered 404") => {
            db::add_or_update_peer(
                store.conn(),
                None,
                &job.name_hint,
                &job.host,
                job.port,
                &code,
            )
            .map_err(|error| error.to_string())?;
            Ok(format!(
                "Paired with {}. That PC runs an older version, so pairing is one-way until it is updated.",
                job.name_hint
            ))
        }
        Err(error) => Err(friendly(&error)),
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
                if let Event::Status(status) = event {
                    applied = applied.max(status.applied);
                }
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

    fn pair_job(
        host: &str,
        port: u16,
        code: &str,
        my_host: &str,
        my_port: u16,
        my_token: &str,
    ) -> PairJob {
        PairJob {
            host: host.to_owned(),
            port,
            code: code.to_owned(),
            name_hint: "Back office".to_owned(),
            my_device_id: "device-a".to_owned(),
            my_name: "Front desk".to_owned(),
            my_host: my_host.to_owned(),
            my_port,
            my_token: my_token.to_owned(),
        }
    }

    /// Two listening PCs, pair once with B's code: both sides must end up
    /// with a peer row for the other, and B must learn A's address by
    /// pinging it back rather than trusting the claim.
    #[test]
    fn one_code_pairs_both_directions() {
        let token_a = lan_http::pairing::generate();
        let token_b = lan_http::pairing::generate();
        let a_path = temp_db("pair-a");
        let a_listener = Listener::start(
            0,
            Routes {
                token: token_a.clone(),
                device_name: "Front desk".to_owned(),
                device_id: "device-a".to_owned(),
            },
            &a_path,
        )
        .expect("listener a");
        let a_listener_port = a_listener.port();
        let b_path = temp_db("pair-b");
        let b_listener = Listener::start(
            0,
            Routes {
                token: token_b.clone(),
                device_name: "Back office".to_owned(),
                device_id: "device-b".to_owned(),
            },
            &b_path,
        )
        .expect("listener b");

        let mut service = Service::new(a_path.clone());
        service.set_enabled(true);
        service.pair(pair_job(
            "127.0.0.1",
            b_listener.port(),
            &token_b,
            "127.0.0.1",
            a_listener.port(),
            &token_a,
        ));
        let mut result = None;
        for _ in 0..80 {
            for event in service.drain() {
                if let Event::PairResult(outcome) = event {
                    result = Some(outcome);
                }
            }
            if result.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let message = result
            .expect("pairing result")
            .expect("pairing should succeed");
        assert!(message.contains("Back office"), "{message}");
        drop(service);

        let a = Store::open(&a_path).expect("reopen a");
        let a_peers = db::sync_peers(a.conn()).expect("a peers");
        assert_eq!(a_peers.len(), 1);
        assert_eq!(a_peers[0].device_id.as_deref(), Some("device-b"));
        assert_eq!(a_peers[0].token, token_b);

        drop(a_listener);
        drop(b_listener);
        let b = Store::open(&b_path).expect("reopen b");
        let b_peers = db::sync_peers(b.conn()).expect("b peers");
        assert_eq!(b_peers.len(), 1, "B pairs back from the same handshake");
        assert_eq!(b_peers[0].device_id.as_deref(), Some("device-a"));
        assert_eq!(b_peers[0].token, token_a);
        assert_eq!(b_peers[0].port, a_listener_port);
        let _ = std::fs::remove_file(&a_path);
        let _ = std::fs::remove_file(&b_path);
    }

    /// Pairing is only half the story: a patient written on A must reach B,
    /// and one written on B must reach A. Both directions use the same pull
    /// loop, so this is the test that would have caught missing data.
    #[test]
    fn paired_pcs_copy_changes_both_ways() {
        let token_a = lan_http::pairing::generate();
        let token_b = lan_http::pairing::generate();
        let a_path = temp_db("flow-a");
        let b_path = temp_db("flow-b");
        {
            let store = Store::open(&a_path).expect("open a");
            create_patient(store.conn(), "Anna", "071", None, "", "").expect("patient on a");
        }
        let a_listener = Listener::start(
            0,
            Routes {
                token: token_a.clone(),
                device_name: "Front desk".to_owned(),
                device_id: "device-a".to_owned(),
            },
            &a_path,
        )
        .expect("listener a");
        let a_port = a_listener.port();
        let b_listener = Listener::start(
            0,
            Routes {
                token: token_b.clone(),
                device_name: "Back office".to_owned(),
                device_id: "device-b".to_owned(),
            },
            &b_path,
        )
        .expect("listener b");
        let b_port = b_listener.port();

        let mut service_a = Service::new(a_path.clone());
        service_a.set_enabled(true);
        service_a.pair(pair_job(
            "127.0.0.1",
            b_port,
            &token_b,
            "127.0.0.1",
            a_port,
            &token_a,
        ));
        let mut paired = false;
        for _ in 0..80 {
            for event in service_a.drain() {
                if let Event::PairResult(Ok(_)) = event {
                    paired = true;
                }
            }
            if paired {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(paired, "pairing should succeed");

        let mut service_b = Service::new(b_path.clone());
        service_b.set_enabled(true);
        service_b.now();
        let mut arrived = false;
        for _ in 0..80 {
            let b = Store::open(&b_path).expect("reopen b");
            let count: i64 = b
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM patients WHERE full_name = 'Anna'",
                    [],
                    |row| row.get(0),
                )
                .expect("count");
            if count > 0 {
                arrived = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(arrived, "B should receive A's patient");

        {
            let store = Store::open(&b_path).expect("open b again");
            create_patient(store.conn(), "Bobby", "072", None, "", "").expect("patient on b");
        }
        service_a.now();
        let mut arrived = false;
        for _ in 0..80 {
            let a = Store::open(&a_path).expect("reopen a");
            let count: i64 = a
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM patients WHERE full_name = 'Bobby'",
                    [],
                    |row| row.get(0),
                )
                .expect("count");
            if count > 0 {
                arrived = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(arrived, "A should receive B's patient");

        drop(service_b);
        drop(service_a);
        drop(b_listener);
        drop(a_listener);
        let _ = std::fs::remove_file(&a_path);
        let _ = std::fs::remove_file(&b_path);
    }

    #[test]
    fn a_wrong_code_pairs_nothing() {
        let token_b = lan_http::pairing::generate();
        let b_path = temp_db("pair-wrong-b");
        let b_listener = Listener::start(
            0,
            Routes {
                token: token_b,
                device_name: "Back office".to_owned(),
                device_id: "device-b".to_owned(),
            },
            &b_path,
        )
        .expect("listener b");
        let a_path = temp_db("pair-wrong-a");
        let mut store = Store::open(&a_path).expect("open a");
        let wrong = lan_http::pairing::generate();
        let job = pair_job(
            "127.0.0.1",
            b_listener.port(),
            &wrong,
            "127.0.0.1",
            47_832,
            &lan_http::pairing::generate(),
        );
        let error = pair_peer(&mut store, &job).expect_err("wrong code must fail");
        assert!(error.contains("Wrong pairing code"), "{error}");
        assert!(db::sync_peers(store.conn()).expect("peers").is_empty());
        drop(store);
        drop(b_listener);
        let b = Store::open(&b_path).expect("reopen b");
        assert!(
            db::sync_peers(b.conn()).expect("b peers").is_empty(),
            "the receiver must not remember a refused pairing"
        );
        let _ = std::fs::remove_file(&a_path);
        let _ = std::fs::remove_file(&b_path);
    }
}
