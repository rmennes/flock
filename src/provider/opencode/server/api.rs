//! Authenticated GET requests to a server on loopback.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::de::DeserializeOwned;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(1);
const USERNAME: &str = "opencode";

pub(super) fn new_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // A proxy from the environment or a redirect would carry the password elsewhere.
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build()
        .new_agent()
}

pub(super) struct Api<'a> {
    agent: &'a ureq::Agent,
    base_url: String,
    authorization: Option<String>,
}

impl<'a> Api<'a> {
    pub(super) fn new(agent: &'a ureq::Agent, address: SocketAddr, password: Option<&str>) -> Self {
        Self {
            agent,
            base_url: format!("http://{address}"),
            authorization: password.map(|password| {
                format!(
                    "Basic {}",
                    STANDARD.encode(format!("{USERNAME}:{password}"))
                )
            }),
        }
    }

    pub(super) fn get<T: DeserializeOwned>(
        &self,
        route: &str,
        query: &[(&str, &str)],
    ) -> anyhow::Result<T> {
        self.get_if_found(route, query)?
            .with_context(|| format!("OpenCode server has no route {route}"))
    }

    /// `None` when the server answers 404.
    pub(super) fn get_if_found<T: DeserializeOwned>(
        &self,
        route: &str,
        query: &[(&str, &str)],
    ) -> anyhow::Result<Option<T>> {
        let mut request = self.agent.get(format!("{}{route}", self.base_url));
        for &(key, value) in query {
            request = request.query(key, value);
        }
        if let Some(authorization) = &self.authorization {
            request = request.header("authorization", authorization);
        }
        let mut response = request
            .call()
            .with_context(|| format!("requesting {route} from the OpenCode server"))?;
        match response.status().as_u16() {
            200 => {}
            404 => return Ok(None),
            status => bail!("OpenCode server answered {status} to {route}"),
        }
        let body = response
            .body_mut()
            .read_to_vec()
            .with_context(|| format!("reading {route} from the OpenCode server"))?;
        // serde's message can quote values from the body, which holds prompts and commands.
        serde_json::from_slice(&body).map(Some).map_err(|error| {
            anyhow!(
                "OpenCode server sent an unexpected response to {route} (line {}, column {})",
                error.line(),
                error.column()
            )
        })
    }
}
