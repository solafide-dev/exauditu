// node --test crates/exauditu-app/ui-tests/words.test.js
import test from "node:test";
import assert from "node:assert/strict";
import { mark, headerLines, typed } from "../ui/words.js";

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
