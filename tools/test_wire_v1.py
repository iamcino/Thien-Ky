#!/usr/bin/env python3
"""Check the proposal's public JSON wire shape; no chess or Host is simulated."""
import json
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[1] / "contracts" / "v1"


def unique_keys(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"Duplicate key: {key}")
        out[key] = value
    return out


def reject_non_json(value):
    raise ValueError(f"Not a JSON number: {value}")


def read(name):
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

    def test_positive_compatibility_fixtures(self):
        for name, payload in read("positive.json").items():
            with self.subTest(name=name):
                self.validator.validate(payload)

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

    def test_strict_input_parser(self):
        for payload in ['{"version": 1, "version": 0}', '{"rev": NaN}']:
            with self.subTest(payload=payload), self.assertRaises(ValueError):
                json.loads(payload, object_pairs_hook=unique_keys, parse_constant=reject_non_json)


if __name__ == "__main__":
    unittest.main()
