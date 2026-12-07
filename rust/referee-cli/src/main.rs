use std::net::TcpListener;

use game_core::{Config, RefereeKind};
use referee_cli::{parse_args, selftest, serve, serve_mailbox};

fn main() {
    if let Err(error) = run() {
        if error.starts_with("referee-cli --game") {
            println!("{error}");
        } else {
            eprintln!("referee-cli: {error}");
        }
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let options = parse_args(std::env::args().skip(1))?;

    if let Some(game) = options.selftest.as_deref() {
        return selftest(game);
    }

    let referee = RefereeKind::new(&options.game, Config::new(options.match_id, options.seed))
        .ok_or_else(|| format!("unknown game: {} (try: umpire)", options.game))?;

    if let Some(dir) = options.mailbox.as_deref() {
        println!("MAILBOX {}", dir.display());
        return serve_mailbox(referee, dir, options.transcript)
            .map_err(|error| format!("mailbox: {error}"));
    }

    let listener = TcpListener::bind(&options.listen)
        .map_err(|error| format!("bind {}: {error}", options.listen))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("local address: {error}"))?;
    println!("LISTEN {address}");

    serve(listener, referee, options.transcript).map_err(|error| format!("serve: {error}"))
}
