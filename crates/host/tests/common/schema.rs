//! The part of JSON Schema that both `wire.schema.json` use. `tests/wire.rs` holds
//! it to all of Team A's positive and negative fixtures. An unknown keyword or
//! pattern panics, so a contract change cannot slip past unnoticed.
use serde_json::Value;

pub struct Schema(Value);

impl Schema {
    pub fn wire() -> Self {
        let text = include_str!("../../../../contracts/v1/wire.schema.json");
        Self(serde_json::from_str(text).unwrap())
    }

    /// The extension for puzzles, which refers to the other one.
    pub fn puzzles() -> Self {
        const CORE: &str = "https://github.com/iamcino/Thien-Ky/contracts/v1/wire.schema.json";
        let text = include_str!("../../../../contracts/puzzle-v1/wire.schema.json");
        let text = text.replace(&format!("{CORE}#/$defs/"), "#/$defs/core_");
        let mut schema: Value = serde_json::from_str(&text).unwrap();
        let core = include_str!("../../../../contracts/v1/wire.schema.json");
        let core = core.replace("#/$defs/", "#/$defs/core_");
        let core: Value = serde_json::from_str(&core).unwrap();
        for (name, rule) in core["$defs"].as_object().unwrap() {
            schema["$defs"][format!("core_{name}")] = rule.clone();
        }
        Self(schema)
    }

    pub fn message(&self, v: &Value) -> bool {
        self.valid(&self.0, v)
    }

    pub fn request(&self, v: &Value) -> bool {
        self.valid(&self.0["$defs"]["request"], v)
    }

    pub fn response(&self, v: &Value) -> bool {
        self.valid(&self.0["$defs"]["response"], v)
    }

    fn valid(&self, schema: &Value, v: &Value) -> bool {
        let schema = schema.as_object().unwrap();
        let all = |list: &Value| list.as_array().unwrap().iter().all(|s| self.valid(s, v));
        let count = |list: &Value| {
            let list = list.as_array().unwrap().iter();
            list.filter(|s| self.valid(s, v)).count()
        };
        schema.iter().all(|(keyword, rule)| match keyword.as_str() {
            "$schema" | "$id" | "title" | "description" | "$defs" => true,
            // Handled by "if" and "properties".
            "then" | "else" => schema.contains_key("if"),
            "$ref" => {
                let name = rule.as_str().unwrap().strip_prefix("#/$defs/").unwrap();
                self.valid(&self.0["$defs"][name], v)
            }
            "oneOf" => count(rule) == 1,
            "anyOf" => count(rule) > 0,
            "allOf" => all(rule),
            "not" => !self.valid(rule, v),
            "if" => {
                let branch = if self.valid(rule, v) { "then" } else { "else" };
                schema.get(branch).is_none_or(|s| self.valid(s, v))
            }
            "const" => v == rule,
            "enum" => rule.as_array().unwrap().contains(v),
            "type" => match rule.as_str().unwrap() {
                "object" => v.is_object(),
                "array" => v.is_array(),
                "string" => v.is_string(),
                "integer" => v.is_i64() || v.is_u64(),
                "boolean" => v.is_boolean(),
                "null" => v.is_null(),
                other => panic!("type {other}"),
            },
            "properties" => v.as_object().is_none_or(|o| {
                let rules = rule.as_object().unwrap().iter();
                rules
                    .filter_map(|(name, s)| Some((s, o.get(name)?)))
                    .all(|(s, value)| self.valid(s, value))
            }),
            "required" => v.as_object().is_none_or(|o| {
                let names = rule.as_array().unwrap().iter();
                names
                    .map(|n| n.as_str().unwrap())
                    .all(|n| o.contains_key(n))
            }),
            "additionalProperties" => {
                assert_eq!(rule, &Value::Bool(false));
                let known = schema["properties"].as_object().unwrap();
                v.as_object()
                    .is_none_or(|o| o.keys().all(|k| known.contains_key(k)))
            }
            "items" => v
                .as_array()
                .is_none_or(|a| a.iter().all(|item| self.valid(rule, item))),
            "uniqueItems" => v
                .as_array()
                .is_none_or(|a| a.iter().enumerate().all(|(i, x)| !a[..i].contains(x))),
            "minItems" => v
                .as_array()
                .is_none_or(|a| a.len() as u64 >= rule.as_u64().unwrap()),
            "maxItems" => v
                .as_array()
                .is_none_or(|a| a.len() as u64 <= rule.as_u64().unwrap()),
            "minimum" => v.as_i64().is_none_or(|n| n >= rule.as_i64().unwrap()),
            "maximum" => v.as_i64().is_none_or(|n| n <= rule.as_i64().unwrap()),
            "minLength" => v
                .as_str()
                .is_none_or(|s| s.chars().count() as u64 >= rule.as_u64().unwrap()),
            "maxLength" => v
                .as_str()
                .is_none_or(|s| s.chars().count() as u64 <= rule.as_u64().unwrap()),
            "pattern" => v
                .as_str()
                .is_none_or(|s| matches(rule.as_str().unwrap(), s)),
            other => panic!("keyword {other}"),
        })
    }
}

fn matches(pattern: &str, s: &str) -> bool {
    let id = |s: &str, most: usize| {
        (1..=most).contains(&s.len())
            && s.starts_with(|c: char| c.is_ascii_alphanumeric())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._~-".contains(c))
    };
    match pattern {
        r"^pz-[A-Za-z0-9][A-Za-z0-9._~-]{0,124}$(?![\s\S])" => {
            s.strip_prefix("pz-").is_some_and(|s| id(s, 125))
        }
        r"^puz-[A-Za-z0-9][A-Za-z0-9._~-]{0,123}$(?![\s\S])" => {
            s.strip_prefix("puz-").is_some_and(|s| id(s, 124))
        }
        r"^[A-Za-z0-9._~-]+$(?![\s\S])" => {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._~-".contains(c))
        }
        r"^[a-h][1-8]$(?![\s\S])" => s.len() == 2 && matches_square(s),
        r"^[A-Za-z0-9][A-Za-z0-9._~-]*$(?![\s\S])" => {
            s.starts_with(|c: char| c.is_ascii_alphanumeric())
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._~-".contains(c))
        }
        r"^[a-h][1-8][a-h][1-8][qrbn]?$(?![\s\S])" => {
            let sets = ["abcdefgh", "12345678", "abcdefgh", "12345678", "qrbn"];
            s.is_ascii()
                && (4..=5).contains(&s.len())
                && s.chars().zip(sets).all(|(c, set)| set.contains(c))
        }
        r"^([a-h][1-8])\1" => {
            s.is_ascii() && s.len() >= 4 && s[..2] == s[2..4] && matches_square(&s[..2])
        }
        "  " => s.contains("  "),
        p if p.starts_with("^[prnbqkPRNBQK1-8]+(?:/") => fen(s),
        other => panic!("pattern {other}"),
    }
}

fn matches_square(s: &str) -> bool {
    let b = s.as_bytes();
    (b'a'..=b'h').contains(&b[0]) && (b'1'..=b'8').contains(&b[1])
}

fn fen(s: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let fields: Vec<&str> = s.split(' ').collect();
    let [board, side, castling, target, half, full] = fields[..] else {
        return false;
    };
    let ranks: Vec<&str> = board.split('/').collect();
    let mut rights = "KQkq".chars();
    ranks.len() == 8
        && ranks
            .iter()
            .all(|r| !r.is_empty() && r.chars().all(|c| "prnbqkPRNBQK12345678".contains(c)))
        && matches!(side, "w" | "b")
        && (castling == "-" || castling.chars().all(|c| rights.any(|r| r == c)))
        && (target == "-"
            || target.len() == 2 && matches_square(target) && matches!(&target[1..], "3" | "6"))
        && (half == "0" || number(half) && !half.starts_with('0'))
        && number(full)
        && !full.starts_with('0')
}
