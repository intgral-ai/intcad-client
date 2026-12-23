import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

const workItems = { context: '1', error: null, items: [], detail: null };
const inbox = { loaded: true, generation: 2, goals: [], requests: [] };

/** The built-in agent's Assistant state with one connected plan, so only the signal opens Connections. */
function assistant(strings, extra = {}) {
  const connect = {
    plans: [{ id: 'openai', name: 'OpenAI', state: 'in', account: 'me@example.invalid', prefix: 'openai' }],
    keys: [], custom: [], login: null, problem: null, error: null, keySaves: 0, dates: {}, connected: true,
  };
  return {
    view: 'assistant', state: 'ready', items: [], waiting: 0, stopped: false, pending: [],
    attachments: [], loading: [], picked: { groups: [], omitted: null }, dragging: false,
    attachView: false, attachSelection: false, images: false, selected: 0,
    selection: { groups: [], omitted: null }, radius: 0, permissions: 'ask', skill: '', skills: [],
    turn: null, agents: [{ id: 'mastra', name: 'Mastra', detail: '', hint: null }], agent: 'mastra',
    detecting: false, running: true, modes: [], mode: '', models: [], model: '', customModels: false,
    config: null, configPending: false, commands: [], notes: [], auth: null, missing: [],
    confirmNew: false, left: false, dark: false, dfm: { display: 'off', selected: null },
    strings, connect, openConnections: 0, ...extra,
  };
}

await fixture(async function noModelNoticeOffersOneConnectionsButton(page, push, _language, words) {
  await push({ workItems, workItemsInbox: inbox });
  await push({
    workItems, workItemsInbox: inbox,
    workItemsHandoffNotice: words.workItemsHandoffNoModel,
    workItemsHandoffAction: 'open_connections',
  });
  const notice = page.locator('[role="status"]').filter({ hasText: words.workItemsHandoffNoModel });
  assert.equal(await notice.count(), 1, 'noModelNoticeOffersOneConnectionsButton: the no-model sentence is shown once');
  const paragraph = notice.locator('p');
  assert.equal((await paragraph.innerText()).trim(), words.workItemsHandoffNoModel,
    'noModelNoticeOffersOneConnectionsButton: the sentence reads in plain words');
  const button = page.getByRole('button', { name: words.workItemsHandoffOpenConnections, exact: true });
  assert.equal(await button.count(), 1, 'noModelNoticeOffersOneConnectionsButton: one Open Connections button');
  assert.equal(await button.getAttribute('data-variant'), 'primary',
    'noModelNoticeOffersOneConnectionsButton: the button is the one primary action');
  await button.click();
  const sent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_open_connections'));
  assert.equal(sent.length, 1, 'noModelNoticeOffersOneConnectionsButton: the press asks the host to open Connections');
  assert.equal(sent[0].type, 'ticket_work_items_open_connections',
    'noModelNoticeOffersOneConnectionsButton: the message names the Connections action');

  // Every other refusal keeps today's sentence and offers no button.
  const generic = page.locator('[role="status"]').filter({ hasText: words.workItemsHandoffConversation });
  await push({ workItems, workItemsInbox: inbox, workItemsHandoffNotice: words.workItemsHandoffConversation });
  assert.equal(await generic.count(), 1, 'noModelNoticeOffersOneConnectionsButton: the generic sentence is shown');
  assert.equal((await generic.locator('p').innerText()).trim(), words.workItemsHandoffConversation,
    'noModelNoticeOffersOneConnectionsButton: the generic sentence is unchanged');
  assert.equal(await notice.count(), 0, 'noModelNoticeOffersOneConnectionsButton: the no-model notice is gone');
  assert.equal(await generic.locator('button').count(), 0,
    'noModelNoticeOffersOneConnectionsButton: a generic refusal offers no button');
  assert.equal(await page.getByRole('button', { name: words.workItemsHandoffOpenConnections, exact: true }).count(), 0,
    'noModelNoticeOffersOneConnectionsButton: a generic refusal offers no Connections button');
});

await fixture(async function openConnectionsSignalOpensTheSidePanel(page, push, _language, words) {
  const heading = page.getByRole('heading', { name: words.connTitle, exact: true });
  await push(assistant(words));
  assert.equal(await heading.count(), 0, 'openConnectionsSignalOpensTheSidePanel: no Connections view before the signal');
  await push(assistant(words, { openConnections: 1 }));
  assert.equal(await heading.count(), 1, 'openConnectionsSignalOpensTheSidePanel: the signal opens Connections');
  await page.getByRole('button', { name: words.connBack, exact: true }).click();
  assert.equal(await heading.count(), 0, 'openConnectionsSignalOpensTheSidePanel: Back returns to the conversation');
  await push(assistant(words, { openConnections: 1 }));
  assert.equal(await heading.count(), 0, 'openConnectionsSignalOpensTheSidePanel: the same signal does not reopen it');
  await push(assistant(words, { openConnections: 2 }));
  assert.equal(await heading.count(), 1, 'openConnectionsSignalOpensTheSidePanel: a newer signal opens it again');
});

await fixture(async function openConnectionsSignalOpensTheBottomCentreSheet(page, push, _language, words) {
  const heading = page.getByRole('heading', { name: words.connTitle, exact: true });
  await push(assistant(words, { centre: 500 }));
  assert.equal(await heading.isVisible().catch(() => false), false,
    'openConnectionsSignalOpensTheBottomCentreSheet: the sheet is closed before the signal');
  await push(assistant(words, { centre: 500, openConnections: 1 }));
  assert.equal(await heading.isVisible(), true,
    'openConnectionsSignalOpensTheBottomCentreSheet: the signal opens Connections in the bottom-centre sheet');
});
