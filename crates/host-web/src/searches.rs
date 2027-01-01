//! Searches run in Workers of their own, `web/engine-worker.mjs`.
//! `web/engines.mjs` decides which one.
use std::{cell::RefCell, collections::HashMap, time::Duration};

use tk_host::{Cancel, Done, Engines, Found, Need, Purpose, Searches, TkEngines};
use tk_rules::Game;
use tk_search_api::StopToken;

use crate::{ask, js};

/// Hints share one Worker. No match has this ID. Must agree with `engines.mjs`.
const HINTS: &str = "hints";

#[derive(Default)]
struct Running {
    last: u32,
    searches: HashMap<u32, Done>,
}

thread_local! {
    static RUNNING: RefCell<Running> = RefCell::default();
    static ENGINES: TkEngines = TkEngines::new();
}

/// What the Host uses, in its own Worker.
pub struct Workers;

impl Searches for Workers {
    fn start(&self, need: Need, game: &Game, done: Done) -> Option<Cancel> {
        let id = RUNNING.with_borrow_mut(|running| {
            running.last = running.last.wrapping_add(1);
            running.last
        });
        // A machine gets to know its match, so each match keeps its Worker.
        let key = match need.purpose {
            Purpose::Machine(_) => &need.match_id,
            Purpose::Hint => HINTS,
        };
        if !js::search(id, key, &ask::write(&need, game)) {
            return None;
        }
        RUNNING.with_borrow_mut(|running| running.searches.insert(id, done));
        Some(Box::new(move || {
            js::cancel(id);
            drop(take(id));
        }))
    }

    fn forget(&self, match_id: &str) {
        js::forget(match_id);
    }
}

/// Out of the map first, because the Host hears of it when it is dropped.
fn take(id: u32) -> Option<Done> {
    RUNNING.with_borrow_mut(|running| running.searches.remove(&id))
}

/// In the Host's Worker: the text in `room` is what search `id` found. Anything
/// else there, or nothing, says that it failed.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn searched(id: u32) {
    let text = js::take_message();
    if let (Some(done), Some(found)) = (take(id), ask::read_found(&text)) {
        done.found(found);
    }
}

/// In the engine's Worker: does the search in `room`, which was asked for
/// `late_ms` ago, and hands the result to `found`. An empty one if it failed.
#[allow(unsafe_code)] // for the name alone
#[no_mangle]
pub extern "C" fn think(late_ms: f64) {
    std::panic::set_hook(Box::new(|info| js::complain(&info.to_string())));
    tk_engine::use_clock(|| Duration::from_secs_f64(js::now_ms().max(0.0) / 1000.0));
    let found = search(&js::take_message(), late_ms.max(0.0) as u64);
    js::found(&found.as_ref().map(ask::write_found).unwrap_or_default());
}

fn search(text: &[u8], late_ms: u64) -> Option<Found> {
    let (need, game) = ask::read(text, late_ms)?;
    let (mut engine, budget) = ENGINES.with(|engines| engines.open(need))?;
    // Nothing can set this from outside. To cancel is to end the Worker.
    let report = engine.search(&game, budget, &StopToken::default()).ok()?;
    let used = engine.used();
    Some(Found { report, used })
}
