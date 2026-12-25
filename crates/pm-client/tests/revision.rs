//! What the client does with a request the server is too old for.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pm_client::{Client, Incoming};
use pm_protocol::{Request, Response, Target};
use tungstenite::Message;

/// A server that predates revisions is not sent a request it does not know, which fails at once, and still answers the ones it does.
#[test]
fn a_request_an_old_server_does_not_know_fails_at_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        socket.read().unwrap();
        for text in [
            r#"{"type":"ready","version":1,"server":"0.14.6"}"#,
            r#"{"type":"response","id":2,"response":{"response":"done"}}"#,
        ] {
            socket.send(Message::text(text)).unwrap();
        }
        socket.read().unwrap().into_text().unwrap().to_string()
    });
    let client = Client::connect(
        Target {
            address,
            token: String::new(),
        },
        Arc::new(|| {}),
    );
    let started = Instant::now();
    let mut heard = Vec::new();
    while heard.is_empty() {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
        heard = client.incoming();
    }
    let unknown = client.request(Request::Phones);
    let known = client.request(Request::Projects);
    let first = server.join().unwrap();
    assert!(first.contains("projects"), "the server was sent {first}");
    let mut answers = heard;
    while !answers
        .iter()
        .any(|item| matches!(item, Incoming::Response { id, .. } if *id == unknown))
    {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
        answers.extend(client.incoming());
    }
    assert!(answers.iter().any(|item| matches!(
        item,
        Incoming::Response { id, response: Response::Failed { message } }
            if *id == unknown && message.contains("too old")
    )));
    assert!(answers.iter().any(
        |item| matches!(item, Incoming::Response { id, response: Response::Done } if *id == known)
    ));
}
