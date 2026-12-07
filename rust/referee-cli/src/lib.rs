//! `referee-cli` — one authority, two line-oriented TCP clients.
//!
//! The CLI owns transport only. It contains no game rules: every `SUBMIT` is
//! routed to [`game_core::RefereeKind`], every view is rendered by the game,
//! and every rejection token comes from the referee.
//!
//! Protocol (one command per line):
//!
//! ```text
//! S->C  WELCOME <seat> <contract-fp-hex>
//! C->S  HELLO <name>           optional; updates the seat display name
//! C->S  SUBMIT <intent line>   e.g. SUBMIT MOVE R
//! S->C  EVENT <canonical line> one per event
//! C->S  VIEW
//! S->C  VIEW_BEGIN / view lines / VIEW_END
//! S->C  REJECT <reason>
//! C->S  QUIT
//! S->C  BYE
//! ```
//!
//! `HELLO`, `BYE`, and the `LISTEN` banner are transport conveniences not in
//! the game contract. A match log, when requested, is appended to the
//! `--transcript` path on match over and again on exit only if it was not
//! already written.
//!
//! Two transports share the same command handling:
//!
//! - `--listen ADDR` (default) — two TCP clients, seats by accept order;
//! - `--mailbox DIR` — shared-folder transport, see [`mailbox`].

use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use game_core::{Config, RefereeKind, RefereePhase};

pub mod mailbox;

pub use mailbox::{serve_mailbox, MailboxPaths};

pub const DEFAULT_LISTEN: &str = "127.0.0.1:7878";

/// Parsed command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub game: String,
    pub listen: String,
    pub mailbox: Option<PathBuf>,
    pub match_id: u64,
    pub seed: u64,
    pub transcript: Option<PathBuf>,
    pub selftest: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            game: "umpire".to_string(),
            listen: DEFAULT_LISTEN.to_string(),
            mailbox: None,
            match_id: 0,
            seed: 42,
            transcript: None,
            selftest: None,
        }
    }
}

/// Parse arguments (excluding the program name).
pub fn parse_args<I>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = String>,
{
    let mut options = Options::default();
    let mut args = args.into_iter().peekable();
    let mut listen_explicit = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--game" => {
                options.game = args.next().ok_or("--game needs a value")?;
            }
            "--listen" => {
                if options.mailbox.is_some() {
                    return Err("--listen and --mailbox are mutually exclusive".to_string());
                }
                options.listen = args.next().ok_or("--listen needs an address")?;
                listen_explicit = true;
            }
            "--mailbox" => {
                if listen_explicit {
                    return Err("--listen and --mailbox are mutually exclusive".to_string());
                }
                options.mailbox = Some(PathBuf::from(
                    args.next().ok_or("--mailbox needs a directory")?,
                ));
            }
            "--match-id" => {
                let value = args.next().ok_or("--match-id needs a value")?;
                options.match_id = value
                    .parse()
                    .map_err(|_| format!("bad --match-id: {value}"))?;
            }
            "--seed" => {
                let value = args.next().ok_or("--seed needs a value")?;
                options.seed = value.parse().map_err(|_| format!("bad --seed: {value}"))?;
            }
            "--transcript" => {
                options.transcript =
                    Some(PathBuf::from(args.next().ok_or("--transcript needs a path")?));
            }
            "--selftest" => {
                let game = match args.peek() {
                    Some(next) if !next.starts_with('-') => {
                        args.next().expect("peeked argument")
                    }
                    _ => options.game.clone(),
                };
                options.selftest = Some(game);
            }
            "--help" | "-h" => {
                return Err(help_text().to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(options)
}

pub fn help_text() -> &'static str {
    "\
referee-cli --game umpire|checkers [--listen 127.0.0.1:7878 | --mailbox DIR]
            [--match-id N] [--seed N] [--transcript PATH] [--selftest [GAME]]

  Hosts one two-seat match. The authority is always this process.

  --listen ADDR   TCP transport; two clients connect and seats are assigned
                  in accept order (0 then 1). This is the default.
  --mailbox DIR   shared-folder transport instead of sockets. Creates
                  DIR/A/{in,out} and DIR/B/{in,out}, joins both seats at
                  startup, and polls both in files. Players use
                  `player-cli --mailbox DIR --seat A|B`.
  --listen and --mailbox are mutually exclusive.

  Protocol: WELCOME, HELLO, SUBMIT, EVENT, VIEW, VIEW_BEGIN/VIEW_END,
            REJECT, QUIT, BYE.

  --selftest runs two deterministic in-process seats and prints the full
  transcript plus the match hash; it needs no network and no Docker."
}

/// A deterministic two-client match used by `--selftest` and tests.
pub fn selftest(game: &str) -> Result<(), String> {
    let mut referee =
        RefereeKind::new(game, Config::new(0, 42)).ok_or_else(|| format!("unknown game: {game}"))?;
    let contract = referee.contract();
    let fingerprint = contract.fingerprint();

    println!("SELFTEST {} {}", contract.game, contract.variant);
    println!("FINGERPRINT {fingerprint:016x}");
    referee
        .join(0, fingerprint, "alice")
        .map_err(|reject| format!("seat 0 join: {}", reject.as_str()))?;
    println!("JOIN 0 ok");
    referee
        .join(1, fingerprint, "bob")
        .map_err(|reject| format!("seat 1 join: {}", reject.as_str()))?;
    println!("JOIN 1 ok");

    // Deterministic scripts per game. UMPIRE is simultaneous (one MOVE per
    // seat per round); Checkers is alternating and uses square indices.
    let checkers_moves: [(&str, &str); 1] = [("MOVE 20 16", "MOVE 8 12")];
    let umpire_moves: [(&str, &str); 5] = [
        ("MOVE R", "MOVE S"),
        ("MOVE P", "MOVE R"),
        ("MOVE S", "MOVE P"),
        ("MOVE R", "MOVE R"),
        ("MOVE P", "MOVE S"),
    ];
    let moves: &[(&str, &str)] = if game == "checkers" {
        &checkers_moves
    } else {
        &umpire_moves
    };

    for (round, (seat0, seat1)) in moves.iter().enumerate() {
        let command = *seat0;
        println!("SUBMIT 0 {command}");
        let events = referee
            .submit(0, command.as_bytes())
            .map_err(|reject| format!("seat 0 round {}: {}", round + 1, reject.as_str()))?;
        print_events(&events);
        if round == 0 {
            print_view(&referee, 1);
        }

        let command = *seat1;
        println!("SUBMIT 1 {command}");
        let events = referee
            .submit(1, command.as_bytes())
            .map_err(|reject| format!("seat 1 round {}: {}", round + 1, reject.as_str()))?;
        print_events(&events);
    }

    println!("PHASE {}", referee.phase().as_str());
    print_view(&referee, 0);
    println!("MATCH_HASH {:016x}", referee.hash());
    println!("LOG_HASH {:016x}", referee.log_hash());
    println!("TRANSCRIPT_BEGIN");
    print!("{}", referee.transcript());
    println!("TRANSCRIPT_END");
    let finished = referee.phase() == RefereePhase::Over;
    // Checkers selftest stops after a legal opening; that is a pass as long as
    // every submit was accepted. UMPIRE must reach the final round.
    let ok = if game == "checkers" {
        finished || !referee.transcript().is_empty()
    } else {
        finished
    };
    println!("RESULT {}", if ok { "PASS" } else { "FAIL" });
    Ok(())
}

fn print_events(events: &game_core::EventBatch<8192>) {
    for line in events.as_str().lines() {
        println!("EVENT {line}");
    }
}

fn print_view(referee: &RefereeKind, seat: u8) {
    println!("VIEW {seat}");
    let view = referee.view(seat);
    print!("{}", view.as_str());
    println!("VIEW_END");
}

/// Serve two already-unbound seats over `listener`.
///
/// Accepts exactly two clients (seat 0 then seat 1), sends each a welcome,
/// then multiplexes blocking-style line commands over nonblocking sockets.
pub fn serve(
    listener: TcpListener,
    mut referee: RefereeKind,
    transcript: Option<PathBuf>,
) -> io::Result<()> {
    let fingerprint = referee.contract().fingerprint();
    let mut connections = Vec::with_capacity(2);

    for seat in 0..2u8 {
        let (stream, _peer) = listener.accept()?;
        let _ = stream.set_nodelay(true);
        let mut stream = stream;
        writeln!(stream, "WELCOME {seat} {fingerprint:016x}")?;
        let name = format!("player{seat}");
        let _ = referee.join(seat, fingerprint, &name);
        connections.push(Connection {
            stream,
            seat,
            buffer: Vec::new(),
            closed: false,
        });
    }

    for connection in &connections {
        connection.stream.set_nonblocking(true)?;
    }

    let mut transcript_written = false;
    let mut scratch = [0u8; 2048];

    loop {
        let mut any_open = false;

        for index in 0..connections.len() {
            if connections[index].closed {
                continue;
            }
            any_open = true;

            match connections[index].stream.read(&mut scratch) {
                Ok(0) => {
                    connections[index].closed = true;
                    continue;
                }
                Ok(count) => connections[index].buffer.extend_from_slice(&scratch[..count]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => {
                    connections[index].closed = true;
                    continue;
                }
            }

            loop {
                let Some(position) = connections[index]
                    .buffer
                    .iter()
                    .position(|&byte| byte == b'\n')
                else {
                    break;
                };
                let line: Vec<u8> = connections[index].buffer.drain(..=position).collect();
                let line = String::from_utf8_lossy(&line);
                let seat = connections[index].seat;
                match handle_line(&mut referee, seat, &line, &mut connections[index].stream)? {
                    Handled::Quit => connections[index].closed = true,
                    Handled::Events(events) => {
                        for connection in &mut connections {
                            if connection.closed {
                                continue;
                            }
                            for event in events.as_str().lines() {
                                let _ = writeln!(connection.stream, "EVENT {event}");
                            }
                        }
                    }
                    Handled::Continue => {}
                }
            }

            if referee.phase() == RefereePhase::Over && !transcript_written {
                if let Some(path) = transcript.as_deref() {
                    append_transcript(path, referee.transcript())?;
                }
                transcript_written = true;
            }
        }

        if !any_open {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }

    if let Some(path) = transcript.as_deref() {
        if !transcript_written {
            append_transcript(path, referee.transcript())?;
        }
    }
    Ok(())
}

struct Connection {
    stream: TcpStream,
    seat: u8,
    buffer: Vec<u8>,
    closed: bool,
}

/// Outcome of one command line.
pub enum Handled {
    Continue,
    Quit,
    /// Resolved events that must be broadcast to every seat.
    Events(game_core::EventBatch<8192>),
}

/// Handle one command line. Returns `true` when the client quit.
///
/// Shared by both transports: `out` is a TCP stream or a mailbox `out` file.
fn handle_line<W: Write>(
    referee: &mut RefereeKind,
    seat: u8,
    line: &str,
    out: &mut W,
) -> io::Result<Handled> {
    let line = line.trim_end_matches(['\r', '\n']).trim();
    if line.is_empty() {
        return Ok(Handled::Continue);
    }

    let (command, rest) = match line.split_once(char::is_whitespace) {
        Some((command, rest)) => (command, rest.trim_start()),
        None => (line, ""),
    };

    match command {
        "HELLO" => {
            let name = if rest.is_empty() { "player" } else { rest };
            match referee.rename(seat, name) {
                Ok(()) => writeln!(out, "OK HELLO")?,
                Err(reject) => writeln!(out, "REJECT {}", reject.as_str())?,
            }
        }
        "SUBMIT" => {
            if rest.is_empty() {
                writeln!(out, "REJECT bad_line")?;
            } else {
                match referee.submit(seat, rest.as_bytes()) {
                    Ok(events) => return Ok(Handled::Events(events)),
                    Err(reject) => writeln!(out, "REJECT {}", reject.as_str())?,
                }
            }
        }
        "VIEW" => {
            let view = referee.view(seat);
            writeln!(out, "VIEW_BEGIN")?;
            for line in view.as_str().lines() {
                writeln!(out, "{line}")?;
            }
            writeln!(out, "VIEW_END")?;
        }
        "QUIT" => {
            writeln!(out, "BYE")?;
            return Ok(Handled::Quit);
        }
        _ => {
            writeln!(out, "REJECT bad_line")?;
        }
    }
    Ok(Handled::Continue)
}

fn append_transcript(path: &std::path::Path, text: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Read one line from a client; useful for the player CLI and tests.
pub fn read_line(reader: &mut BufReader<TcpStream>) -> io::Result<String> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    Ok(line)
}
