//! `tk-host --db FILE`: wire v1 over standard input and output, one JSON
//! message per line. Whoever starts the process is the only actor.
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    process::ExitCode,
};

use tk_host::Host;

const ACTOR: &str = "local";
/// Room for the largest PGN with every character escaped.
const MAX_LINE: u64 = 2 * 1024 * 1024;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [flag, path] = args.as_slice() else {
        return fail("usage: tk-host --db FILE");
    };
    if flag != "--db" {
        return fail("usage: tk-host --db FILE");
    }
    // No engine exists yet, so machine games and hints answer `unavailable`.
    let host = match Host::open(Path::new(path), None) {
        Ok(host) => host,
        Err(e) => return fail(&format!("tk-host: {e}")),
    };
    match serve(&host, &mut io::stdin().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&format!("tk-host: {e}")),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}

/// Returns at end of input. Dropping the Host then answers what is queued.
fn serve(host: &Host, input: &mut impl BufRead) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let too_long = line.len() as u64 == MAX_LINE && !line.ends_with(b"\n");
        if too_long {
            input.skip_until(b'\n')?;
        }
        let write = |answer: String| {
            let mut out = io::stdout().lock();
            // A reader that went away cannot be told so. The commit stands.
            let _ = writeln!(out, "{answer}").and_then(|()| out.flush());
        };
        if too_long || host.submit_wire(ACTOR, &line, write).is_err() {
            eprintln!("tk-host: dropped a message that is not wire v1");
        }
    }
}
