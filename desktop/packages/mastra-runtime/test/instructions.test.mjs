// The standing instructions every session is given (agent/session.mjs, `hostOf`), for refusals.
//
// A real window on 2026-12-15: with the Intcad account signed out and no goal handed over, the
// Assistant answered with tool names and the tools' raw error text, said its access would work
// again (the generic ticket tools are held by design), and never named Tickets › New goal.
// These tests hold the instructions that turn a refusal into plain words.

import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";

import { LANGUAGE, hostOf } from "../agent/session.mjs";

/** The instructions of an ordinary chat with no project, as the app opens it. */
const chat = () => hostOf({ _meta: { intcad: {} } }).instructions;

/**
 * The labels the route names, as the window shows them: [English, Chinese]. The reply language
 * can differ from the UI language, so both are named.
 */
const LABELS = [
  ["Tickets", "工单"],
  ["New goal", "新目标"],
  ["Hand to the assistant", "交给助手"],
  ["New chat", "新对话"],
  ["Open Assistant", "打开助手"],
];

/** Every locale message the window can show: the catalogs and the pending overlays. */
function windowLabels() {
  const locales = new URL("../../../assets/locales/", import.meta.url);
  const pending = new URL("pending/", locales);
  return [
    readFileSync(new URL("en.json", locales), "utf8"),
    readFileSync(new URL("zh.json", locales), "utf8"),
    ...readdirSync(pending).map(name => readFileSync(new URL(name, pending), "utf8")),
  ].join("\n");
}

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

test("the route names every label in both languages, as the window shows them", () => {
  const text = chat();
  const locale = windowLabels();
  for (const [english, chinese] of LABELS) {
    assert.ok(text.includes(english), `route does not name ${english}`);
    assert.ok(text.includes(chinese), `route does not name ${chinese}`);
    assert.ok(locale.includes(english), `${english} is not a window label`);
    assert.ok(locale.includes(chinese), `${chinese} is not a window label`);
  }
});

test("the route starts a New chat and then opens the saved goal there", () => {
  // A chat with a person's message cannot open the Assistant for a goal, so New chat comes first.
  const text = chat();
  const start = text.indexOf("New chat");
  const open = text.indexOf("Open Assistant");
  assert.ok(start !== -1 && open > start, "New chat must come before Open Assistant");
});

test("the goal rule is limited to a chat with no goal handed over", () => {
  // The app continues a handed-over goal in its bound chat, so the rule must say which chat it is for.
  assert.match(chat(), /no goal has been handed over to this chat/i);
});

test("a chat with no goal handed over points the person to the route when asked to create or track one", () => {
  const text = chat();
  assert.match(text, /asks to create or track/i);
  assert.match(text, /point them there/i);
});

test("the goal rule never forbids continuing a handed-over goal", () => {
  const text = chat();
  for (const forbidden of [/continues it/i, /nothing said in this chat/i, /cannot continue/i, /does not continue/i]) {
    assert.doesNotMatch(text, forbidden);
  }
});

test("a guess of the next step is not told how a refusal is answered", () => {
  const { project, instructions } = hostOf({ _meta: { intcad: { nextStep: true } } });
  assert.equal(project, null);
  assert.doesNotMatch(instructions, /Tickets/);
  assert.doesNotMatch(instructions, /refused tool/i);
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
