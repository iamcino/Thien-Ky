#!/usr/bin/env python3
"""Validate the separate puzzle extension without modifying base v1."""
import json
import unittest
from pathlib import Path
from copy import deepcopy

from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from test_wire_v1 import parse_wire, unique_keys, reject_non_json

CONTRACTS = Path(__file__).resolve().parents[1] / "contracts"

def read(folder, name):
    return json.loads((CONTRACTS / folder / name).read_text(encoding="utf-8"),
                      object_pairs_hook=unique_keys, parse_constant=reject_non_json)

class PuzzleV1(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.core = read("v1", "wire.schema.json")
        cls.puzzle = read("puzzle-v1", "wire.schema.json")
        Draft202012Validator.check_schema(cls.puzzle)
        cls.registry = Registry().with_resource(cls.core["$id"], Resource.from_contents(cls.core))
        cls.v = Draft202012Validator(cls.puzzle, registry=cls.registry)
        cls.base = Draft202012Validator(cls.core)
        cls.pos = read("puzzle-v1", "positive.json")
        cls.neg = read("puzzle-v1", "negative.json")

    def test_positive(self):
        for name, data in self.pos.items():
            with self.subTest(name=name):
                self.v.validate(parse_wire(json.dumps(data, ensure_ascii=False)))

    def test_negative(self):
        for name, data in self.neg.items():
            with self.subTest(name=name):
                self.assertFalse(self.v.is_valid(data))

    def test_directions(self):
        req = Draft202012Validator({**self.puzzle, "oneOf":[{"$ref":"#/$defs/request"}]}, registry=self.registry)
        resp = Draft202012Validator({**self.puzzle, "oneOf":[{"$ref":"#/$defs/response"}]}, registry=self.registry)
        for name,data in self.pos.items():
            with self.subTest(name=name):
                self.assertNotEqual(req.is_valid(data),resp.is_valid(data))

    def test_core_wire_unchanged_and_shared_play_envelope(self):
        for name in ("play", "play_promotion", "get", "stale", "not_found"):
            self.assertTrue(self.base.is_valid(self.pos[name]), name)
        for name in ("select","list_all","solution_request","retried","wrong","solved","page","snapshot"):
            self.assertFalse(self.base.is_valid(self.pos[name]), name)
        regular = read("v1","positive.json")["play"]
        self.assertTrue(self.base.is_valid(regular))
        self.assertFalse(self.v.is_valid(regular))

    def test_no_answer_fields_in_normal_reply_shapes(self):
        for fixture in ("page","selected","snapshot","correct","wrong","solved","retried","stale"):
            for key in ("solution","answer","line","proof","best_move","source_refs","upstream_id"):
                with self.subTest(fixture=fixture,key=key):
                    obj=deepcopy(self.pos[fixture])
                    if "snapshot" in obj: obj["snapshot"][key]=[]
                    elif "items" in obj and obj["items"]: obj["items"][0]["puzzle"][key]=[]
                    else: obj[key]=[]
                    self.assertFalse(self.v.is_valid(obj))

    def test_solved_points_by_difficulty_and_cap(self):
        for level, points in (("easy",100),("medium",200),("hard",300)):
            for cap,attempt,assistance,revealed in ((100,1,"none",False),(85,1,"piece",False),(60,2,"piece",False),(0,2,"none",True)):
                with self.subTest(level=level,cap=cap):
                    p=deepcopy(self.pos["solved"])
                    s=p["snapshot"];s["puzzle"]["difficulty"]=level
                    awarded=points*cap//100
                    s.update(attempt=attempt,assistance=assistance,revealed_ever=revealed,
                             score_cap_percent=cap,attempt_points=awarded,best_points=awarded)
                    self.v.validate(p)
                    s["attempt_points"]=awarded+1
                    self.assertFalse(self.v.is_valid(p))

    def test_cap_matrix_and_reveal_history(self):
        # Snapshot cannot distinguish a late reveal from a prior reveal
        # after an attempt >=2 has already solved; Host must replay events.
        for attempt in (1, 2, 7):
            for assistance in ("none", "piece", "move"):
                normal = min(100 if attempt == 1 else 60,
                             {"none": 100, "piece": 85, "move": 60}[assistance])
                for revealed in (False, True):
                    for cap in (0, 60, 85, 100):
                        with self.subTest(attempt=attempt, assistance=assistance,
                                          revealed=revealed, cap=cap):
                            active = deepcopy(self.pos["snapshot"])
                            active["snapshot"].update(attempt=attempt, assistance=assistance,
                                revealed_ever=revealed, score_cap_percent=cap)
                            valid = (not revealed and cap == normal) or (
                                revealed and attempt >= 2 and cap == 0)
                            self.assertEqual(self.v.is_valid(active), valid)
                            solved = deepcopy(self.pos["solved"])
                            solved["snapshot"].update(attempt=attempt, assistance=assistance,
                                revealed_ever=revealed, score_cap_percent=cap,
                                attempt_points=cap, best_points=cap)
                            valid = cap == normal or (revealed and attempt >= 2 and cap == 0)
                            self.assertEqual(self.v.is_valid(solved), valid)

    def test_strict_parser_shared_with_wire(self):
        for raw in ('{"version":1,"version":1}', '{"expected_rev":1.0}', '{"expected_rev":1e0}',
                    '{"expected_rev":-0}', '{"version":NaN}'):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                parse_wire(raw)
        self.v.validate(parse_wire(json.dumps(self.pos["play"])))

if __name__ == "__main__":
    unittest.main()
