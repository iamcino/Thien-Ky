#!/usr/bin/env python3
"""Check public wire shape and strict parser constraints. Never simulates a Host."""
import json
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[1] / "contracts" / "v1"
PGN_MAX_BYTES = 262144


def unique_keys(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"Duplicate key: {key}")
        out[key] = value
    return out


def reject_non_json(value):
    raise ValueError(f"Not a JSON number: {value}")


def parse_int_token(value):
    if value == "-0":
        raise ValueError("Negative zero is not an unsigned integer token")
    return int(value)


def reject_float_token(value):
    raise ValueError(f"Expected an integer JSON token, not {value}")


def parse_wire(payload):
    """Shape-independent lexical/UTF-8 guards for the Rust/JS wire agreement."""
    value = json.loads(
        payload,
        object_pairs_hook=unique_keys,
        parse_constant=reject_non_json,
        parse_float=reject_float_token,
        parse_int=parse_int_token,
    )
    # JSON Schema's maxLength counts characters, not UTF-8 bytes.
    if isinstance(value, dict) and isinstance(value.get("pgn"), str):
        if len(value["pgn"].encode("utf-8", errors="strict")) > PGN_MAX_BYTES:
            raise ValueError("PGN exceeds UTF-8 byte limit")
    return value


def read(name):
    # The fixture container is not itself a wire message. Negative fixtures
    # include numbers the strict wire parser should reject.
    return json.loads(
        (ROOT / name).read_text(encoding="utf-8"),
        object_pairs_hook=unique_keys,
        parse_constant=reject_non_json,
    )


class WireV1(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.schema = read("wire.schema.json")
        Draft202012Validator.check_schema(cls.schema)
        cls.validator = Draft202012Validator(cls.schema)

    def validate_wire(self, raw):
        self.validator.validate(parse_wire(raw))

    def test_positive_compatibility_fixtures(self):
        for name, payload in read("positive.json").items():
            with self.subTest(name=name):
                self.validate_wire(json.dumps(payload, ensure_ascii=False))

    def test_negative_compatibility_fixtures(self):
        for name, payload in read("negative.json").items():
            with self.subTest(name=name):
                self.assertFalse(self.validator.is_valid(payload))

    def test_fixture_directions(self):
        request = Draft202012Validator({**self.schema, "oneOf": [{"$ref": "#/$defs/request"}]})
        response = Draft202012Validator({**self.schema, "oneOf": [{"$ref": "#/$defs/response"}]})
        for name, payload in read("positive.json").items():
            with self.subTest(name=name):
                self.assertNotEqual(request.is_valid(payload), response.is_valid(payload))

    def test_machine_levels_are_additive_and_case_sensitive(self):
        levels = ["easy", "medium", "hard", "auto", "sovereign"]
        self.assertEqual(self.schema["$defs"]["level"]["enum"], levels)
        fixtures = read("positive.json")
        for level in levels:
            for side in ("white", "black"):
                with self.subTest(level=level, side=side):
                    request = json.loads(json.dumps(fixtures["create_machine_black"]))
                    request["settings"]["mode"].update(level=level, human_side=side)
                    self.validate_wire(json.dumps(request))
            snapshot = json.loads(json.dumps(fixtures["snapshot_black_after_white"]))
            snapshot["snapshot"]["settings"]["mode"]["level"] = level
            self.validate_wire(json.dumps(snapshot))
        for level in ("Sovereign", "Celestial Sovereign", "Thiên Vương", "expert", "sovereign "):
            with self.subTest(invalid=level):
                request = json.loads(json.dumps(fixtures["create_machine_black"]))
                request["settings"]["mode"]["level"] = level
                self.assertFalse(self.validator.is_valid(request))

    def test_strict_input_parser(self):
        for payload in [
            '{"version": 1, "version": 0}', '{"rev": NaN}', '{"rev": -0}',
            '{"rev": 1.0}', '{"rev": 1e0}', '{"rev": 1.25}',
        ]:
            with self.subTest(payload=payload), self.assertRaises(ValueError):
                parse_wire(payload)
        valid = json.dumps(read("positive.json")["play"])
        self.validate_wire(valid)
        for form in ("1.0", "1e0", "-0"):
            with self.subTest(form=form), self.assertRaises(ValueError):
                self.validate_wire(valid.replace('"expected_rev": 1', f'"expected_rev": {form}'))
        self.assertEqual(parse_wire('{"rev": 9007199254740991}')["rev"], 9007199254740991)

    def test_pgn_utf8_byte_limit(self):
        msg = dict(read("positive.json")["import_pgn"])
        for char in ("a", "é", "棋", "♚"):
            with self.subTest(char=char):
                size = len(char.encode("utf-8"))
                msg["pgn"] = char * (PGN_MAX_BYTES // size) + "a" * (PGN_MAX_BYTES % size)
                self.validate_wire(json.dumps(msg, ensure_ascii=False))
                self.assertEqual(len(msg["pgn"].encode("utf-8")), PGN_MAX_BYTES)
                msg["pgn"] += "a"
                with self.assertRaisesRegex(ValueError, "UTF-8 byte limit"):
                    self.validate_wire(json.dumps(msg, ensure_ascii=False))
        msg["pgn"] = "\ud800"
        with self.assertRaises(UnicodeEncodeError):
            self.validate_wire(json.dumps(msg))

    def test_all_finish_reasons_and_error_codes_have_positive_fixtures(self):
        fixtures = read("positive.json").values()
        outcomes = {
            (x["snapshot"]["outcome"]["type"], x["snapshot"]["outcome"]["reason"])
            for x in fixtures if x.get("snapshot", {}).get("outcome")
        }
        errors = {x["code"] for x in fixtures if x["type"] == "error"}
        reasons = {(v["properties"]["type"]["const"], reason) for v in self.schema["$defs"]["outcome"]["oneOf"]
                   for reason in v["properties"]["reason"]["enum"]}
        self.assertEqual(outcomes, reasons)
        self.assertEqual(errors, set(self.schema["$defs"]["error_code"]["enum"]))


if __name__ == "__main__":
    unittest.main()
