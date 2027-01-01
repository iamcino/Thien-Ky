//! The Host's side hands a search to JavaScript as text and gets text back. The
//! engine's side, another instance of this module in another Worker, thinks.
use std::{cell::RefCell, collections::HashMap, time::Duration};

use serde_json::{json, Value};
use tk_engine::{Rating, Strength};
use tk_host::{wire::Level, Cancel, Done, Engines, Found, Need, Opponent, Purpose, Searches, TkEngines};
use tk_protocol::{Clock, Ruleset, Side};
use tk_rules::{Game, Position};
use tk_search_api::{Report, StopToken};

use super::js;

const LEVELS: [Level; 5] = [Level::Easy, Level::Medium, Level::Hard, Level::Auto, Level::Sovereign];

thread_local! {
    static RUNNING: RefCell<(u64, HashMap<u64, Done>)> = RefCell::default();
    static ENGINES: TkEngines = TkEngines::new();
}

pub struct Elsewhere;

impl Searches for Elsewhere {
    fn start(&self, need: Need, game: &Game, done: Done) -> Option<Cancel> {
        let id = RUNNING.with_borrow_mut(|(last, running)| {
            *last += 1;
            running.insert(*last, done);
            *last
        });
        let text = ask(&need, game).to_string();
        unsafe { js::search(id as f64, text.as_ptr(), text.len()) };
        Some(Box::new(move || {
            unsafe { js::cancel(id as f64) };
            drop(take(id));
        }))
    }
}

fn take(id: u64) -> Option<Done> {
    RUNNING.with_borrow_mut(|(_, running)| running.remove(&id))
}

fn ask(need: &Need, game: &Game) -> Value {
    let opponent = match need.purpose {
        Purpose::Hint => Value::Null,
        Purpose::Machine(o) => json!({
            "level": LEVELS.iter().position(|l| *l == o.level),
            "rating": [o.rating.exact(), o.rating.games(), o.rating.streak()],
            "seed": o.seed.to_string(),
            "used": o.used.map(Strength::points),
        }),
    };
    json!({
        "opponent": opponent,
        "match": need.match_id,
        "clock": need.clock.map(|(c, i)| json!([c.white_ms, c.black_ms, c.running.map(|s| s == Side::White), i])),
        "fide": game.ruleset() != Ruleset::CasualV1,
        "start": game.start().to_fen(),
        "moves": game.moves().iter().map(|m| m.to_string()).collect::<Vec<_>>(),
    })
}

fn read(ask: &Value) -> Option<(Need, Game)> {
    let o = &ask["opponent"];
    let purpose = if o.is_null() {
        Purpose::Hint
    } else {
        let r = &o["rating"];
        Purpose::Machine(Opponent {
            level: LEVELS[o["level"].as_u64()? as usize],
            rating: Rating::restore(r[0].as_f64()?, r[1].as_u64()? as u32, r[2].as_i64()? as i32),
            seed: o["seed"].as_str()?.parse().ok()?,
            used: o["used"].as_i64().map(|p| Strength::new(p as i32)),
        })
    };
    let c = &ask["clock"];
    let clock = c.is_array().then(|| {
        let running = c[2].as_bool().map(|w| if w { Side::White } else { Side::Black });
        (Clock { white_ms: c[0].as_u64().unwrap(), black_ms: c[1].as_u64().unwrap(), running }, c[3].as_u64().unwrap())
    });
    assert!(ask["fide"] == false, "the trial plays casual games only");
    let mut game = Game::from_position(Ruleset::CasualV1, Position::from_fen(ask["start"].as_str()?).ok()?);
    for m in ask["moves"].as_array()? {
        game.play(m.as_str()?.parse().ok()?).ok()?;
    }
    Some((Need { purpose, match_id: ask["match"].as_str()?.to_owned(), clock }, game))
}

/// In the engine's Worker: thinks, and hands the result to `found`.
///
/// # Safety
/// `text` and `len` must come from `room`, once.
#[no_mangle]
pub unsafe extern "C" fn think(text: *mut u8, len: usize) {
    std::panic::set_hook(Box::new(|info| super::complain(&info.to_string())));
    tk_engine::use_clock(|| Duration::from_secs_f64(js::now_ms() / 1000.0));
    let text = Box::from_raw(std::ptr::slice_from_raw_parts_mut(text, len));
    let (need, game) = read(&serde_json::from_slice(&text).unwrap()).unwrap();
    let found = ENGINES.with(|engines| {
        let (mut engine, budget) = engines.open(need)?;
        let report = engine.search(&game, budget, &StopToken::default()).ok()?;
        Some(json!({"best": report.best.map(|m| m.to_string()), "nodes": report.nodes, "depth": report.depth,
            "model": report.model_id, "used": engine.used().map(Strength::points)}))
    });
    let text = found.unwrap_or_default().to_string();
    js::found(text.as_ptr(), text.len());
}

/// Back in the Host's Worker. `null` says that the search failed.
///
/// # Safety
/// `text` and `len` must come from `room`, once.
#[no_mangle]
pub unsafe extern "C" fn searched(id: f64, text: *mut u8, len: usize) {
    let text = Box::from_raw(std::ptr::slice_from_raw_parts_mut(text, len));
    let v: Value = serde_json::from_slice(&text).unwrap();
    let Some(done) = take(id as u64) else { return };
    if v.is_null() {
        return; // dropping `done` says so
    }
    done.found(Found {
        report: Report {
            best: v["best"].as_str().and_then(|m| m.parse().ok()),
            pv: Vec::new(),
            score: None,
            nodes: v["nodes"].as_u64().unwrap(),
            depth: v["depth"].as_u64().unwrap() as u16,
            stopped: false,
            model_id: v["model"].as_str().unwrap().to_owned(),
        },
        used: v["used"].as_i64().map(|p| Strength::new(p as i32)),
    });
}

