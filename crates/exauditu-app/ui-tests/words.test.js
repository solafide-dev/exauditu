// node --test crates/exauditu-app/ui-tests/words.test.js
import test from "node:test";
import assert from "node:assert/strict";
import { mark, headerLines, typed, results } from "../ui/words.js";

test("what was heard is marked, whatever its punctuation", () => {
  assert.deepEqual(mark("Turn with me to Mark 11, verse 1. Now", ["mark 11 verse 1"]),
    [["Turn with me to ", false], ["Mark 11, verse 1.", true], [" Now", false]]);
});

test("nothing heard, nothing marked", () => {
  assert.deepEqual(mark("So what did he come to do?", ["Verse 11", ""]), [["So what did he come to do?", false]]);
  assert.deepEqual(mark("", ["x"]), []);
});

test("two that overlap are marked as one", () => {
  assert.deepEqual(mark("John 3 verse 16", ["John 3", "3 verse 16"]), [["John 3 verse 16", true]]);
});

test("headers are read a line at a time", () => {
  assert.deepEqual(headerLines("Content-Type: application/json\n\nX-A: b:c"), [["Content-Type", "application/json"], ["X-A", "b:c"]]);
  assert.throws(() => headerLines("nonsense"), /Name: value/);
});

test("a filter's value has the kind of its detail", () => {
  assert.equal(typed("number", "3"), 3);
  assert.equal(typed("text", "3"), "3");
  assert.equal(typed("bool", "yes"), true);
  assert.equal(typed("number", "x"), "x");
});

test("what became of each action, as the detection grows surer", () => {
  const act = (action, does, why) => ({ action, does, why });
  const words = (d) => results({ summary: "John 3:16", settled: false, results: [], ...d }).map((r) => `${r[0]} ${r[2]}${r[4] ? `: ${r[4]}` : ""}`);
  const ran = (action, summary, update) => ({ action, summary, update, ok: true, kind: "api", result: "200 OK" });
  assert.deepEqual(words({ actions: [act("a", "nothing", "less sure than 0.85"), act("b", "wait"), act("c", "fire")] }),
    ["Not yet a: less sure than 0.85", "Waiting b: for a click", "Firing c"]);
  // One card was clicked; the other action has nothing to do with that.
  assert.deepEqual(words({ actions: [act("a", "nothing", "only when kind is explicit"), act("b", "wait")], ended: { how: "fired" }, results: [ran("b", "John 3:16", "new")] }),
    ["Fired b: 200 OK", "Not yet a: only when kind is explicit"]);
  assert.deepEqual(words({ actions: [act("a", "nothing", "only when kind is explicit"), act("b", "nothing", "it was let go")], settled: true, ended: { how: "dismissed" } }),
    ["Not fired a: only when kind is explicit", "Dismissed b"]);
  assert.deepEqual(words({ actions: [act("a", "fired")], settled: true, results: [ran("a", "John 3", "new"), ran("a", "John 3:16", "correction")] }),
    ["Fired a: John 3, 200 OK", "Corrected a: John 3:16, 200 OK"]);
  assert.deepEqual(words({ actions: [act("a", "fired", "its corrections are off")], settled: true, results: [ran("a", "John 3", "new")] }),
    ["Fired a: John 3, 200 OK", "Not corrected a: its corrections are off"]);
});
