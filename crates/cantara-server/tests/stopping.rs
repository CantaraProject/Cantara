//! Stopping the server the way `docker stop` and systemd do.
//!
//! Like `tests/api.rs`, this needs `CANTARA_TEST_DATABASE_URL`.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

struct Server {
    process: Child,
    port: u16,
    _blobs: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Server {
    async fn start() -> Option<Server> {
        let Ok(base) = std::env::var("CANTARA_TEST_DATABASE_URL") else {
            eprintln!("CANTARA_TEST_DATABASE_URL is not set; skipping");
            return None;
        };
        let name = format!("cantara_test_{}", uuid::Uuid::now_v7().simple());
        let admin = sqlx::PgPool::connect(&base).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .unwrap();
        let mut url = url::Url::parse(&base).unwrap();
        url.set_path(&name);

        // A port that was free a moment ago.
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap()
            .port();
        let blobs = tempfile::tempdir().unwrap();
        let process = Command::new(env!("CARGO_BIN_EXE_cantara-server"))
            .env("DATABASE_URL", url.as_str())
            .env("CANTARA_LISTEN", format!("127.0.0.1:{port}"))
            .env("CANTARA_BLOB_DIR", blobs.path())
            .spawn()
            .unwrap();
        let server = Server {
            process,
            port,
            _blobs: blobs,
        };
        let start = Instant::now();
        while server.connect().is_none() {
            assert!(start.elapsed() < Duration::from_secs(30), "it starts");
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(server)
    }

    fn connect(&self) -> Option<TcpStream> {
        TcpStream::connect(("127.0.0.1", self.port)).ok()
    }

    /// Sends SIGTERM and waits for the end, no longer than Docker does.
    fn terminate(&mut self) -> (ExitStatus, Duration) {
        let start = Instant::now();
        let sent = Command::new("kill")
            .args(["-TERM", &self.process.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                return (status, start.elapsed());
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Docker would have killed it by now"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[tokio::test]
async fn the_server_stops_when_it_is_asked_to() {
    let Some(mut server) = Server::start().await else {
        return;
    };
    // A browser keeps its connection open for the next request. Nobody waits
    // for that.
    let mut browser = server.connect().unwrap();
    browser
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut answer = [0; 512];
    let length = browser.read(&mut answer).unwrap();
    assert!(answer[..length].starts_with(b"HTTP/1.1 200"));

    let (status, took) = server.terminate();
    assert!(status.success(), "{status}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[tokio::test]
async fn a_request_that_does_not_end_does_not_hold_it_up() {
    let Some(mut server) = Server::start().await else {
        return;
    };
    let mut slow = server.connect().unwrap();
    slow.write_all(
        b"POST /login HTTP/1.1\r\nHost: localhost\r\n\
          Content-Type: application/x-www-form-urlencoded\r\nContent-Length: 1000\r\n\r\nemail=",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let (status, _) = server.terminate();
    assert!(status.success(), "{status}");
}
