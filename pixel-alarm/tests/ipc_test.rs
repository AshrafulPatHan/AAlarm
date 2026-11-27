//! Workspace-level integration tests for the Unix-socket protocol.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use pixel_alarm_core::ipc::{
    prepare_listener, send_request_to, IpcError, Request, Response, SOCKET_NAME,
};

fn short_socket_path(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("pa-{tag}-{}-{stamp}.sock", std::process::id()))
}

#[test]
fn request_reply_over_a_real_unix_socket() {
    let path = short_socket_path("ipc");
    let listener = prepare_listener(&path).expect("bind");
    let server_path = path.clone();

    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buffer = String::new();
        stream.read_to_string(&mut buffer).expect("read");
        let request = Request::parse(buffer.lines().next().expect("line")).expect("parse");
        assert_eq!(
            request,
            Request::Timer {
                due: 1_800_000_000,
                tone: "chiptune".to_owned(),
                label: "Tea".to_owned(),
            }
        );
        stream
            .write_all(Response::Ok.encode().as_bytes())
            .expect("write");
        stream.write_all(b"\n").expect("newline");
        drop(stream);
        let _ = std::fs::remove_file(server_path);
    });

    let response = send_request_to(
        &path,
        &Request::Timer {
            due: 1_800_000_000,
            tone: "chiptune".to_owned(),
            label: "Tea".to_owned(),
        },
    )
    .expect("roundtrip");
    assert_eq!(response, Response::Ok);
    server.join().expect("server thread");
}

#[test]
fn stale_socket_is_replaced_but_regular_files_are_not() {
    let path = short_socket_path("stale");
    {
        let listener = prepare_listener(&path).expect("bind");
        drop(listener);
    }
    // The socket file remains after dropping the listener.
    let listener = prepare_listener(&path).expect("stale socket removed");
    drop(listener);
    let _ = std::fs::remove_file(&path);

    let regular = short_socket_path("regular");
    std::fs::write(&regular, b"do not delete me").expect("write regular file");
    match prepare_listener(&regular) {
        Err(IpcError::Protocol(_)) => {}
        other => panic!("expected protocol error, got {other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(&regular).expect("file intact"),
        "do not delete me"
    );
    let _ = std::fs::remove_file(&regular);
}

#[test]
fn socket_name_is_stable() {
    assert_eq!(SOCKET_NAME, "pixel-alarm.sock");
}
