// The standing instructions every session is given (agent/session.mjs, `hostOf`), for refusals.
//
// A real window on 2026-12-15: with the Intcad account signed out and no goal handed over, the
// Assistant answered with tool names and the tools' raw error text, said its access would work
// again (the generic ticket tools are held by design), and never named Tickets › New goal.
// These tests hold the instructions that turn a refusal into plain words.

import assert from "node:assert/strict";
import { test } from "node:test";

import { LANGUAGE, hostOf } from "../agent/session.mjs";

/** The instructions of an ordinary chat with no project, as the app opens it. */
const chat = () => hostOf({ _meta: { intcad: {} } }).instructions;

test("a refused tool is explained in plain words, never as a tool name or error text", () => {
  const text = chat();
  assert.match(text, /refus/i);
  assert.match(text, /tool names/i);
  assert.match(text, /error (?:codes|text)/i);
  assert.match(text, /what the person can do/i);
});

test("a goal asked for in chat points to Tickets › New goal, then Hand to the assistant", () => {
  const text = chat();
  assert.match(text, /Tickets › New goal/);
  assert.match(text, /Hand to the assistant/);
});

test("a refusal that needs the Intcad account asks the person to sign in to Intcad", () => {
  assert.match(chat(), /sign in to Intcad/i);
});

test("access is not promised to work again unless the refusal says it is temporary", () => {
  const text = chat();
  assert.match(text, /work again/i);
  assert.match(text, /temporar/i);
});

test("the app's note and the language line still come first", () => {
  const { project, instructions } = hostOf({
    _meta: { systemPrompt: { append: "note from the app" }, intcad: {} },
  });
  assert.equal(project, null);
  assert.ok(instructions.startsWith(`note from the app\n\n${LANGUAGE}`), instructions.slice(0, 200));
});
