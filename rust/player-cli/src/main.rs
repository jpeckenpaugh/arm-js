//! `player-cli` — a thin terminal client for `referee-cli`.
//!
//! The player owns no rules and no state. It sends typed lines and prints
//! everything the authority sends back. A reader thread keeps the socket
//! draining while the main thread handles stdin or a script.
//!
//! Modes:
//!
//! - interactive: one command per stdin line (`SUBMIT MOVE R`, `VIEW`, `QUIT`);
//! - `--script FILE`: one command per file line, blank and `#` lines skipped.
//!   End of script implies `QUIT` if the script did not send one.

use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn main() {
    if let Err(error) = run() {
        eprintln!("player-cli: {error}");
        std::process::exit(1);
    }
}

struct Options {
    connect: String,
    name: Option<String>,
    script: Option<PathBuf>,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        connect: "127.0.0.1:7878".to_string(),
        name: None,
        script: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--connect" => options.connect = args.next().ok_or("--connect needs an address")?,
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
player-cli [--connect 127.0.0.1:7878] [--name NAME] [--script FILE]

  Connects to one referee-cli seat and prints WELCOME/EVENT/VIEW/REJECT
  lines. Commands are typed one per line; QUIT exits. With --script, commands
  are read from FILE (blank and # lines skipped); end of file sends QUIT if the
  script did not."
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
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

    let mut quit = false;
    match options.script {
        Some(path) => {
            let text = fs::read_to_string(&path)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            for raw in text.lines() {
                let line = raw.trim_end_matches('\r').trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                send_line(&mut writer, line).map_err(|error| format!("send: {error}"))?;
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
                send_line(&mut writer, line).map_err(|error| format!("send: {error}"))?;
                if is_quit(line) {
                    quit = true;
                    break;
                }
            }
        }
    }

    if !quit {
        // Scripts that omit QUIT still get a clean transport shutdown.
        let _ = send_line(&mut writer, "QUIT");
    }
    // Give the reader a moment to print BYE and any queued events before exit.
    let _ = done_rx.recv_timeout(Duration::from_secs(1));
    Ok(())
}

fn is_quit(line: &str) -> bool {
    line.eq_ignore_ascii_case("QUIT")
}

fn send_line(stream: &mut TcpStream, line: &str) -> io::Result<()> {
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}
