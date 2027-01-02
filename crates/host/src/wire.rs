//! Wire v1: strict decoding of requests, encoding of responses.
//!
//! The shape is `contracts/v1/wire.schema.json`. The decoder also refuses what
//! JSON Schema cannot see: repeated keys and number tokens such as `1.0`.
use std::fmt;

use serde_json::{
    de::Deserializer,
    json,
    map::{Entry, Map},
    Value,
};
use tk_protocol::{Clock, DrawClaim, FinishReason, Move, Outcome, Ruleset, Side};
use tk_rules::opponent;

pub const VERSION: u64 = 1;
pub const PGN_MAX_BYTES: usize = 262_144;
/// Largest integer that JavaScript reads exactly.
pub(crate) const MAX_SAFE: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Easy,
    Medium,
    Hard,
    /// Adapts to the player.
    Auto,
    /// Thiên Vương: full strength, whoever plays.
    Sovereign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Both seats belong to the session that created the match.
    Local,
    Machine {
        human: Side,
        level: Level,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub ruleset: Ruleset,
    pub undo: bool,
    pub pause: bool,
    pub hint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeControl {
    pub initial_ms: u64,
    pub increment_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub policy: Policy,
    pub time: Option<TimeControl>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// What `tk-rules` decides by itself.
    Rules(tk_protocol::Command),
    Undo,
    Pause,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    CreateMatch {
        settings: Settings,
    },
    Command {
        match_id: String,
        expected_rev: u64,
        as_side: Side,
        command: Command,
    },
    GetSnapshot {
        match_id: String,
    },
    Review {
        match_id: String,
        expected_rev: u64,
        ply: u64,
    },
    Hint {
        match_id: String,
        expected_rev: u64,
        as_side: Side,
    },
    CancelHint {
        match_id: String,
        target: String,
    },
    ExportPgn {
        match_id: String,
        expected_rev: u64,
    },
    ImportPgn {
        pgn: String,
    },
    GetStudy {
        study_id: String,
    },
}

/// A request together with the ID its response will carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub request_id: String,
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// Not a strict JSON object, or no usable `request_id`: nothing on the wire
    /// can answer it, so the transport reports it its own way.
    Transport,
    /// Answer with `invalid_request` under this ID.
    Invalid { request_id: String },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport => f.write_str("not a wire v1 message"),
            Self::Invalid { request_id } => write!(f, "request {request_id} is not valid"),
        }
    }
}

impl std::error::Error for DecodeError {}

pub fn decode(message: &[u8]) -> Result<Call, DecodeError> {
    let value = strict::parse(message).ok_or(DecodeError::Transport)?;
    let mut fields = Fields::of(value).ok_or(DecodeError::Transport)?;
    let request_id = fields.id("request_id").ok_or(DecodeError::Transport)?;
    match request(fields) {
        Some(request) => Ok(Call {
            request_id,
            request,
        }),
        None => Err(DecodeError::Invalid { request_id }),
    }
}

impl Call {
    /// What the decoder guarantees, checked again for calls built in Rust.
    pub(crate) fn within_limits(&self) -> bool {
        let safe = |n: &u64| *n <= MAX_SAFE;
        is_id(&self.request_id)
            && match &self.request {
                Request::CreateMatch { settings } => settings.within_limits(),
                Request::GetSnapshot { match_id } => is_id(match_id),
                Request::Command {
                    match_id,
                    expected_rev,
                    ..
                }
                | Request::Hint {
                    match_id,
                    expected_rev,
                    ..
                }
                | Request::ExportPgn {
                    match_id,
                    expected_rev,
                } => is_id(match_id) && safe(expected_rev),
                Request::Review {
                    match_id,
                    expected_rev,
                    ply,
                } => is_id(match_id) && safe(expected_rev) && safe(ply),
                Request::CancelHint { match_id, target } => is_id(match_id) && is_id(target),
                Request::ImportPgn { pgn } => pgn_fits(pgn),
                Request::GetStudy { study_id } => is_id(study_id),
            }
    }
}

impl Settings {
    /// The side the machine plays, if any.
    pub fn machine_side(&self) -> Option<Side> {
        match self.mode {
            Mode::Local => None,
            Mode::Machine { human, .. } => Some(opponent(human)),
        }
    }

    /// Clock ranges, and nothing relaxed under tournament rules.
    fn within_limits(&self) -> bool {
        let p = self.policy;
        let relaxed = p.undo || p.pause || p.hint;
        (p.ruleset == Ruleset::CasualV1 || !relaxed)
            && self.time.is_none_or(|t| {
                (1..=86_400_000).contains(&t.initial_ms) && t.increment_ms <= 3_600_000
            })
    }
}

pub(crate) fn pgn_fits(pgn: &str) -> bool {
    (1..=PGN_MAX_BYTES).contains(&pgn.len())
}

/// JSON values without repeated keys and with unsigned integers only.
pub(crate) mod strict {
    use serde_json::{map::Map, Number};

    use super::{fmt, Deserializer, Entry, Value};
    use serde_core::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};

    #[derive(Clone, Copy)]
    struct Strict;

    impl<'de> DeserializeSeed<'de> for Strict {
        type Value = Value;
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
            d.deserialize_any(self)
        }
    }

    impl<'de> Visitor<'de> for Strict {
        type Value = Value;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("JSON with unique keys and unsigned integers")
        }
        fn visit_unit<E>(self) -> Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
            Ok(Value::Bool(v))
        }
        fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
            Ok(Value::Number(Number::from(v)))
        }
        fn visit_str<E>(self, v: &str) -> Result<Value, E> {
            Ok(Value::String(v.to_owned()))
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
            let mut out = Vec::new();
            while let Some(item) = seq.next_element_seed(Strict)? {
                out.push(item);
            }
            Ok(Value::Array(out))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
            let mut out = Map::new();
            while let Some(key) = map.next_key::<String>()? {
                let value = map.next_value_seed(Strict)?;
                match out.entry(key) {
                    Entry::Vacant(slot) => {
                        slot.insert(value);
                    }
                    Entry::Occupied(_) => return Err(de::Error::custom("repeated key")),
                }
            }
            Ok(Value::Object(out))
        }
    }

    pub(crate) fn parse(message: &[u8]) -> Option<Value> {
        let mut d = Deserializer::from_slice(message);
        let value = Strict.deserialize(&mut d).ok()?;
        d.end().ok()?;
        Some(value)
    }
}

/// An object being read. Every getter removes its field, and [`Fields::end`]
/// refuses leftovers. `None` always means "not this shape".
pub(crate) struct Fields(Map<String, Value>);

impl Fields {
    pub(crate) fn of(value: Value) -> Option<Self> {
        match value {
            Value::Object(map) => Some(Self(map)),
            _ => None,
        }
    }

    pub(crate) fn take(&mut self, name: &str) -> Option<Value> {
        self.0.remove(name)
    }

    pub(crate) fn object(&mut self, name: &str) -> Option<Self> {
        Self::of(self.take(name)?)
    }

    pub(crate) fn text(&mut self, name: &str) -> Option<String> {
        match self.take(name)? {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn id(&mut self, name: &str) -> Option<String> {
        self.text(name).filter(|s| is_id(s))
    }

    pub(crate) fn uint(&mut self, name: &str, max: u64) -> Option<u64> {
        self.take(name)?.as_u64().filter(|&n| n <= max)
    }

    pub(crate) fn boolean(&mut self, name: &str) -> Option<bool> {
        self.take(name)?.as_bool()
    }

    pub(crate) fn side(&mut self, name: &str) -> Option<Side> {
        side_from(&self.text(name)?)
    }

    /// A field that may be missing. Inside is what `read` makes of it.
    pub(crate) fn maybe<T>(
        &mut self,
        name: &str,
        read: impl FnOnce(&mut Self, &str) -> Option<T>,
    ) -> Option<Option<T>> {
        if !self.0.contains_key(name) {
            return Some(None);
        }
        read(self, name).map(Some)
    }

    /// A field that is there, as `true`, or not at all.
    pub(crate) fn flag(&mut self, name: &str) -> Option<bool> {
        let set = self.maybe(name, |f, name| f.boolean(name).filter(|&b| b))?;
        Some(set.is_some())
    }

    pub(crate) fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

fn is_id(s: &str) -> bool {
    s.len() <= 128
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
}

fn request(mut f: Fields) -> Option<Request> {
    if f.uint("version", VERSION)? != VERSION {
        return None;
    }
    let request = match f.text("type")?.as_str() {
        "create_match" => Request::CreateMatch {
            settings: settings_from(f.take("settings")?)?,
        },
        "command" => Request::Command {
            match_id: f.id("match_id")?,
            expected_rev: f.uint("expected_rev", MAX_SAFE)?,
            as_side: f.side("as_side")?,
            command: command_from(f.object("command")?)?,
        },
        "get_snapshot" => Request::GetSnapshot {
            match_id: f.id("match_id")?,
        },
        "review" => Request::Review {
            match_id: f.id("match_id")?,
            expected_rev: f.uint("expected_rev", MAX_SAFE)?,
            ply: f.uint("ply", MAX_SAFE)?,
        },
        "hint" => Request::Hint {
            match_id: f.id("match_id")?,
            expected_rev: f.uint("expected_rev", MAX_SAFE)?,
            as_side: f.side("as_side")?,
        },
        "cancel_hint" => Request::CancelHint {
            match_id: f.id("match_id")?,
            target: f.id("target_request_id")?,
        },
        "export_pgn" => Request::ExportPgn {
            match_id: f.id("match_id")?,
            expected_rev: f.uint("expected_rev", MAX_SAFE)?,
        },
        "import_pgn" => Request::ImportPgn {
            pgn: f.text("pgn").filter(|p| pgn_fits(p))?,
        },
        "get_study" => Request::GetStudy {
            study_id: f.id("study_id")?,
        },
        _ => return None,
    };
    f.end()?;
    Some(request)
}

pub(crate) fn command_from(mut f: Fields) -> Option<Command> {
    use tk_protocol::Command as Rules;
    let command = match f.text("type")?.as_str() {
        "play" => Command::Rules(Rules::Play(f.text("uci")?.parse().ok()?)),
        "resign" => Command::Rules(Rules::Resign),
        "offer_draw" => Command::Rules(Rules::OfferDraw),
        "answer_draw" => Command::Rules(Rules::AnswerDraw {
            accept: f.boolean("accept")?,
        }),
        "claim_draw" => Command::Rules(Rules::ClaimDraw {
            reason: match f.text("reason")?.as_str() {
                "threefold" => DrawClaim::Threefold,
                "fifty_move" => DrawClaim::FiftyMove,
                _ => return None,
            },
            intended: match f.take("intended")? {
                Value::Null => None,
                Value::String(uci) => Some(uci.parse::<Move>().ok()?),
                _ => return None,
            },
        }),
        "undo" => Command::Undo,
        "pause" => Command::Pause,
        "resume" => Command::Resume,
        _ => return None,
    };
    f.end()?;
    Some(command)
}

/// Also reads back what [`settings`] wrote to the database.
pub(crate) fn settings_from(value: Value) -> Option<Settings> {
    let mut f = Fields::of(value)?;
    let mut mode = f.object("mode")?;
    let mut policy = f.object("policy")?;
    let settings = Settings {
        mode: match mode.text("type")?.as_str() {
            "local" => Mode::Local,
            "machine" => Mode::Machine {
                human: mode.side("human_side")?,
                level: match mode.text("level")?.as_str() {
                    "easy" => Level::Easy,
                    "medium" => Level::Medium,
                    "hard" => Level::Hard,
                    "auto" => Level::Auto,
                    "sovereign" => Level::Sovereign,
                    _ => return None,
                },
            },
            _ => return None,
        },
        policy: Policy {
            ruleset: match policy.text("ruleset")?.as_str() {
                "casual_v1" => Ruleset::CasualV1,
                "fide_2023" => Ruleset::Fide2023,
                _ => return None,
            },
            undo: policy.boolean("allow_undo")?,
            pause: policy.boolean("allow_pause")?,
            hint: policy.boolean("allow_hint")?,
        },
        time: match f.take("time_control")? {
            Value::Null => None,
            other => {
                let mut time = Fields::of(other)?;
                let control = TimeControl {
                    initial_ms: time.uint("initial_ms", MAX_SAFE)?,
                    increment_ms: time.uint("increment_ms", MAX_SAFE)?,
                };
                time.end()?;
                Some(control)
            }
        },
    };
    mode.end()?;
    policy.end()?;
    f.end()?;
    settings.within_limits().then_some(settings)
}

pub(crate) fn settings(s: &Settings) -> Value {
    json!({
        "mode": match s.mode {
            Mode::Local => json!({"type": "local"}),
            Mode::Machine { human, level } => json!({
                "type": "machine",
                "human_side": side(human),
                "level": match level {
                    Level::Easy => "easy",
                    Level::Medium => "medium",
                    Level::Hard => "hard",
                    Level::Auto => "auto",
                    Level::Sovereign => "sovereign",
                },
            }),
        },
        "policy": {
            "ruleset": match s.policy.ruleset {
                Ruleset::CasualV1 => "casual_v1",
                Ruleset::Fide2023 => "fide_2023",
            },
            "allow_undo": s.policy.undo,
            "allow_pause": s.policy.pause,
            "allow_hint": s.policy.hint,
        },
        "time_control": s.time.map(|t| json!({
            "initial_ms": t.initial_ms,
            "increment_ms": t.increment_ms,
        })),
    })
}

/// The typed payload of a command, in one fixed spelling. Two requests are the
/// same request exactly when these are equal.
pub(crate) fn command_payload(expected_rev: u64, as_side: Side, command: &Command) -> Value {
    use tk_protocol::Command as Rules;
    let command = match command {
        Command::Undo => json!({"type": "undo"}),
        Command::Pause => json!({"type": "pause"}),
        Command::Resume => json!({"type": "resume"}),
        Command::Rules(rules) => match rules {
            Rules::Play(mv) => json!({"type": "play", "uci": mv.to_string()}),
            Rules::Resign => json!({"type": "resign"}),
            Rules::OfferDraw => json!({"type": "offer_draw"}),
            Rules::AnswerDraw { accept } => json!({"type": "answer_draw", "accept": accept}),
            Rules::ClaimDraw { reason, intended } => json!({
                "type": "claim_draw",
                "reason": claim(*reason),
                "intended": intended.map(|mv| mv.to_string()),
            }),
        },
    };
    json!({"expected_rev": expected_rev, "as_side": side(as_side), "command": command})
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    NotFound,
    Forbidden,
    StaleRevision,
    RequestConflict,
    IllegalMove,
    InvalidClaim,
    Finished,
    Unavailable,
    InvalidRequest,
    NotApplicable,
    InvalidPgn,
    Cancelled,
    Busy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimResult {
    Accepted,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRecord {
    pub mv: Move,
    pub san: String,
    pub fen_after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockSample {
    pub clock: Clock,
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub match_id: String,
    pub rev: u64,
    pub settings: Settings,
    pub initial_fen: String,
    pub fen: String,
    pub history: Vec<MoveRecord>,
    pub side_to_move: Side,
    pub legal_moves: Vec<Move>,
    pub clock: Option<ClockSample>,
    pub paused: bool,
    pub outcome: Option<Outcome>,
    pub draw_offer: Option<Side>,
    pub claimable_draws: Vec<DrawClaim>,
    pub claimable_intended_draws: Vec<(DrawClaim, Move)>,
    pub controlled_sides: Vec<Side>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Study {
    pub study_id: String,
    pub initial_fen: String,
    pub history: Vec<MoveRecord>,
    /// As PGN writes it.
    pub result: String,
    pub variations_ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Receipt {
        snapshot: Box<Snapshot>,
        claim: Option<ClaimResult>,
    },
    Snapshot(Box<Snapshot>),
    Review {
        match_id: String,
        rev: u64,
        ply: u64,
        fen: String,
    },
    Hint {
        match_id: String,
        rev: u64,
        mv: Move,
    },
    HintCancelled {
        match_id: String,
        target: String,
        /// `false`: the hint had already finished.
        cancelled: bool,
    },
    Pgn {
        match_id: String,
        rev: u64,
        pgn: String,
    },
    ImportedStudy(Study),
    Study(Study),
    Error {
        code: ErrorCode,
        current_rev: Option<u64>,
    },
}

pub fn encode(request_id: &str, response: &Response) -> String {
    let (kind, mut body) = match response {
        Response::Receipt { snapshot, claim } => (
            "receipt",
            json!({
                "snapshot": snapshot_value(snapshot),
                "claim_result": claim.map(claim_result),
            }),
        ),
        Response::Snapshot(s) => ("snapshot", json!({"snapshot": snapshot_value(s)})),
        Response::Review {
            match_id,
            rev,
            ply,
            fen,
        } => (
            "review",
            json!({"match_id": match_id, "rev": rev, "ply": ply, "fen": fen}),
        ),
        Response::Hint { match_id, rev, mv } => (
            "hint",
            json!({"match_id": match_id, "rev": rev, "uci": mv.to_string()}),
        ),
        Response::HintCancelled {
            match_id,
            target,
            cancelled,
        } => (
            "hint_cancelled",
            json!({
                "match_id": match_id,
                "target_request_id": target,
                "status": if *cancelled { "cancelled" } else { "already_finished" },
            }),
        ),
        Response::Pgn { match_id, rev, pgn } => {
            ("pgn", json!({"match_id": match_id, "rev": rev, "pgn": pgn}))
        }
        Response::ImportedStudy(s) => ("imported_study", study_value(s)),
        Response::Study(s) => ("study", study_value(s)),
        Response::Error { code, current_rev } => (
            "error",
            json!({"code": error_code(*code), "current_rev": current_rev}),
        ),
    };
    body["version"] = json!(VERSION);
    body["type"] = json!(kind);
    body["request_id"] = json!(request_id);
    body.to_string()
}

fn snapshot_value(s: &Snapshot) -> Value {
    json!({
        "match_id": s.match_id,
        "rev": s.rev,
        "settings": settings(&s.settings),
        "initial_fen": s.initial_fen,
        "fen": s.fen,
        "history": history(&s.history),
        "side_to_move": side(s.side_to_move),
        "legal_moves": s.legal_moves.iter().map(Move::to_string).collect::<Vec<_>>(),
        "clock": s.clock.map(|c| json!({
            "white_ms": c.clock.white_ms,
            "black_ms": c.clock.black_ms,
            "running": c.clock.running.map(side),
            "sample_seq": c.seq,
        })),
        "paused": s.paused,
        "outcome": s.outcome.map(|o| match o {
            Outcome::Win { winner, reason: r } => json!({
                "type": "win", "winner": side(winner), "reason": reason(r),
            }),
            Outcome::Draw { reason: r } => json!({"type": "draw", "reason": reason(r)}),
        }),
        "draw_offer": s.draw_offer.map(side),
        "claimable_draws": s.claimable_draws.iter().map(|&c| claim(c)).collect::<Vec<_>>(),
        "claimable_intended_draws": s.claimable_intended_draws.iter()
            .map(|&(c, mv)| json!({"uci": mv.to_string(), "reason": claim(c)}))
            .collect::<Vec<_>>(),
        "controlled_sides": s.controlled_sides.iter().map(|&c| side(c)).collect::<Vec<_>>(),
    })
}

fn study_value(s: &Study) -> Value {
    json!({
        "study_id": s.study_id,
        "initial_fen": s.initial_fen,
        "history": history(&s.history),
        "final_fen": s.history.last().map_or(&s.initial_fen, |m| &m.fen_after),
        "pgn_result": s.result,
        "variations_ignored": s.variations_ignored,
    })
}

fn history(moves: &[MoveRecord]) -> Value {
    moves
        .iter()
        .enumerate()
        .map(|(i, m)| {
            json!({
                "ply": i + 1,
                "uci": m.mv.to_string(),
                "san": m.san,
                "fen_after": m.fen_after,
            })
        })
        .collect()
}

pub(crate) fn side(side: Side) -> &'static str {
    match side {
        Side::White => "white",
        Side::Black => "black",
    }
}

pub(crate) fn side_from(name: &str) -> Option<Side> {
    [Side::White, Side::Black]
        .into_iter()
        .find(|&s| side(s) == name)
}

fn claim(claim: DrawClaim) -> &'static str {
    match claim {
        DrawClaim::Threefold => "threefold",
        DrawClaim::FiftyMove => "fifty_move",
    }
}

pub(crate) fn claim_result(result: ClaimResult) -> &'static str {
    match result {
        ClaimResult::Accepted => "accepted",
        ClaimResult::Rejected => "rejected",
    }
}

pub(crate) fn reason(reason: FinishReason) -> &'static str {
    match reason {
        FinishReason::Checkmate => "checkmate",
        FinishReason::Stalemate => "stalemate",
        FinishReason::DeadPosition => "dead_position",
        FinishReason::Resignation => "resignation",
        FinishReason::Timeout => "timeout",
        FinishReason::TimeoutNoPossibleMate => "timeout_no_possible_mate",
        FinishReason::Agreement => "agreement",
        FinishReason::ThreefoldClaim => "threefold_claim",
        FinishReason::FiftyMoveClaim => "fifty_move_claim",
        FinishReason::FivefoldRepetition => "fivefold_repetition",
        FinishReason::SeventyFiveMoveRule => "seventy_five_move_rule",
    }
}

pub(crate) fn reason_from(name: &str) -> Option<FinishReason> {
    use FinishReason as R;
    [
        R::Checkmate,
        R::Stalemate,
        R::DeadPosition,
        R::Resignation,
        R::Timeout,
        R::TimeoutNoPossibleMate,
        R::Agreement,
        R::ThreefoldClaim,
        R::FiftyMoveClaim,
        R::FivefoldRepetition,
        R::SeventyFiveMoveRule,
    ]
    .into_iter()
    .find(|&r| reason(r) == name)
}

fn error_code(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::NotFound => "not_found",
        ErrorCode::Forbidden => "forbidden",
        ErrorCode::StaleRevision => "stale_revision",
        ErrorCode::RequestConflict => "request_conflict",
        ErrorCode::IllegalMove => "illegal_move",
        ErrorCode::InvalidClaim => "invalid_claim",
        ErrorCode::Finished => "finished",
        ErrorCode::Unavailable => "unavailable",
        ErrorCode::InvalidRequest => "invalid_request",
        ErrorCode::NotApplicable => "not_applicable",
        ErrorCode::InvalidPgn => "invalid_pgn",
        ErrorCode::Cancelled => "cancelled",
        ErrorCode::Busy => "busy",
    }
}
