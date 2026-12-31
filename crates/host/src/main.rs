//! `tk-host --db FILE`: wire v1 over standard input and output, one JSON
//! message per line. Whoever starts the process is the only actor.
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    process::ExitCode,
    sync::{
        mpsc::{self, Sender},
        Arc, Condvar, Mutex, PoisonError,
    },
    thread,
};

use tk_host::{Host, MAX_WAITING};

const ACTOR: &str = "local";
/// Room for the largest PGN with every character escaped.
const MAX_LINE: u64 = 2 * 1024 * 1024;
/// No more than the Host has places for, so nobody here is ever told `busy`
/// because of a long queue.
const MAX_UNREAD: usize = MAX_WAITING;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [flag, path] = args.as_slice() else {
        return fail("usage: tk-host --db FILE");
    };
    if flag != "--db" {
        return fail("usage: tk-host --db FILE");
    }
    // Not joined to `tk-engine` yet: machine games and hints are `unavailable`.
    let host = match Host::open(Path::new(path), None) {
        Ok(host) => host,
        Err(e) => return fail(&e.to_string()),
    };
    match serve(host, &mut io::stdin().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_string()),
    }
}

fn fail(message: &str) -> ExitCode {
    complain(message);
    ExitCode::from(2)
}

/// `eprintln!` would panic if nobody has standard error open any more.
fn complain(message: &str) {
    let _ = writeln!(io::stderr(), "tk-host: {message}");
}

/// Answers on their way to a client that may be slow to read them. Past
/// `MAX_UNREAD` no further request is read, so neither the Host nor memory
/// suffers from it.
#[derive(Default)]
struct Unread {
    count: Mutex<usize>,
    changed: Condvar,
}

impl Unread {
    fn add(&self) {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let mut count = self
            .changed
            .wait_while(count, |n| *n >= MAX_UNREAD)
            .unwrap_or_else(PoisonError::into_inner);
        *count += 1;
    }

    fn done(&self) {
        *self.count.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.changed.notify_one();
    }
}

/// Returns at end of input, when every request has been answered.
fn serve(host: Host, input: &mut impl BufRead) -> io::Result<()> {
    let unread = Arc::new(Unread::default());
    let (answers, to_write) = mpsc::channel::<String>();
    // Writing can block for as long as the client likes. The Host must not.
    let writer = {
        let unread = unread.clone();
        thread::spawn(move || {
            for answer in to_write {
                let mut out = io::stdout().lock();
                // A reader that went away cannot be told so. The commit stands.
                let _ = writeln!(out, "{answer}").and_then(|()| out.flush());
                unread.done();
            }
        })
    };
    let read = read_requests(&host, input, &unread, &answers);
    drop(host);
    drop(answers);
    let _ = writer.join();
    read
}

fn read_requests(
    host: &Host,
    input: &mut impl BufRead,
    unread: &Unread,
    answers: &Sender<String>,
) -> io::Result<()> {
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
        unread.add();
        let answers = answers.clone();
        let write = move |answer| drop(answers.send(answer));
        if too_long || host.submit_wire(ACTOR, &line, write).is_err() {
            unread.done();
            complain("dropped a message that is not wire v1");
        }
    }
}
