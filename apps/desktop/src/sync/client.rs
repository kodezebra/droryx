//! The HTTP side of pulling from one peer.
//!
//! Only the transport lives here: `lan-http` puts a JSON body on a socket and
//! reads one back. The cursor loop in `service` knows nothing about sockets.

use anyhow::{Context as _, Result};
use lan_http::client::{Client, Endpoint, Request};

use crate::sync::protocol::{PullRequest, PullResponse};

const PULL_PATH: &str = "/v1/sync/pull";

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

    pub fn pull(&self, since_seq: i64, limit: usize) -> Result<PullResponse> {
        let body = serde_json::to_vec(&PullRequest {
            protocol: crate::sync::protocol::PROTOCOL,
            since_seq,
            limit,
        })?;
        let request = Request::post(PULL_PATH, body).with_token(self.token.clone());
        let response = self
            .client
            .request(&self.endpoint, &request)
            .with_context(|| {
                format!(
                    "asking {}:{} for a page",
                    self.endpoint.host, self.endpoint.port
                )
            })?;
        serde_json::from_slice(&response.body).context("the peer's answer is not a pull response")
    }
}
