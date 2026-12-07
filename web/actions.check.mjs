#!/usr/bin/env node
// Tiny dependency-free check for the shared OSC action-manifest parser.
//
//   node web/actions.check.mjs
//
// This is not part of the build; it just pins the payload grammar the guest
// emits (`<token>|<label>` fields separated by `;`).

import assert from "node:assert/strict";
import { parseActions } from "./actions.js";

const menu = parseActions("1|1P UMPIRE;2|2P hot-seat;3|Checkers;q|quit");
assert.deepEqual(menu, [
  { token: "1", label: "1P UMPIRE" },
  { token: "2", label: "2P hot-seat" },
  { token: "3", label: "Checkers" },
  { token: "q", label: "quit" },
]);

// Labels may contain a pipe; only the first one separates token from label.
assert.deepEqual(parseActions("moves|Moves (a|b)"), [
  { token: "moves", label: "Moves (a|b)" },
]);

// A bare token is its own label; empty fields are skipped.
assert.deepEqual(parseActions("1; ;r|Rock;"), [
  { token: "1", label: "1" },
  { token: "r", label: "Rock" },
]);

assert.deepEqual(parseActions(""), []);

console.log("actions: parser ok");
