// What OpenCode Go asks of a client (https://opencode.ai/docs/console/go/): a session ID that stays
// the same for a conversation, and the client's own name. Mastra Code sends the conversation's ID
// under another name, so without this OpenCode Go refuses every request.
import { randomUUID } from 'node:crypto';

export const SESSION_HEADER = 'x-opencode-session';
export const CLIENT_NAME = 'intcad-assistant';

/** Whether `url` is OpenCode Go's. As `is_opencode_go` in the app's `agent_chat/host_ai/go.rs`. */
export function isOpenCodeGo(url) {
  const { origin, pathname } = URL.parse(url) ?? {};
  return origin === 'https://opencode.ai' && pathname.includes('/go');
}

/** `fetch`, with those two headers on requests to OpenCode Go. Every other request is left as it is. */
export function identifyToOpenCodeGo(fetch, fallback = randomUUID()) {
  return async function identified(input, init) {
    const target = typeof input === 'string' ? input : input instanceof URL ? input.href : input?.url;
    if (typeof target !== 'string' || !isOpenCodeGo(target)) return fetch(input, init);
    const headers = new Headers(init?.headers ?? (input instanceof Request ? input.headers : undefined));
    // A request outside a conversation (no thread) uses one ID for as long as the agent runs.
    if (!headers.has(SESSION_HEADER)) headers.set(SESSION_HEADER, headers.get('x-thread-id') || fallback);
    headers.set('user-agent', CLIENT_NAME);
    return fetch(input, { ...init, headers });
  };
}
