//! Tests of the command `fab ui`, run as a separate process against a store in a temporary
//! directory.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// `fab` with a fab home, the actor `tester`, and a token.
fn fab(home: &Path) -> Command {
    fab_at(Path::new(env!("CARGO_BIN_EXE_fab")), home)
}

/// [`fab`] with the binary at `exe`.
fn fab_at(exe: &Path, home: &Path) -> Command {
    let mut command = Command::new(exe);
    command
        .env("FAB_HOME", home)
        .env("FAB_ACTOR", "tester")
        .env("FAB_OAUTH_TOKEN", "TOKEN-VALUE")
        .env_remove("FAB_STORE")
        .env_remove("FAB_READ_ONLY")
        .env_remove("FAB_UI_ADDR");
    command
}

/// Kills the server at the end of a test, also when the test fails.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts `fab ui` on a free port of 127.0.0.1, and gives the server and its address.
fn start(mut command: Command) -> (Server, String) {
    let mut child = command
        .args(["ui", "--addr", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let server = Server(child);
    // The command prints one JSON object, and then serves.
    let mut printed = String::new();
    let mut stdout = BufReader::new(stdout);
    while !printed.ends_with("}\n") {
        assert!(stdout.read_line(&mut printed).unwrap() > 0, "{printed}");
    }
    let started: serde_json::Value = serde_json::from_str(&printed).unwrap();
    let url = started["url"].as_str().unwrap();
    let addr = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix('/'))
        .unwrap_or_else(|| panic!("{url}"));
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    (server, addr.to_string())
}

/// Sends a request to the server at `addr`, and gives the whole response.
fn request(addr: &str, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn the_ui_serves_the_pages_of_the_store_on_the_loopback_address() {
    let home = tempfile::tempdir().unwrap();
    let added = fab(home.path())
        .args(["task", "add", "--title", "A <task>"])
        .output()
        .unwrap();
    assert!(added.status.success());
    let (_server, addr) = start(fab(home.path()));
    let addr = addr.as_str();
    let page = request(
        addr,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("text/html; charset=utf-8"), "{page}");
    assert!(page.contains("A &lt;task&gt;"), "{page}");
    let put = request(
        addr,
        "PUT / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
    );
    assert!(put.starts_with("HTTP/1.1 405"), "{put}");
    // Through an SSH tunnel, the port of the host name can be another port.
    let tunnel = request(
        addr,
        "GET / HTTP/1.1\r\nHost: localhost:8000\r\nConnection: close\r\n\r\n",
    );
    assert!(tunnel.starts_with("HTTP/1.1 200"), "{tunnel}");
    // A web page of another site that resolves to this address cannot read the UI.
    let rebound = request(
        addr,
        "GET / HTTP/1.1\r\nHost: example.com:7070\r\nConnection: close\r\n\r\n",
    );
    assert!(rebound.starts_with("HTTP/1.1 403"), "{rebound}");
}

#[test]
fn the_ui_does_not_listen_on_an_address_that_is_not_loopback() {
    let home = tempfile::tempdir().unwrap();
    fab(home.path()).args(["task", "list"]).output().unwrap();
    let out = fab(home.path())
        .args(["ui", "--addr", "0.0.0.0:0"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("loopback"), "{err}");
}

#[test]
fn the_ui_does_not_make_a_store() {
    let home = tempfile::tempdir().unwrap();
    let out = fab(home.path())
        .args(["ui", "--addr", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!home.path().join("store.db").exists());
}

#[test]
fn the_ui_runs_the_new_binary_when_its_file_changes() {
    let home = tempfile::tempdir().unwrap();
    fab(home.path()).args(["task", "list"]).output().unwrap();
    // A directory in the target directory, where a test can run a program, unlike /tmp on some hosts.
    let bin = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let exe = bin.path().join("fab");
    std::fs::copy(env!("CARGO_BIN_EXE_fab"), &exe).unwrap();
    let (_server, _) = start(fab_at(&exe, home.path()));

    // A build replaces the file, as cargo does: the new file is complete when it gets the name.
    let args = bin.path().join("args");
    let new = bin.path().join("new");
    std::fs::write(
        &new,
        format!(
            "#!/bin/sh\necho \"$@\" > {0}.part\nmv {0}.part {0}\n",
            args.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::rename(&new, &exe).unwrap();

    let start = Instant::now();
    while !args.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the UI did not run the new binary"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // The new binary gets the same arguments.
    assert_eq!(
        std::fs::read_to_string(&args).unwrap(),
        "ui --addr 127.0.0.1:0\n"
    );
}

#[test]
fn the_ui_serves_the_fix_when_the_store_has_another_version() {
    let home = tempfile::tempdir().unwrap();
    fab(home.path()).args(["task", "list"]).output().unwrap();
    let store = rusqlite::Connection::open(home.path().join("store.db")).unwrap();
    store.pragma_update(None, "user_version", 99).unwrap();
    drop(store);
    // The UI starts, as a new build must when it starts before the tick brings the store to its
    // version.
    let (_server, addr) = start(fab(home.path()));
    let page = request(
        &addr,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(page.starts_with("HTTP/1.1 500"), "{page}");
    assert!(page.contains("schema version 99"), "{page}");
    assert!(page.contains("newest build"), "{page}");
}

/// Sends a POST of `form` to `path` of the server at `addr`, with the header `Origin: origin`
/// unless it is empty, and gives the whole response.
fn post(addr: &str, path: &str, origin: &str, form: &str) -> String {
    let origin = if origin.is_empty() {
        String::new()
    } else {
        format!("Origin: {origin}\r\n")
    };
    request(
        addr,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: {addr}\r\n{origin}Content-Type: \
             application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}",
            form.len()
        ),
    )
}

#[test]
fn a_form_of_the_ui_adds_a_task_as_the_owner_and_only_from_the_ui() {
    let home = tempfile::tempdir().unwrap();
    fab(home.path()).args(["task", "list"]).output().unwrap();
    let (_server, addr) = start(fab(home.path()));
    let addr = addr.as_str();
    let page = request(
        addr,
        &format!("GET /tasks HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"),
    );
    let (_, rest) = page.split_once("name=\"secret\" value=\"").unwrap();
    let (secret, _) = rest.split_once('"').unwrap();
    let origin = format!("http://{addr}");

    // A page of another site cannot post, also with the secret, and no post without the secret
    // changes the store.
    let cross = post(
        addr,
        "/tasks",
        "http://example.com",
        &format!("secret={secret}&title=X"),
    );
    assert!(cross.starts_with("HTTP/1.1 403"), "{cross}");
    let null = post(addr, "/tasks", "null", &format!("secret={secret}&title=X"));
    assert!(null.starts_with("HTTP/1.1 403"), "{null}");
    let guess = post(addr, "/tasks", &origin, "secret=guess&title=X");
    assert!(guess.starts_with("HTTP/1.1 403"), "{guess}");

    let added = post(
        addr,
        "/tasks",
        &origin,
        &format!("secret={secret}&title=From+the+UI"),
    );
    assert!(added.starts_with("HTTP/1.1 303"), "{added}");
    assert!(added.contains("Location: /tasks/1"), "{added}");
    // A client that sends no Origin needs only the secret.
    let added = post(addr, "/tasks", "", &format!("secret={secret}&title=Second"));
    assert!(added.starts_with("HTTP/1.1 303"), "{added}");

    let list = fab(home.path()).args(["events"]).output().unwrap();
    let events: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    let events = events.as_array().unwrap();
    assert_eq!(events.len(), 2, "{events:?}");
    for event in events {
        assert_eq!(event["kind"], "task.added");
        assert_eq!(event["actor"], "owner");
    }
    assert_eq!(events[0]["data"]["title"], "From the UI");
}
