//! Drives a real Host with JSON messages. Every request and every response is
//! checked against the contract's schema on the way.
#![allow(dead_code)] // Each test binary uses its own part of this.
mod schema;

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

pub use schema::Schema;
use serde_json::{json, Value};
use tk_host::{Engines, Host, Time};
use tk_protocol::{Move, Ruleset, Side};
use tk_rules::{opponent, Game};

pub const ME: &str = "me";

/// Time that moves only when a test says so.
#[derive(Default)]
pub struct ManualTime(AtomicU64);

impl ManualTime {
    pub fn pass(&self, ms: u64) {
        self.pass_micros(ms * 1000);
    }

    pub fn pass_micros(&self, us: u64) {
        self.0.fetch_add(us, Ordering::SeqCst);
    }
}

impl Time for ManualTime {
    fn now(&self) -> Duration {
        Duration::from_micros(self.0.load(Ordering::SeqCst))
    }
}

/// A folder that disappears with the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("tk-host-test-{}-{n}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn db(&self) -> PathBuf {
        self.0.join("host.sqlite")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Rig {
    host: Option<Host>,
    pub time: Arc<ManualTime>,
    engines: Option<Arc<dyn Engines>>,
    schema: Schema,
    puzzles: Schema,
    next_id: AtomicU64,
    pub folder: Folder,
}

impl Rig {
    pub fn new() -> Self {
        Self::with(None)
    }

    pub fn with(engines: Option<Arc<dyn Engines>>) -> Self {
        let folder = Folder::new();
        let time = Arc::new(ManualTime::default());
        let host = Host::with_time(&folder.db(), engines.clone(), time.clone()).unwrap();
        Self {
            host: Some(host),
            time,
            engines,
            schema: Schema::wire(),
            puzzles: Schema::puzzles(),
            next_id: AtomicU64::new(0),
            folder,
        }
    }

    pub fn host(&self) -> &Host {
        self.host.as_ref().unwrap()
    }

    /// Closes the Host and opens the same file again, as a new process would:
    /// its clock starts from zero.
    pub fn restart(&mut self) {
        self.host = None;
        self.time = Arc::new(ManualTime::default());
        let path = self.folder.db();
        self.host = Some(Host::with_time(&path, self.engines.clone(), self.time.clone()).unwrap());
    }

    /// Closes the Host for good. The files stay as long as the folder is kept.
    pub fn close(self) -> Folder {
        drop(self.host);
        self.folder
    }

    pub fn path(&self) -> &Path {
        &self.folder.0
    }

    pub fn new_id(&self) -> String {
        format!("r-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    /// Queues a message; the answer arrives on the channel.
    pub fn send(&self, actor: &str, message: &Value) -> mpsc::Receiver<Value> {
        let known = self.schema.request(message) || self.puzzles.request(message);
        assert!(known, "bad request {message}");
        let (sender, answer) = mpsc::channel();
        self.host()
            .submit_wire(actor, message.to_string().as_bytes(), move |text| {
                let _ = sender.send(serde_json::from_str(&text).unwrap());
            })
            .unwrap();
        answer
    }

    pub fn receive(&self, answer: &mpsc::Receiver<Value>) -> Value {
        let answer = answer
            .recv_timeout(Duration::from_secs(20))
            .expect("an answer");
        let known = self.schema.response(&answer) || self.puzzles.response(&answer);
        assert!(known, "bad response {answer}");
        answer
    }

    pub fn call(&self, actor: &str, message: &Value) -> Value {
        let answer = self.receive(&self.send(actor, message));
        assert_eq!(answer["request_id"], message["request_id"]);
        answer
    }

    /// Adds version and a new request ID.
    pub fn message(&self, mut body: Value) -> Value {
        body["version"] = json!(1);
        body["request_id"] = json!(self.new_id());
        body
    }

    pub fn ask(&self, actor: &str, body: Value) -> Value {
        self.call(actor, &self.message(body))
    }

    pub fn create(&self, mode: Value, policy: Value, time: Value) -> String {
        let answer = self.ask(ME, create(mode, policy, time));
        assert_eq!(answer["type"], "receipt", "{answer}");
        id(&answer)
    }

    pub fn local(&self, policy: Value, time: Value) -> String {
        self.create(json!({"type": "local"}), policy, time)
    }

    pub fn command(&self, match_id: &str, rev: u64, side: &str, command: Value) -> Value {
        self.ask(ME, command_body(match_id, rev, side, command))
    }

    pub fn snapshot(&self, match_id: &str) -> Value {
        let answer = self.ask(ME, json!({"type": "get_snapshot", "match_id": match_id}));
        assert_eq!(answer["type"], "snapshot", "{answer}");
        answer["snapshot"].clone()
    }

    /// Sends a command as `side` at the current revision.
    pub fn act(&self, match_id: &str, side: &str, command: Value) -> Value {
        self.command(match_id, rev(&self.snapshot(match_id)), side, command)
    }

    /// Plays moves for whoever is on turn. Returns the last snapshot.
    pub fn play(&self, match_id: &str, moves: &str) -> Value {
        let mut now = self.snapshot(match_id);
        for uci in moves.split_whitespace() {
            let side = now["side_to_move"].as_str().unwrap();
            let answer = self.command(match_id, rev(&now), side, play(uci));
            assert_eq!(answer["type"], "receipt", "{uci}: {answer}");
            now = answer["snapshot"].clone();
        }
        now
    }

    /// The Host answers with this error and nothing at all changes.
    pub fn refused(&self, match_id: &str, side: &str, command: Value, code: &str) {
        let before = self.snapshot(match_id);
        let answer = self.command(match_id, rev(&before), side, command);
        assert_eq!(answer["code"], code, "{answer}");
        assert_eq!(answer["current_rev"], before["rev"]);
        self.unchanged(match_id, &before);
    }

    /// Apart from the clock sample's number.
    pub fn unchanged(&self, match_id: &str, before: &Value) {
        assert_eq!(timeless(before), timeless(&self.snapshot(match_id)));
    }
}

fn timeless(snapshot: &Value) -> Value {
    let mut s = snapshot.clone();
    if s["clock"].is_object() {
        s["clock"]["sample_seq"] = Value::Null;
    }
    s
}

pub fn create(mode: Value, policy: Value, time: Value) -> Value {
    json!({
        "type": "create_match",
        "settings": {"mode": mode, "policy": policy, "time_control": time},
    })
}

pub fn command_body(match_id: &str, rev: u64, side: &str, command: Value) -> Value {
    json!({
        "type": "command",
        "match_id": match_id,
        "expected_rev": rev,
        "as_side": side,
        "command": command,
    })
}

/// Casual with undo, pause and hints all allowed.
pub fn relaxed() -> Value {
    json!({"ruleset": "casual_v1", "allow_undo": true, "allow_pause": true, "allow_hint": true})
}

/// Casual with none of them.
pub fn plain() -> Value {
    json!({"ruleset": "casual_v1", "allow_undo": false, "allow_pause": false, "allow_hint": false})
}

pub fn fide() -> Value {
    json!({"ruleset": "fide_2023", "allow_undo": false, "allow_pause": false, "allow_hint": false})
}

pub fn machine(human: &str, level: &str) -> Value {
    json!({"type": "machine", "human_side": human, "level": level})
}

pub fn minutes(minutes: u64, increment_s: u64) -> Value {
    json!({"initial_ms": minutes * 60_000, "increment_ms": increment_s * 1000})
}

pub fn play(uci: &str) -> Value {
    json!({"type": "play", "uci": uci})
}

pub fn claim(reason: &str, intended: Option<&str>) -> Value {
    json!({"type": "claim_draw", "reason": reason, "intended": intended})
}

pub fn simple(name: &str) -> Value {
    json!({"type": name})
}

pub fn id(receipt: &Value) -> String {
    receipt["snapshot"]["match_id"].as_str().unwrap().to_owned()
}

pub fn rev(snapshot: &Value) -> u64 {
    snapshot["rev"].as_u64().unwrap()
}

/// White's and Black's time.
pub fn left(snapshot: &Value) -> (u64, u64) {
    let clock = &snapshot["clock"];
    (
        clock["white_ms"].as_u64().unwrap(),
        clock["black_ms"].as_u64().unwrap(),
    )
}

/// Small deterministic generator for random play.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// A real game after which `bare` can no longer give mate but the other side
/// can, with `bare` having just moved if `their_turn_over`.
pub fn game_with_bare(bare: Side) -> Vec<Move> {
    for seed in 1..5000 {
        let mut dice = Dice(seed);
        let mut game = Game::new(Ruleset::CasualV1);
        while game.outcome().is_none() && game.moves().len() < 400 {
            let position = game.position().clone();
            let moves = game.legal_moves();
            let takes: Vec<Move> = moves
                .iter()
                .copied()
                .filter(|m| position.piece_at(m.to).is_some())
                .collect();
            let hunter = position.side_to_move() != bare;
            let from = if hunter && !takes.is_empty() {
                &takes
            } else {
                &moves
            };
            game.play(from[dice.roll(from.len())]).unwrap();
            let p = game.position();
            if game.outcome().is_none()
                && p.proves_no_mate_by(bare)
                && !p.proves_no_mate_by(opponent(bare))
            {
                return game.moves().to_vec();
            }
        }
    }
    panic!("no such game found");
}

pub fn text(moves: &[Move]) -> String {
    let moves: Vec<String> = moves.iter().map(Move::to_string).collect();
    moves.join(" ")
}

/// `plies` quiet moves in which no position comes up five times. It starts
/// with four pawn moves, so the 50-move count equals the quiet moves. After
/// 149 of them Black can mate with `d8h4`.
pub fn quiet_game(plies: usize) -> String {
    let white = "b1 c3 a4 c5 b3 a5 c4 a3".split(' ').collect::<Vec<_>>();
    let black = "g8 h6 f5 h4 g6 e7".split(' ').collect::<Vec<_>>();
    let mut moves = "f2f3 e7e5 g2g4 a7a6".to_owned();
    for i in 0..plies {
        let tour = if i % 2 == 0 { &white } else { &black };
        let n = i / 2;
        moves += &format!(" {}{}", tour[n % tour.len()], tour[(n + 1) % tour.len()]);
    }
    moves
}
