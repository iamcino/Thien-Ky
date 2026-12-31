//! UCI front end of the Thiên Kỳ engine, for chess programs and for the lab.
//! Only UCI goes to standard output.
mod command;
mod session;

use std::io::{self, BufRead, Read};

use session::Session;

/// A game of five thousand moves fits many times over.
const LONGEST_LINE: u64 = 1 << 20;

fn main() {
    let mut input = io::stdin().lock();
    let mut session = Session::new();
    loop {
        let mut line = Vec::new();
        // Closed input means the other program is gone: the same as `quit`.
        match (&mut input).take(LONGEST_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if line.last() != Some(&b'\n') && line.len() as u64 == LONGEST_LINE {
            session.refuse("line too long");
            if skip_line(&mut input).is_err() {
                break;
            }
            continue;
        }
        if !session.handle(&String::from_utf8_lossy(&line)) {
            break;
        }
    }
    session.end();
}

fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buffer = input.fill_buf()?;
        if buffer.is_empty() {
            return Ok(());
        }
        let end = buffer.iter().position(|&byte| byte == b'\n');
        let used = end.map_or(buffer.len(), |at| at + 1);
        input.consume(used);
        if end.is_some() {
            return Ok(());
        }
    }
}
