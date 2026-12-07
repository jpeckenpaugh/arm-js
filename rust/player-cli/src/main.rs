//! `player-cli` — a thin terminal client for `referee-cli`.
//!
//! The player owns no rules and no state. It sends typed lines and prints
//! everything the authority sends back. A reader thread keeps the transport
//! draining while the main thread handles stdin or a script.
//!
//! Transports:
//!
//! - TCP (default): `--connect 127.0.0.1:7878`, seat assigned by accept order.
//! - Shared folder: `--mailbox DIR --seat A|B`, appends commands to
//!   `DIR/<seat>/in` and tails `DIR/<seat>/out`. No sockets.
//!
//! Modes:
//!
//! - interactive: one command per stdin line (`SUBMIT MOVE R`, `VIEW`, `QUIT`);
//! - `--script FILE`: one command per file line, blank and `#` lines skipped.
//!   End of script implies `QUIT` if the script did not send one.
//!
//! With `--mailbox`, start `referee-cli --mailbox DIR` first: its startup
//! truncates the mailbox, and this client waits for the `WELCOME` banner
//! before appending.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn main() {
    if let Err(error) = run() {
        eprintln!("player-cli: {error}");
        std::process::exit(1);
    }
}

struct Options {
    connect: String,
    mailbox: Option<PathBuf>,
    seat: Option<String>,
    name: Option<String>,
    script: Option<PathBuf>,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        connect: "127.0.0.1:7878".to_string(),
        mailbox: None,
        seat: None,
        name: None,
        script: None,
    };
    let mut connect_explicit = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--connect" => {
                if options.mailbox.is_some() {
                    return Err("--connect and --mailbox are mutually exclusive".to_string());
                }
                options.connect = args.next().ok_or("--connect needs an address")?;
                connect_explicit = true;
            }
            "--mailbox" => {
                if connect_explicit {
                    return Err("--connect and --mailbox are mutually exclusive".to_string());
                }
                options.mailbox =
                    Some(PathBuf::from(args.next().ok_or("--mailbox needs a directory")?));
            }
            "--seat" => options.seat = Some(args.next().ok_or("--seat needs A or B")?),
            "--name" => options.name = Some(args.next().ok_or("--name needs a value")?),
            "--script" => {
                options.script =
                    Some(PathBuf::from(args.next().ok_or("--script needs a path")?));
            }
            "--help" | "-h" => {
                println!("{}", help_text());
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(options)
}

fn help_text() -> &'static str {
    "\
player-cli [--connect 127.0.0.1:7878 | --mailbox DIR --seat A|B]
           [--name NAME] [--script FILE]

  Connects to one referee-cli seat and prints WELCOME/EVENT/VIEW/REJECT
  lines. Commands are typed one per line; QUIT exits. With --script, commands
  are read from FILE (blank and # lines skipped); end of file sends QUIT if the
  script did not.

  --mailbox uses a shared directory instead of a socket. Start the referee
  with `referee-cli --mailbox DIR` first; this client appends to
  DIR/<seat>/in and tails DIR/<seat>/out. --connect and --mailbox are
  mutually exclusive."
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
    match options.mailbox.as_deref() {
        Some(root) => run_mailbox(&options, root),
        None => run_socket(&options),
    }
}

fn run_socket(options: &Options) -> Result<(), String> {
    let stream = TcpStream::connect(&options.connect)
        .map_err(|error| format!("connect {}: {error}", options.connect))?;
    let _ = stream.set_nodelay(true);

    // The reader owns one handle; the writer keeps the other.
    let mut reader = stream
        .try_clone()
        .map_err(|error| format!("clone socket: {error}"))?;
    let mut writer = stream;

    let (done_tx, done_rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => {
                    buffer.extend_from_slice(&chunk[..count]);
                    while let Some(position) = buffer.iter().position(|&byte| byte == b'\n') {
                        let line: Vec<u8> = buffer.drain(..=position).collect();
                        let line = String::from_utf8_lossy(&line);
                        let line = line.trim_end();
                        println!("{line}");
                        let _ = io::stdout().flush();
                        if line == "BYE" {
                            let _ = done_tx.send(());
                            return;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = done_tx.send(());
    });

    if let Some(name) = options.name.as_deref() {
        send_line(&mut writer, &format!("HELLO {name}"))
            .map_err(|error| format!("send HELLO: {error}"))?;
    }

    let quit = play_commands(&mut writer, options.script.as_deref())?;
    if !quit {
        // Scripts that omit QUIT still get a clean transport shutdown.
        let _ = send_line(&mut writer, "QUIT");
    }
    // Give the reader a moment to print BYE and any queued events before exit.
    let _ = done_rx.recv_timeout(Duration::from_secs(1));
    Ok(())
}

fn run_mailbox(options: &Options, root: &Path) -> Result<(), String> {
    let seat = match options.seat.as_deref() {
        Some(seat) => seat.to_ascii_uppercase(),
        None => "A".to_string(),
    };
    if seat != "A" && seat != "B" {
        return Err(format!("--seat must be A or B (got {seat:?})"));
    }

    let dir = root.join(&seat);
    fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let input_path = dir.join("in");
    let output_path = dir.join("out");

    let mut writer = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&input_path)
        .map_err(|error| format!("open {}: {error}", input_path.display()))?;
    // Ensure the out file exists so the reader open never races the referee.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&output_path)
        .map_err(|error| format!("open {}: {error}", output_path.display()))?;

    // Wait for the banner. The referee truncates the mailbox on startup, so
    // seeing WELCOME also means it is safe to append commands.
    wait_for_welcome(&output_path, Duration::from_secs(10))?;

    let mut reader =
        File::open(&output_path).map_err(|error| format!("open {}: {error}", output_path.display()))?;
    let (done_tx, done_rx) = mpsc::channel();
    let handle = thread::spawn(move || tail_output(&mut reader, done_tx));

    let name = options
        .name
        .clone()
        .unwrap_or_else(|| format!("player-{seat}"));
    send_line(&mut writer, &format!("HELLO {name}"))
        .map_err(|error| format!("send HELLO: {error}"))?;

    let quit = play_commands(&mut writer, options.script.as_deref())?;
    if !quit {
        let _ = send_line(&mut writer, "QUIT");
    }

    match done_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(()) => {
            let _ = handle.join();
        }
        Err(_) => {
            // The referee did not answer BYE; leave the tail thread detached.
            drop(handle);
        }
    }
    Ok(())
}

/// Read the shared `out` file until the referee's WELCOME banner appears.
fn wait_for_welcome(path: &Path, timeout: Duration) -> Result<(), String> {
    let start = Instant::now();
    loop {
        let text = fs::read_to_string(path).unwrap_or_default();
        if text.lines().any(|line| line.starts_with("WELCOME ")) {
            return Ok(());
        }
        if start.elapsed() >= timeout {
            return Err(format!(
                "timed out waiting for WELCOME in {} (start referee-cli --mailbox first)",
                path.display()
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Print complete lines from an append-only `out` file until BYE.
fn tail_output(reader: &mut File, done: mpsc::Sender<()>) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => thread::sleep(Duration::from_millis(20)),
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                while let Some(position) = buffer.iter().position(|&byte| byte == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=position).collect();
                    let line = String::from_utf8_lossy(&line);
                    let line = line.trim_end();
                    println!("{line}");
                    let _ = io::stdout().flush();
                    if line == "BYE" {
                        let _ = done.send(());
                        return;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let _ = done.send(());
}

fn play_commands<W: Write>(writer: &mut W, script: Option<&Path>) -> Result<bool, String> {
    let mut quit = false;
    match script {
        Some(path) => {
            let text = fs::read_to_string(path)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            for raw in text.lines() {
                let line = raw.trim_end_matches('\r').trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                send_line(writer, line).map_err(|error| format!("send: {error}"))?;
                if is_quit(line) {
                    quit = true;
                    break;
                }
            }
        }
        None => {
            let stdin = io::stdin();
            for raw in stdin.lock().lines() {
                let line = raw.map_err(|error| format!("stdin: {error}"))?;
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                send_line(writer, line).map_err(|error| format!("send: {error}"))?;
                if is_quit(line) {
                    quit = true;
                    break;
                }
            }
        }
    }
    Ok(quit)
}

fn is_quit(line: &str) -> bool {
    line.eq_ignore_ascii_case("QUIT")
}

/// Append one complete command line with a single `write_all`.
fn send_line<W: Write>(writer: &mut W, line: &str) -> io::Result<()> {
    let mut buffer = Vec::with_capacity(line.len() + 1);
    buffer.extend_from_slice(line.as_bytes());
    buffer.push(b'\n');
    writer.write_all(&buffer)?;
    writer.flush()
}
