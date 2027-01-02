//! The codec against Team A's fixtures. No Host runs here.
mod common;

use common::Schema;
use serde_json::{json, Value};
use tk_host::wire::{decode, DecodeError};

fn fixtures(text: &str) -> serde_json::Map<String, Value> {
    serde_json::from_str(text).unwrap()
}

fn positive() -> serde_json::Map<String, Value> {
    fixtures(include_str!("../../../contracts/v1/positive.json"))
}

fn negative() -> serde_json::Map<String, Value> {
    fixtures(include_str!("../../../contracts/v1/negative.json"))
}

#[test]
fn the_test_validator_agrees_with_every_contract_fixture() {
    let schema = Schema::wire();
    let (positive, negative) = (positive(), negative());
    assert_eq!((positive.len(), negative.len()), (67, 68));
    for (name, message) in &positive {
        assert!(schema.message(message), "{name}");
        assert_ne!(schema.request(message), schema.response(message), "{name}");
    }
    for (name, message) in &negative {
        assert!(!schema.message(message), "{name}");
    }
}

#[test]
fn decodes_exactly_the_valid_requests() {
    let schema = Schema::wire();
    let mut decoded = 0;
    for (name, message) in positive() {
        let ok = decode(message.to_string().as_bytes()).is_ok();
        assert_eq!(ok, schema.request(&message), "{name}");
        decoded += usize::from(ok);
    }
    assert_eq!(decoded, 21);
    for (name, message) in negative() {
        assert!(decode(message.to_string().as_bytes()).is_err(), "{name}");
    }
}

#[test]
fn the_extension_for_puzzles_is_read_as_its_contract_says() {
    let (core, schema) = (Schema::wire(), Schema::puzzles());
    let positive = fixtures(include_str!("../../../contracts/puzzle-v1/positive.json"));
    let negative = fixtures(include_str!("../../../contracts/puzzle-v1/negative.json"));
    assert_eq!((positive.len(), negative.len()), (30, 51));
    let mut decoded = 0;
    for (name, message) in &positive {
        assert!(schema.message(message), "{name}");
        assert_ne!(schema.request(message), schema.response(message), "{name}");
        let ok = decode(message.to_string().as_bytes()).is_ok();
        assert_eq!(ok, schema.request(message), "{name}");
        decoded += u32::from(ok);
    }
    assert_eq!(decoded, 10);
    for (name, message) in &negative {
        assert!(!schema.message(message), "{name}");
        // Two of them are for an ordinary match.
        let ok = decode(message.to_string().as_bytes()).is_ok();
        assert_eq!(ok, core.request(message), "{name}");
    }
}

#[test]
fn every_field_is_required_and_no_other_is_allowed() {
    strictly(&Schema::wire(), positive());
    let text = include_str!("../../../contracts/puzzle-v1/positive.json");
    strictly(&Schema::puzzles(), fixtures(text));
}

fn strictly(schema: &Schema, positive: serde_json::Map<String, Value>) {
    fn paths(v: &Value, at: &str, out: &mut Vec<String>) {
        if let Value::Object(map) = v {
            out.push(at.to_owned());
            for (key, v) in map {
                paths(v, &format!("{at}/{key}"), out);
            }
        }
    }
    for (name, message) in positive {
        if !schema.request(&message) {
            continue;
        }
        let mut objects = Vec::new();
        paths(&message, "", &mut objects);
        for path in objects {
            let mut extra = message.clone();
            let object = extra.pointer_mut(&path).unwrap().as_object_mut().unwrap();
            let keys: Vec<String> = object.keys().cloned().collect();
            object.insert("extra".to_owned(), json!(1));
            assert!(
                decode(extra.to_string().as_bytes()).is_err(),
                "{name}{path}"
            );
            for key in keys {
                let mut less = message.clone();
                let object = less.pointer_mut(&path).unwrap().as_object_mut().unwrap();
                object.remove(&key);
                let result = decode(less.to_string().as_bytes());
                assert!(result.is_err(), "{name}{path} without {key}");
            }
        }
    }
}

#[test]
fn refuses_what_json_schema_cannot_see() {
    let valid = positive()["play"].to_string();
    assert!(decode(valid.as_bytes()).is_ok());
    let rev = r#""expected_rev":1"#;
    assert!(valid.contains(rev));
    let over = "9007199254740992";
    for token in [
        "1.0", "1e0", "-0", "-1", over, "1e400", "NaN", "01", "\"1\"",
    ] {
        let message = valid.replace(rev, &format!(r#""expected_rev":{token}"#));
        assert!(decode(message.as_bytes()).is_err(), "{token}");
    }
    let largest = valid.replace(rev, r#""expected_rev":9007199254740991"#);
    assert!(decode(largest.as_bytes()).is_ok());
    for broken in [
        valid.replacen('{', r#"{"version":1,"#, 1),
        valid.replace(r#""type":"play""#, r#""type":"play","type":"play""#),
        format!("{valid}{valid}"),
        format!("[{valid}]"),
        valid[..valid.len() - 1].to_owned(),
    ] {
        assert_eq!(
            decode(broken.as_bytes()),
            Err(DecodeError::Transport),
            "{broken}"
        );
    }
    assert_eq!(decode(b"\xff\xfe"), Err(DecodeError::Transport));
    assert!(decode("[".repeat(100_000).as_bytes()).is_err());
}

#[test]
fn answers_a_bad_request_only_under_a_usable_id() {
    let invalid = |id: &str| {
        Err(DecodeError::Invalid {
            request_id: id.to_owned(),
        })
    };
    let v2 = br#"{"version":2,"type":"get_snapshot","request_id":"a","match_id":"m"}"#;
    assert_eq!(decode(v2), invalid("a"));
    assert_eq!(decode(br#"{"request_id":"b"}"#), invalid("b"));
    for id in ["", "-x", "a b", "a\n", "é", &"a".repeat(129)] {
        let message = json!({"version": 1, "type": "get_study", "request_id": id, "study_id": "s"});
        let result = decode(message.to_string().as_bytes());
        assert_eq!(result, Err(DecodeError::Transport), "{id:?}");
    }
}

#[test]
fn pgn_is_limited_in_bytes() {
    for c in ["a", "é", "棋", "♚"] {
        let fits = c.repeat(262_144 / c.len()) + &"a".repeat(262_144 % c.len());
        let message = |pgn: &str| {
            json!({"version": 1, "type": "import_pgn", "request_id": "a", "pgn": pgn}).to_string()
        };
        assert!(decode(message(&fits).as_bytes()).is_ok());
        assert!(decode(message(&(fits + "a")).as_bytes()).is_err());
    }
}
