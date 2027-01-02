//! The HTTP server of the UI. It answers GET and POST requests to a loopback name, on a loopback
//! address, one at a time. It refuses a POST from a page of another site, as [`super::forms`] says.
//!
//! tiny_http is the HTTP building block: it parses requests and writes responses, with no async
//! runtime. A framework such as axum with tokio could replace it, and brings far more than a
//! server for one person needs.

use super::Ui;
use anyhow::{Context, Result, anyhow, ensure};
use std::io::Read;
use std::net::SocketAddr;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

/// The longest time between two calls of `between`.
const CHECK: Duration = Duration::from_secs(1);

/// The most bytes in the body of a form.
const MAX_FORM: u64 = 1 << 20;

/// Serves the UI on `addr`, which must be a loopback address, without end. Calls `ready` with
/// the address that the server listens on, before the first request. Calls `between` after each
/// request, and at least each [`CHECK`].
pub fn serve(
    ui: &Ui,
    addr: SocketAddr,
    ready: impl FnOnce(SocketAddr) -> Result<()>,
    mut between: impl FnMut(),
) -> Result<()> {
    ensure!(
        addr.ip().is_loopback(),
        "the UI listens only on a loopback address, such as 127.0.0.1, not on {addr}: reach it \
         from another host through an SSH tunnel"
    );
    let server = Server::http(addr).map_err(|e| anyhow!("cannot listen on {addr}: {e}"))?;
    let addr = server
        .server_addr()
        .to_ip()
        .context("the server has no IP address")?;
    ready(addr)?;
    loop {
        between();
        let Some(mut request) = server
            .recv_timeout(CHECK)
            .context("cannot receive a request")?
        else {
            continue;
        };
        let answer = answer(ui, &mut request);
        let mut response = Response::from_string(answer.body)
            .with_status_code(answer.status)
            .with_header(header("Content-Type", answer.content_type))
            // A browser reads a file as its type says, so it does not read a transcript as HTML.
            .with_header(header("X-Content-Type-Options", "nosniff"));
        for (name, value) in &answer.headers {
            response.add_header(header(name, value));
        }
        // A client that went away does not stop the server.
        let _ = request.respond(response);
    }
}

/// The answer to `request`.
fn answer(ui: &Ui, request: &mut Request) -> super::Response {
    let field = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str().to_string())
    };
    let Some(host) = field("Host").filter(|host| loopback_name(host)) else {
        return plain(
            403,
            "The UI answers only requests to a loopback name, such as 127.0.0.1 or localhost.",
        );
    };
    let origin = field("Origin");
    let auth = field("Authorization");
    match request.method() {
        Method::Get => ui.get(request.url(), auth.as_deref()),
        Method::Post => {
            // A browser sends the origin of the page of a form. A client that sends none needs
            // the key of the owner and the secret of the forms all the same.
            if origin.is_some_and(|origin| origin != format!("http://{host}")) {
                return plain(403, "The UI refuses a form from a page of another site.");
            }
            let mut body = String::new();
            let read = request
                .as_reader()
                .take(MAX_FORM + 1)
                .read_to_string(&mut body);
            if read.is_err() || body.len() as u64 > MAX_FORM {
                return plain(400, "The form is not text, or it is too long.");
            }
            let url = request.url();
            ui.post(
                url.split_once('?').map_or(url, |(path, _)| path),
                auth.as_deref(),
                &body,
            )
        }
        _ => plain(
            405,
            "The UI answers only GET requests and POST requests of forms.",
        ),
    }
}

/// The host of a Host header is a loopback name, with any port. A web page of another site that
/// resolves to a loopback address sends the name of that site, so it cannot read the UI.
fn loopback_name(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    ["localhost", "127.0.0.1", "[::1]"].contains(&name)
}

fn plain(status: u16, text: &str) -> super::Response {
    super::Response {
        status,
        content_type: "text/plain; charset=utf-8",
        body: format!("{text}\n"),
        headers: Vec::new(),
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("the header is valid")
}
