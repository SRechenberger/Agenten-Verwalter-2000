//! Die Rahmen genau so, wie der Vertrag sie schreibt, die Grenzen von Zeile und Warteschlange und
//! das Ende einer Verbindung, wenn `shutdown` die blockierten Threads nicht weckt.
use std::fs;
use std::net::TcpListener;
use std::sync::mpsc;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, ServerConnection, StreamOwned};
use serde_json::json;

use super::*;
use crate::remote::tls;

fn round_trip(frame: Frame, expected: Value) {
    let line = encode(&frame);
    assert_eq!(line.last(), Some(&b'\n'));
    let written: Value = serde_json::from_slice(&line).expect("JSON");
    assert_eq!(written, expected);
    assert_eq!(decode(&line[..line.len() - 1]).expect("lesbar"), frame);
}

#[test]
fn every_frame_has_the_shape_of_the_contract() {
    round_trip(
        Frame::Pair {
            protocol: PROTOCOL,
            secret: "s".to_owned(),
            device_name: "laptop".to_owned(),
        },
        json!({"type": "pair", "protocol": PROTOCOL, "secret": "s", "deviceName": "laptop"}),
    );
    round_trip(
        Frame::Hello {
            protocol: PROTOCOL,
            device_id: "d".to_owned(),
            token: "t".to_owned(),
        },
        json!({"type": "hello", "protocol": PROTOCOL, "deviceId": "d", "token": "t"}),
    );
    round_trip(
        Frame::Paired {
            device_id: "d".to_owned(),
            token: "t".to_owned(),
        },
        json!({"type": "paired", "deviceId": "d", "token": "t"}),
    );
    round_trip(
        Frame::Welcome {
            host_id: "h".to_owned(),
            host_name: "linux-host".to_owned(),
        },
        json!({"type": "welcome", "hostId": "h", "hostName": "linux-host"}),
    );
    round_trip(
        Frame::Refused {
            reason: RefuseReason::Revoked,
            message: "Satz".to_owned(),
            protocol: PROTOCOL,
        },
        json!({"type": "refused", "reason": "revoked", "message": "Satz", "protocol": PROTOCOL}),
    );
    round_trip(
        Frame::Call {
            id: 7,
            command: "session_list".to_owned(),
            args: json!({}),
        },
        json!({"type": "call", "id": 7, "command": "session_list", "args": {}}),
    );
    round_trip(
        Frame::Event {
            name: "chat://entry".to_owned(),
            payload: json!({"sessionId": "s"}),
        },
        json!({"type": "event", "name": "chat://entry", "payload": {"sessionId": "s"}}),
    );
    round_trip(
        Frame::Access {
            project_id: "p".to_owned(),
        },
        json!({"type": "access", "projectId": "p"}),
    );
    round_trip(
        Frame::Terminal {
            id: "t".to_owned(),
            output: json!({"kind": "data"}),
        },
        json!({"type": "terminal", "id": "t", "output": {"kind": "data"}}),
    );
    round_trip(Frame::Ping, json!({"type": "ping"}));
}

#[test]
fn a_result_carries_either_ok_or_err_next_to_its_id() {
    round_trip(
        Frame::Result {
            id: 3,
            outcome: Outcome::Ok(Value::Null),
        },
        json!({"type": "result", "id": 3, "ok": null}),
    );
    round_trip(
        Frame::Result {
            id: 4,
            outcome: Outcome::Err(json!({"kind": "hostUnreachable", "message": "h"})),
        },
        json!({"type": "result", "id": 4, "err": {"kind": "hostUnreachable", "message": "h"}}),
    );
}

#[test]
fn every_refuse_reason_is_written_as_the_contract_names_it() {
    for (reason, text) in [
        (RefuseReason::Protocol, "protocol"),
        (RefuseReason::Invitation, "invitation"),
        (RefuseReason::Token, "token"),
        (RefuseReason::Revoked, "revoked"),
    ] {
        assert_eq!(serde_json::to_value(reason).expect("JSON"), json!(text));
    }
}

#[test]
fn lines_come_out_one_by_one_even_when_split_across_reads() {
    let mut lines = LineBuffer::new(MAX_LINE);
    lines.push(b"{\"type\":");
    assert!(lines.next_line().expect("kein Fehler").is_none());
    lines.push(b"\"ping\"}\n{\"type\":\"ping\"}\nRest");
    assert_eq!(
        lines.next_line().expect("kein Fehler"),
        Some(b"{\"type\":\"ping\"}".to_vec())
    );
    assert_eq!(
        lines.next_line().expect("kein Fehler"),
        Some(b"{\"type\":\"ping\"}".to_vec())
    );
    assert!(lines.next_line().expect("kein Fehler").is_none());
}

#[test]
fn a_line_at_the_limit_passes_and_one_byte_more_is_refused_before_its_end() {
    let mut lines = LineBuffer::new(8);
    lines.push(b"12345678\n");
    assert_eq!(
        lines.next_line().expect("genau an der Grenze"),
        Some(b"12345678".to_vec())
    );
    lines.push(b"123456789");
    assert!(matches!(lines.next_line(), Err(WireError::TooLong)));
}

#[test]
fn the_contract_limits_are_64_mib_per_line_and_16_mib_per_queue() {
    assert_eq!(MAX_LINE, 64 * 1024 * 1024);
    assert_eq!(MAX_QUEUE, 16 * 1024 * 1024);
    assert_eq!(Timing::CONTRACT.ping_interval, Duration::from_secs(15));
    assert_eq!(Timing::CONTRACT.idle_limit, Duration::from_secs(45));
}

#[test]
fn the_queue_holds_at_most_its_limit_even_for_a_single_line() {
    let outbox = Outbox::new(10);
    assert_eq!(outbox.push(vec![0; 11]), Err(SendError::Full));
    assert_eq!(outbox.push(vec![0; 10]), Ok(()));
    assert_eq!(outbox.push(vec![0; 1]), Err(SendError::Full));
    assert!(matches!(outbox.next(Instant::now()), Next::Line(line) if line.len() == 10));
    assert_eq!(outbox.push(vec![0; 6]), Ok(()));
    assert_eq!(outbox.push(vec![0; 4]), Ok(()));
    assert_eq!(outbox.push(vec![0; 1]), Err(SendError::Full));
    outbox.close();
    assert_eq!(outbox.push(vec![0; 1]), Err(SendError::Closed));
}

const LIMIT: Duration = Duration::from_millis(100);
/// `ping` so selten, dass er in den Tests nicht vorkommt.
const TIMING: Timing = Timing {
    ping_interval: Duration::from_secs(60),
    idle_limit: LIMIT,
};
/// Mehr, als die Socket-Puffer fassen.
const BULK: usize = 32 * 1024 * 1024;

fn socket_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let near = TcpStream::connect(listener.local_addr().expect("Adresse")).expect("connect");
    let (far, _) = listener.accept().expect("accept");
    (near, far)
}

/// Ein Link, dessen `close` einen unbeteiligten Socket abschaltet: `shutdown` weckt Lese- und
/// Schreib-Thread nicht, wie unter Windows (Taiga 363).
fn link_without_wakeup(queue: usize) -> Link {
    let (unrelated, _) = socket_pair();
    Link {
        inner: Arc::new(LinkInner {
            outbox: Outbox::new(queue),
            socket: unrelated,
            closed: AtomicBool::new(false),
            full: AtomicBool::new(false),
            idle: AtomicBool::new(false),
            last_line: Mutex::new(Instant::now()),
            watcher: OnceLock::new(),
        }),
    }
}

/// TLS über ein Socket-Paar nach dem Handschlag: die Seite des Hosts und der Gast.
fn signed_in_pair() -> (
    (rustls::Connection, TcpStream),
    StreamOwned<ClientConnection, TcpStream>,
) {
    let folder = std::env::temp_dir().join(format!("verwalter-wire-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&folder).expect("Ordner");
    let identity = tls::load_or_create(&folder.join("host.pem")).expect("Schlüssel");
    let _ = fs::remove_dir_all(&folder);
    let mut host =
        ServerConnection::new(tls::server_config(&identity).expect("Server")).expect("TLS");
    let guest = ClientConnection::new(
        tls::client_config(&identity.fingerprint).expect("Gast"),
        ServerName::try_from(tls::SERVER_NAME).expect("Name"),
    )
    .expect("TLS");
    let (mut host_socket, guest_socket) = socket_pair();
    let guest = thread::spawn(move || {
        let mut guest = StreamOwned::new(guest, guest_socket);
        while guest.conn.is_handshaking() {
            guest
                .conn
                .complete_io(&mut guest.sock)
                .expect("Handschlag des Gasts");
        }
        guest
    });
    while host.is_handshaking() {
        host.complete_io(&mut host_socket)
            .expect("Handschlag des Hosts");
    }
    let guest = guest.join().expect("Gast");
    ((rustls::Connection::from(host), host_socket), guest)
}

#[test]
fn the_reader_waits_while_open_and_ends_after_close_even_when_shutdown_does_not_wake_it() {
    let link = link_without_wakeup(MAX_QUEUE);
    let ((connection, socket), _silent_guest) = signed_in_pair();
    let reader = link.clone();
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        let reason = read_loop(
            &reader,
            &Mutex::new(connection),
            socket,
            &mut LineBuffer::new(MAX_LINE),
            &mut |_: &Link, _: Frame| {},
            LIMIT,
        );
        let _ = done.send(reason);
    });
    thread::sleep(LIMIT * 3);
    assert!(
        ended.try_recv().is_err(),
        "das Zeitlimit allein trennt nicht"
    );
    link.close();
    assert!(
        ended.recv_timeout(LIMIT * 20).is_ok(),
        "der Lese-Thread hängt nach dem Schließen weiter"
    );
}

#[test]
fn a_guest_that_reads_nothing_for_the_write_limit_is_closed_as_idle_even_when_shutdown_does_not_wake_it()
 {
    let link = link_without_wakeup(BULK * 2);
    let ((connection, socket), _deaf_guest) = signed_in_pair();
    link.inner.outbox.push(vec![b'x'; BULK]).expect("Platz");
    let writer = link.clone();
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        write_loop(&writer, &Mutex::new(connection), socket, TIMING);
        let _ = done.send(());
    });
    assert!(
        ended.recv_timeout(LIMIT * 20).is_ok(),
        "der Schreib-Thread hängt nach dem Zeitlimit weiter"
    );
    assert!(link.is_closed(), "das Zeitlimit beim Schreiben trennt");
    assert!(
        link.inner.idle.load(Ordering::SeqCst),
        "der Grund ist Leerlauf"
    );
}

#[test]
fn a_guest_that_reads_slowly_but_steadily_gets_the_whole_line() {
    /// Nach so viel Klartext macht der Gast eine Pause von `LIMIT / 2`.
    const PAUSE_EVERY: usize = 2 * 1024 * 1024;
    let link = link_without_wakeup(BULK * 2);
    let ((connection, socket), mut guest) = signed_in_pair();
    let mut line = vec![b'x'; BULK];
    line.push(b'\n');
    link.inner.outbox.push(line).expect("Platz");
    let writer = link.clone();
    thread::spawn(move || write_loop(&writer, &Mutex::new(connection), socket, TIMING));
    let started = Instant::now();
    let mut received: Vec<u8> = Vec::new();
    let mut buffer = vec![0_u8; READ_BUFFER];
    let mut since_pause = PAUSE_EVERY;
    while received.last() != Some(&b'\n') {
        if since_pause >= PAUSE_EVERY {
            since_pause = 0;
            thread::sleep(LIMIT / 2);
        }
        let read = guest.read(&mut buffer).expect("lesen");
        assert_ne!(read, 0, "die Verbindung endet vor der ganzen Zeile");
        received.extend_from_slice(&buffer[..read]);
        since_pause += read;
    }
    assert!(started.elapsed() > LIMIT * 3, "der Gast las langsam");
    assert_eq!(received.len(), BULK + 1);
    assert!(
        !link.is_closed(),
        "ein stetig lesender Gast bleibt verbunden"
    );
    link.close();
}
