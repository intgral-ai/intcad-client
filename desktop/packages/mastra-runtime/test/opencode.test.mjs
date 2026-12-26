// What OpenCode Go is told about the conversation and the client (agent/opencode.mjs).
import assert from "node:assert/strict";
import { test } from "node:test";

import { CLIENT_NAME, SESSION_HEADER, identifyToOpenCodeGo, isOpenCodeGo } from "../agent/opencode.mjs";

const GO = "https://opencode.ai/inference/go/openai/v1/chat/completions";

/** The wrapped `fetch`, and the requests that went out. */
function recorded() {
  const sent = [];
  return { sent, fetch: identifyToOpenCodeGo(async (input, init) => sent.push({ input, init }), "outside") };
}

test("a conversation keeps its own ID, and two conversations differ", async () => {
  const { sent, fetch } = recorded();
  for (const thread of ["a", "a", "b"]) {
    await fetch(GO, { method: "POST", body: "{}", headers: { authorization: "Bearer k", "x-thread-id": thread, "user-agent": "ai-sdk/x" } });
  }
  assert.deepEqual(sent.map(({ init }) => init.headers.get(SESSION_HEADER)), ["a", "a", "b"]);
  for (const { init } of sent) {
    assert.equal(init.headers.get("authorization"), "Bearer k");
    assert.equal(init.headers.get("user-agent"), CLIENT_NAME);
    assert.equal(init.method, "POST");
    assert.equal(init.body, "{}");
  }
});

test("a request outside a conversation still has an ID, and one already there is kept", async () => {
  const { sent, fetch } = recorded();
  await fetch(new URL(GO));
  await fetch(new Request(GO, { headers: { authorization: "Bearer k" } }));
  await fetch(GO, { headers: { [SESSION_HEADER]: "own", "x-thread-id": "a" } });
  assert.deepEqual(sent.map(({ init }) => init.headers.get(SESSION_HEADER)), ["outside", "outside", "own"]);
  assert.equal(sent[1].init.headers.get("authorization"), "Bearer k");
});

test("no other service is told anything", async () => {
  const { sent, fetch } = recorded();
  const init = { headers: { "x-thread-id": "a" } };
  const others = ["https://api.openai.com/v1/responses", "https://opencode.ai.example.com/go", "http://opencode.ai/go", "https://opencode.ai/docs", "not a url"];
  for (const url of others) {
    assert.equal(isOpenCodeGo(url), false, url);
    await fetch(url, init);
  }
  assert.ok(sent.every((one, i) => one.input === others[i] && one.init === init));
});
