import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

/** The built-in agent's page state, of which the connections page uses the bar and `connect`. */
function assistant(connect, strings) {
  return {
    view: 'assistant', state: 'ready', items: [], waiting: 0, stopped: false, pending: [],
    attachments: [], loading: [], picked: { groups: [], omitted: null }, dragging: false,
    attachView: false, attachSelection: false, images: false, selected: 0,
    selection: { groups: [], omitted: null }, radius: 0, permissions: 'ask', skill: '', skills: [],
    turn: null, agents: [], agent: null, detecting: false, running: true, modes: [], mode: '',
    models: [], model: '', customModels: false, config: null, configPending: false, commands: [],
    notes: [], auth: null, missing: [], confirmNew: false, left: false, dark: false,
    dfm: { display: 'off', selected: null }, strings, connect,
  };
}

const signedOutOnly = {
  plans: [{ id: 'openai', name: 'OpenAI', state: 'out', account: null, prefix: 'openai' }],
  keys: [], custom: [], login: null, problem: null, error: null, keySaves: 0, dates: {}, connected: false,
};

await fixture(async function refusalStandsAtAdd(page, push, language, strings) {
  // The Assistant's panel on Windows is short: the form's head is scrolled away while Add is on screen.
  const height = 320;
  await page.setViewportSize({ width: 600, height });
  await push(assistant(signedOutOnly, strings));
  await page.getByRole('button', { name: strings.connCustomAdd, exact: true }).click();
  const add = page.getByRole('button', { name: strings.connAdd, exact: true });
  const cancel = page.getByRole('button', { name: strings.cancel, exact: true });
  // Name is left empty, and Add is pressed where a person sees it.
  await add.scrollIntoViewIfNeeded();
  await add.click();
  const refusal = page.getByRole('alert');
  assert.equal(await refusal.count(), 1, `refusalStandsAtAdd (${language}): the refusal is said once`);
  assert.equal((await refusal.innerText()).trim(), strings.connCustomNeedBoth,
    `refusalStandsAtAdd (${language}): the refusal names what is missing`);
  const [message, addBox, cancelBox] = [await refusal.boundingBox(), await add.boundingBox(), await cancel.boundingBox()];
  assert.ok(message && addBox && cancelBox, `refusalStandsAtAdd (${language}): the refusal and the buttons are laid out`);
  console.log(`refusalStandsAtAdd (${language}): refusal y=${message.y}..${message.y + message.height}, ` +
    `Add y=${addBox.y}..${addBox.y + addBox.height}, Cancel y=${cancelBox.y}..${cancelBox.y + cancelBox.height}, ` +
    `viewport height=${height}`);
  assert.ok(message.y >= 0 && message.y + message.height <= height,
    `refusalStandsAtAdd (${language}): the refusal is in view beside Add, not above the scrolled form`);
  const row = { top: Math.min(addBox.y, cancelBox.y), bottom: Math.max(addBox.y + addBox.height, cancelBox.y + cancelBox.height) };
  const [messageMiddle, rowMiddle] = [message.y + message.height / 2, (row.top + row.bottom) / 2];
  assert.ok(Math.abs(messageMiddle - rowMiddle) < 60,
    `refusalStandsAtAdd (${language}): the refusal stands next to the Add/Cancel row, ` +
    `${Math.round(Math.abs(messageMiddle - rowMiddle))}px from its middle`);
  console.log(`refusalStandsAtAdd (${language}): passed`);
});
