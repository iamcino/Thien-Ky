//! Node counts per root move, for comparing two generators.
//!
//! `cargo run --release -p tk-rules --example perft -- 5 "<fen>"`
use std::{process::ExitCode, time::Instant};

use tk_rules::Position;

fn perft(p: &mut Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = p.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    let mut nodes = 0;
    for &mv in &moves {
        let undo = p.make(mv);
        nodes += perft(p, depth - 1);
        p.unmake(undo);
    }
    nodes
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (depth, fen) = match args.as_slice() {
        [depth] => (depth.as_str(), tk_protocol::START_FEN),
        [depth, fen] => (depth.as_str(), fen.as_str()),
        _ => ("", ""),
    };
    let (Ok(depth @ 1..), Ok(mut position)) = (depth.parse::<u32>(), Position::from_fen(fen))
    else {
        eprintln!("usage: perft <depth of 1 or more> [\"<six-field FEN>\"]");
        return ExitCode::from(2);
    };
    let clock = Instant::now();
    let mut total = 0;
    for &mv in &position.legal_moves() {
        let undo = position.make(mv);
        let nodes = perft(&mut position, depth - 1);
        position.unmake(undo);
        println!("{mv}: {nodes}");
        total += nodes;
    }
    println!("total {total} in {:?}", clock.elapsed());
    ExitCode::SUCCESS
}
