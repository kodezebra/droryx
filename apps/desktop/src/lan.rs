//! The one LAN listener. A peer pulls from this socket; this PC pulls from its
//! configured peers. No discovery, no accounts — the pairing token is the only
//! secret and it travels in a header, never in the URL.

use std::path::Path;

use anyhow::Result;
use lan_http::server::{Incoming, Reply, Server};
use storage::Store;

use crate::db;
use crate::sync::client::HttpPeer;
use crate::sync::protocol::{PROTOCOL, PairRequest, PairResponse, Ping, PullRequest, PullResponse};

const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_PAGE: usize = 200;

pub struct Routes {
    pub token: String,
    pub device_name: String,
    pub device_id: String,
}

pub struct Listener {
    server: Server,
}

impl Listener {
    pub fn start(port: u16, routes: Routes, db_path: &Path) -> Result<Self, String> {
        // The listener owns its connection: the UI is writing visits while a
        // peer reads a page, and sharing one connection would put the network
        // in the path of the next check-in.
        let store =
            Store::open(db_path).map_err(|error| format!("Could not open clinic.db: {error}"))?;
        let mut handler = Handler { store, routes };
        let server = Server::bind(port, MAX_BODY, move |incoming| handler.handle(incoming))
            .map_err(|error| format!("Could not listen on port {port}: {error}"))?;
        Ok(Self { server })
    }

    /// The bound port, for diagnostics. The listener is held for its `Drop`,
    /// which stops the worker thread when sync is switched off.
    #[allow(dead_code)]
    pub fn port(&self) -> u16 {
        self.server.port()
    }
}

struct Handler {
    store: Store,
    routes: Routes,
}

impl Handler {
    fn handle(&mut self, incoming: Incoming) -> Reply {
        if incoming.method != "POST" {
            return Reply::json(405, r#"{"ok":false,"error":"post required"}"#);
        }
        if !self.authorized(&incoming) {
            return Reply::json(401, r#"{"ok":false,"error":"bad pairing code"}"#);
        }
        match incoming.path.as_str() {
            "/v1/ping" => self.ping(),
            "/v1/pair" => self.pair(&incoming),
            "/v1/sync/pull" => self.pull(&incoming),
            _ => Reply::json(404, r#"{"ok":false,"error":"no such route"}"#),
        }
    }

    fn authorized(&self, incoming: &Incoming) -> bool {
        incoming
            .header("x-till-token")
            .is_some_and(|token| lan_http::token::matches(&self.routes.token, token))
    }

    fn ping(&self) -> Reply {
        let body = Ping {
            protocol: PROTOCOL,
            device_id: self.routes.device_id.clone(),
            device_name: self.routes.device_name.clone(),
        };
        Reply::json(200, serde_json::to_vec(&body).unwrap_or_default())
    }

    /// Pair back with a PC that presented our code. The header check above
    /// already proved knowledge of our code; now verify the claimed address
    /// really answers with the offered code, then remember that PC as a
    /// peer. Only then hand back our identity.
    fn pair(&mut self, incoming: &Incoming) -> Reply {
        let request: PairRequest = match serde_json::from_slice(&incoming.body) {
            Ok(request) => request,
            Err(_) => return Reply::json(400, r#"{"ok":false,"error":"expected a pair request"}"#),
        };
        if request.protocol != 0 && request.protocol != PROTOCOL {
            return Reply::json(400, r#"{"ok":false,"error":"protocol mismatch"}"#);
        }
        let Some(token) = lan_http::pairing::normalize(&request.token) else {
            return Reply::json(400, r#"{"ok":false,"error":"bad pairing offer"}"#);
        };
        if request.device_id.is_empty()
            || request.device_id == self.routes.device_id
            || request.host.trim().is_empty()
            || request.port == 0
        {
            return Reply::json(400, r#"{"ok":false,"error":"bad pairing offer"}"#);
        }
        // Believe the address only once it answers a ping with its own code.
        let claimant = HttpPeer::new(request.host.trim(), request.port, &token);
        match claimant.ping() {
            Ok(ping) if ping.device_id == request.device_id => {}
            _ => {
                return Reply::json(
                    400,
                    r#"{"ok":false,"error":"offered address did not answer"}"#,
                );
            }
        }
        if let Err(error) = db::add_or_update_peer(
            self.store.conn(),
            Some(&request.device_id),
            &request.device_name,
            request.host.trim(),
            request.port,
            &token,
        ) {
            eprintln!("pairing: could not save peer: {error}");
            return Reply::json(500, r#"{"ok":false,"error":"could not save the pairing"}"#);
        }
        let body = PairResponse {
            protocol: PROTOCOL,
            device_id: self.routes.device_id.clone(),
            device_name: self.routes.device_name.clone(),
            token: self.routes.token.clone(),
        };
        Reply::json(200, serde_json::to_vec(&body).unwrap_or_default())
    }

    fn pull(&self, incoming: &Incoming) -> Reply {
        let request: PullRequest = match serde_json::from_slice(&incoming.body) {
            Ok(request) => request,
            Err(_) => return Reply::json(400, r#"{"ok":false,"error":"expected a pull request"}"#),
        };
        if request.protocol != 0 && request.protocol != PROTOCOL {
            return Reply::json(
                400,
                format!(r#"{{"ok":false,"error":"protocol {}"}}"#, request.protocol),
            );
        }
        let limit = request.limit.clamp(1, MAX_PAGE);
        let page = match db::pull_page(self.store.conn(), request.since_seq, limit) {
            Ok(page) => page,
            Err(_) => {
                return Reply::json(500, r#"{"ok":false,"error":"could not read the feed"}"#);
            }
        };
        let body = PullResponse {
            protocol: PROTOCOL,
            device_id: self.routes.device_id.clone(),
            device_name: self.routes.device_name.clone(),
            rows: page.rows,
            next_seq: page.next_seq,
            has_more: page.has_more,
        };
        Reply::json(200, serde_json::to_vec(&body).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{APPLICATION_ID, MIGRATIONS, create_patient};
    use lan_http::client::Request;
    use std::path::PathBuf;

    fn temp_db() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "clinic-sync-http-{}-{:?}.db",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut store = Store::open(&path).expect("open");
        store.claim_application_id(APPLICATION_ID).expect("app id");
        store.migrate(MIGRATIONS).expect("migrate");
        create_patient(store.conn(), "Anna", "071", None, "", "").expect("patient");
        path
    }

    #[test]
    fn a_pair_with_the_code_can_pull_a_page() {
        let path = temp_db();
        let token = lan_http::pairing::generate();
        let routes = Routes {
            token: token.clone(),
            device_name: "Front desk".to_owned(),
            device_id: "device-abc".to_owned(),
        };
        let listener = Listener::start(0, routes, &path).expect("listener");
        let endpoint = lan_http::Endpoint::new("127.0.0.1", listener.port());
        let client = lan_http::Client::new();

        let body = serde_json::to_vec(&PullRequest {
            protocol: PROTOCOL,
            since_seq: 0,
            limit: 50,
        })
        .expect("request");
        let response = client
            .request(
                &endpoint,
                &Request::post("/v1/sync/pull", body).with_token(token.clone()),
            )
            .expect("pull");
        let page: PullResponse = serde_json::from_slice(&response.body).expect("response");
        assert!(page.rows.iter().any(|row| {
            row.table == "patients" && row.columns["full_name"] == serde_json::json!("Anna")
        }));

        let wrong = client.request(
            &endpoint,
            &Request::post("/v1/sync/pull", Vec::new()).with_token(lan_http::pairing::generate()),
        );
        assert!(wrong.is_err(), "a wrong pairing code must be refused");
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }
}
