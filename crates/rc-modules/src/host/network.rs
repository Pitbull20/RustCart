//! Requests to the outside.

use super::State;
use crate::bindings::host::http_client;
use crate::net::{MAX_BODY, Upstream, check_url};
use std::time::Duration;
use wasmtime::Result;

impl http_client::Host for State {
    async fn send(&mut self, req: http_client::Request) -> Result<std::result::Result<http_client::Response, http_client::HttpError>> {
        use http_client::{HttpError, Response};
        self.charge()?;
        let url = match check_url(&req.url, &self.env.manifest.permissions.net) {
            Ok(url) => url,
            Err(why) => return Ok(Err(HttpError::Denied(why))),
        };
        let body = req.body.unwrap_or_default();
        let (client, target) = match &self.env.upstream {
            Upstream::Internet(c) => (c.clone(), url.to_string()),
            #[cfg(feature = "testing")]
            Upstream::Canned(reply) => return Ok(Ok(Response { status: 200, headers: vec![], body: reply(url.path(), &body) })),
            #[cfg(feature = "testing")]
            Upstream::Mock { client, base } => {
                let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
                (client.clone(), format!("{base}/{}{}{query}", url.host_str().unwrap_or(""), url.path()))
            }
        };
        let Ok(method) = req.method.parse::<reqwest::Method>() else {
            return Ok(Err(HttpError::Denied("unknown method".into())));
        };
        let limit = Duration::from_millis(req.timeout_ms.clamp(1, 60_000).into());
        let mut builder = client.request(method, target).timeout(limit).body(body);
        for (k, v) in &req.headers {
            // Host and length are up to the client: otherwise a module could reach another site at the same address.
            if ["host", "content-length", "transfer-encoding", "connection"].contains(&k.to_ascii_lowercase().as_str()) {
                continue;
            }
            builder = builder.header(k, v);
        }
        let run = async {
            let mut res = builder.send().await?;
            let status = res.status().as_u16();
            let headers = res.headers().iter().filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_string()))).collect();
            let mut out = Vec::new();
            while let Some(chunk) = res.chunk().await? {
                if out.len() + chunk.len() > MAX_BODY {
                    return Ok(Err(HttpError::TooLarge));
                }
                out.extend_from_slice(&chunk);
            }
            Ok(Ok(Response { status, headers, body: out }))
        };
        Ok(run.await.unwrap_or_else(|e| Err(network_error(e))))
    }
}
fn network_error(e: reqwest::Error) -> http_client::HttpError {
    use http_client::HttpError;
    if e.is_timeout() {
        return HttpError::Timeout;
    }
    // The text of the resolver is deep in the chain of causes.
    let mut cause: Option<&dyn std::error::Error> = Some(&e);
    while let Some(c) = cause {
        if c.to_string().contains("internal or unknown address") {
            return HttpError::Denied(c.to_string());
        }
        cause = c.source();
    }
    HttpError::Network(e.without_url().to_string())
}
