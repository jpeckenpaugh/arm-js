use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use game_core::{Config, RefereeKind, RefereePhase, Reject};
use referee_cli::serve;

const MOVES: [(&str, &str); 5] = [("R", "S"), ("P", "R"), ("S", "P"), ("R", "R"), ("P", "S")];

fn play(game: &str) -> RefereeKind {
    let mut referee = RefereeKind::new(game, Config::new(7, 42)).unwrap();
    let fingerprint = referee.contract().fingerprint();
    referee.join(0, fingerprint, "alice").unwrap();
    referee.join(1, fingerprint, "bob").unwrap();
    for (seat0, seat1) in MOVES {
        referee
            .submit(0, format!("MOVE {seat0}").as_bytes())
            .unwrap();
        referee
            .submit(1, format!("MOVE {seat1}").as_bytes())
            .unwrap();
    }
    referee
}

#[test]
fn in_process_golden_five_round_transcript() {
    let referee = play("umpire");
    assert_eq!(referee.phase(), RefereePhase::Over);
    assert_eq!(referee.winner(), Some(0));

    let lines: Vec<&str> = referee.transcript().lines().collect();
    assert_eq!(lines.len(), 11);
    let expected = [
        "ACK 0 SUBMITTED 1",
        "ROUND 1 R S WIN LOSS 1 0 0 0 1 0",
        "ACK 0 SUBMITTED 2",
        "ROUND 2 P R WIN LOSS 2 0 0 0 2 0",
        "ACK 0 SUBMITTED 3",
        "ROUND 3 S P WIN LOSS 3 0 0 0 3 0",
        "ACK 0 SUBMITTED 4",
        "ROUND 4 R R DRAW DRAW 3 0 1 0 3 1",
        "ACK 0 SUBMITTED 5",
        "ROUND 5 P S LOSS WIN 3 1 1 1 3 1",
    ];
    assert_eq!(&lines[..10], &expected);
    assert!(lines[10].starts_with("MATCH_OVER 3 1 1 1 3 1 WINNER 0 HASH "));
    assert!(lines[10].contains(" HASH "));
    assert!(lines[10].len() > 50);

    // Same inputs, same transcript and hash.
    let again = play("umpire");
    assert_eq!(referee.transcript(), again.transcript());
    assert_eq!(referee.hash(), again.hash());
}

#[test]
fn contract_mismatch_and_wrong_seat_are_rejected() {
    let mut referee = RefereeKind::new("umpire", Config::new(1, 1)).unwrap();
    let fingerprint = referee.contract().fingerprint();

    assert_eq!(
        referee.join(0, fingerprint ^ 1, "alice"),
        Err(Reject::ContractMismatch)
    );
    assert_eq!(referee.join(2, fingerprint, "carol"), Err(Reject::WrongSeat));
    assert_eq!(referee.submit(0, b"MOVE R"), Err(Reject::NotActive));

    referee.join(0, fingerprint, "alice").unwrap();
    assert_eq!(
        referee.join(0, fingerprint, "again"),
        Err(Reject::SeatsFull)
    );
    referee.join(1, fingerprint, "bob").unwrap();

    referee.submit(0, b"MOVE R").unwrap();
    assert_eq!(referee.submit(0, b"MOVE P"), Err(Reject::NotYourTurn));
    assert_eq!(referee.submit(4, b"MOVE P"), Err(Reject::WrongSeat));
}

fn read_line(reader: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    let count = reader.read_line(&mut line).expect("read line");
    assert!(count > 0, "unexpected EOF");
    line.trim_end().to_string()
}

fn read_until(reader: &mut BufReader<TcpStream>, marker: &str) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        let line = read_line(reader);
        if line == marker {
            lines.push(line);
            break;
        }
        lines.push(line);
    }
    lines
}

fn connect_pair() -> (TcpStream, TcpStream, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let referee = RefereeKind::new("umpire", Config::new(9, 42)).unwrap();
    let handle = thread::spawn(move || serve(listener, referee, None).unwrap());

    let first = TcpStream::connect(address).unwrap();
    first
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut first_reader = BufReader::new(first.try_clone().unwrap());
    assert!(read_line(&mut first_reader).starts_with("WELCOME 0 "));

    let second = TcpStream::connect(address).unwrap();
    second
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut second_reader = BufReader::new(second.try_clone().unwrap());
    assert!(read_line(&mut second_reader).starts_with("WELCOME 1 "));

    // The readers own the clones; the writers below use the originals.
    (first, second, handle)
}

#[test]
fn socket_smoke_two_clients_view_and_submit() {
    let (mut first, mut second, handle) = connect_pair();
    let mut first_reader = BufReader::new(first.try_clone().unwrap());
    let mut second_reader = BufReader::new(second.try_clone().unwrap());

    first
        .write_all(b"HELLO alice\nVIEW\nNOT_A_COMMAND\n")
        .unwrap();
    assert_eq!(read_line(&mut first_reader), "OK HELLO");
    let view = read_until(&mut first_reader, "VIEW_END");
    assert_eq!(view.first().unwrap(), "VIEW_BEGIN");
    assert!(view.iter().any(|line| line == "SUBMITTED YOU no OPP no"));
    assert_eq!(read_line(&mut first_reader), "REJECT bad_line");

    first.write_all(b"SUBMIT MOVE R\n").unwrap();
    let event = read_line(&mut first_reader);
    assert_eq!(event, "EVENT ACK 0 SUBMITTED 1");

    // Seat 1 has no view of the pending move.
    second.write_all(b"VIEW\n").unwrap();
    let view = read_until(&mut second_reader, "VIEW_END");
    assert!(view.iter().any(|line| line == "SUBMITTED YOU no OPP yes"));
    assert!(!view.iter().any(|line| line.contains("LAST")));

    second.write_all(b"SUBMIT MOVE S\n").unwrap();
    let event = read_line(&mut second_reader);
    assert_eq!(event, "EVENT ROUND 1 R S WIN LOSS 1 0 0 0 1 0");

    // Both clients see the resolved round.
    first.write_all(b"VIEW\n").unwrap();
    let view = read_until(&mut first_reader, "VIEW_END");
    assert!(view.iter().any(|line| line.contains("LAST ROUND 1 R S WIN LOSS")));

    first.write_all(b"QUIT\n").unwrap();
    assert_eq!(read_line(&mut first_reader), "BYE");
    second.write_all(b"QUIT\n").unwrap();
    assert_eq!(read_line(&mut second_reader), "BYE");
    handle.join().unwrap();
}

#[test]
fn socket_match_appends_transcript() {
    let path = PathBuf::from(std::env::temp_dir()).join(format!(
        "referee-cli-transcript-{}-{}.log",
        std::process::id(),
        thread::current().name().unwrap_or("test")
    ));
    let _ = std::fs::remove_file(&path);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let referee = RefereeKind::new("umpire", Config::new(11, 42)).unwrap();
    let transcript = Some(path.clone());
    let handle = thread::spawn(move || serve(listener, referee, transcript).unwrap());

    let mut first = TcpStream::connect(address).unwrap();
    first
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut first_reader = BufReader::new(first.try_clone().unwrap());
    assert!(read_line(&mut first_reader).starts_with("WELCOME 0 "));

    let mut second = TcpStream::connect(address).unwrap();
    second
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut second_reader = BufReader::new(second.try_clone().unwrap());
    assert!(read_line(&mut second_reader).starts_with("WELCOME 1 "));

    for (round, (seat0, seat1)) in MOVES.iter().enumerate() {
        first
            .write_all(format!("SUBMIT MOVE {seat0}\n").as_bytes())
            .unwrap();
        assert!(read_line(&mut first_reader).starts_with("EVENT ACK"));
        assert!(read_line(&mut second_reader).starts_with("EVENT ACK"));

        second
            .write_all(format!("SUBMIT MOVE {seat1}\n").as_bytes())
            .unwrap();
        assert!(read_line(&mut first_reader).starts_with("EVENT ROUND"));
        assert!(read_line(&mut second_reader).starts_with("EVENT ROUND"));

        // Final round also broadcasts MATCH_OVER to both seats.
        if round + 1 == MOVES.len() {
            assert!(read_line(&mut first_reader).starts_with("EVENT MATCH_OVER"));
            assert!(read_line(&mut second_reader).starts_with("EVENT MATCH_OVER"));
        }
    }

    // Give the server one poll to persist the log, then close both clients.
    thread::sleep(Duration::from_millis(50));
    first.write_all(b"QUIT\n").unwrap();
    assert_eq!(read_line(&mut first_reader), "BYE");
    second.write_all(b"QUIT\n").unwrap();
    assert_eq!(read_line(&mut second_reader), "BYE");
    handle.join().unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    let expected = play("umpire");
    assert_eq!(text, expected.transcript());
    let _ = std::fs::remove_file(&path);
}
