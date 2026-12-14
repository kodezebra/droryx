//! The HTTP side of pulling from one peer.
//!
//! Only the transport lives here: `lan-http` puts a JSON body on a socket and
//! reads one back. The cursor loop in `service` knows nothing about sockets.

use anyhow::{Context as _, Result};
use lan_http::client::{Client, Endpoint, Request};

use crate::sync::protocol::{PROTOCOL, PairRequest, PairResponse, Ping, PullRequest, PullResponse};

pub struct HttpPeer {
    client: Client,
    endpoint: Endpoint,
    token: String,
}

impl HttpPeer {
    pub fn new(host: &str, port: u16, token: &str) -> Self {
        Self {
            client: Client::new(),
            endpoint: Endpoint::new(host, port),
            token: token.to_owned(),
        }
    }

    /// Is anyone answering at this address with this code? The answer carries
    /// the peer's real name and id, which pairing and diagnostics trust more
    /// than anything typed by hand.
    pub fn ping(&self) -> Result<Ping> {
        let response = self.post("/v1/ping", Vec::new())?;
        let ping: Ping =
            serde_json::from_slice(&response.body).context("the peer's answer is not a ping")?;
        if ping.protocol != PROTOCOL {
            anyhow::bail!(
                "peer speaks sync protocol {}, this clinic speaks {PROTOCOL}",
                ping.protocol
            );
        }
        Ok(ping)
    }

    /// Ask the peer to pair back. `header_token` is the peer's code (typed
    /// once by a person); the body offers our own identity and code.
    pub fn pair(&self, request: &PairRequest) -> Result<PairResponse> {
        let body = serde_json::to_vec(request)?;
        let response = self.post("/v1/pair", body)?;
        let answer: PairResponse = serde_json::from_slice(&response.body)
            .context("the peer's answer is not a pairing response")?;
        Ok(answer)
    }

    pub fn pull(&self, since_seq: i64, limit: usize) -> Result<PullResponse> {
        let body = serde_json::to_vec(&PullRequest {
            protocol: PROTOCOL,
            since_seq,
            limit,
        })?;
        let response = self.post("/v1/sync/pull", body)?;
        serde_json::from_slice(&response.body).context("the peer's answer is not a pull response")
    }

    fn post(&self, path: &str, body: Vec<u8>) -> Result<lan_http::client::Response> {
        let request = Request::post(path, body).with_token(self.token.clone());
        self.client
            .request(&self.endpoint, &request)
            .with_context(|| {
                format!(
                    "asking {}:{} {}",
                    self.endpoint.host, self.endpoint.port, path
                )
            })
    }
}

/// Turn a transport failure into the words a clinic sees. The raw message is
/// kept after the dash for anyone diagnosing by hand.
pub fn friendly(error: &anyhow::Error) -> String {
    let message = error.to_string();
    let chained = format!("{error:#}");
    let words = if chained.contains("peer answered 401") || chained.contains("bad pairing code") {
        "Wrong pairing code. Check the code on the other PC and pair again"
    } else if chained.contains("peer answered 404") {
        "That PC is running an older version without automatic pairing"
    } else if chained.contains("peer answered") {
        "The other PC answered but something went wrong"
    } else if chained.contains("timed out")
        || chained.contains("Connection refused")
        || chained.contains("connection refused")
        || chained.contains("os error 10061")
        || chained.contains("os error 111")
    {
        "Not reachable. Is sync turned on there, and are both PCs on the same network?"
    } else {
        "Could not reach the other PC"
    };
    if message.contains(words) {
        message
    } else {
        format!("{words} ({message})")
    }
}
