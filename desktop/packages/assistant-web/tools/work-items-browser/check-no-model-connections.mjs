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

await fixture(async function centredComposerFitsTheHost(page, push, language, words) {
  // Simulate the enlarged default text size separately from native window zoom.
  const session = await page.context().newCDPSession(page);
  await session.send('Page.setFontSizes', { fontSizes: { standard: 24 } });
  const strings = { ...words, title: words.assistant, messageBox: words.webMessage, add: words.addTip };
  for (const width of [520, 436, 320, 280]) {
    await page.setViewportSize({ width, height: 280 });
    await push(assistant(strings, { centre: 280, dark: width === 320 }));
    await page.evaluate(async () => {
      await document.fonts.ready;
      await Promise.allSettled(document.getAnimations().filter(a => a.effect.getTiming().iterations !== Infinity).map(a => a.finished));
    });
    await page.waitForFunction(() => window.messages.some(m => m.type === 'size'));
    const issues = await page.evaluate(() => {
      const failures = [];
      const root = getComputedStyle(document.documentElement);
      if (root.fontSize !== '16px') failures.push('double zoom');
      if (![...document.fonts].some(f => f.family.includes('Intcad Plex') && f.status === 'loaded')) failures.push('missing shell font');
      const input = document.querySelector('[data-slot="composer-input"]');
      const actions = [...document.querySelectorAll('[data-slot="composer-actions"] button')]
        .filter(b => b.getClientRects().length && getComputedStyle(b).visibility !== 'hidden');
      if (!input || !actions.length) return [...failures, 'composer missing'];
      const height = window.messages.filter(m => m.type === 'size').at(-1).height;
      const title = document.querySelector('[data-centre-line] strong');
      if (!title?.innerText) return [...failures, 'missing Assistant title'];
      for (const el of [title, input, ...actions]) {
        const { left, right, top, bottom } = el.getBoundingClientRect();
        if (left < -1 || right > innerWidth + 1 || top < innerHeight - height - 1 || bottom > innerHeight + 1) {
          failures.push(`clipped ${el.dataset.slot ?? el.textContent} ${left},${top},${right},${bottom} in ${innerWidth}×${height}`);
        }
      }
      for (const [i, button] of actions.entries()) {
        const a = button.getBoundingClientRect();
        for (const other of actions.slice(i + 1)) {
          const b = other.getBoundingClientRect();
          if (Math.min(a.right, b.right) > Math.max(a.left, b.left) + 1 &&
              Math.min(a.bottom, b.bottom) > Math.max(a.top, b.top) + 1)
            failures.push(`overlap: ${button.textContent} / ${other.textContent}`);
        }
      }
      return failures;
    });
    assert.deepEqual(issues, [], `${language} ${width}: ${issues.join(', ')}`);
  }
  const input = page.locator('[data-slot="composer-input"]');
  await input.fill('Keep this draft');
  await page.getByRole('button', { name: words.expand, exact: true }).click({ timeout: 3000 });
  await page.getByRole('button', { name: words.collapse, exact: true }).click({ timeout: 3000 });
  assert.equal(await input.inputValue(), 'Keep this draft');
  const disconnected = assistant(strings, { centre: 280 });
  disconnected.connect.connected = false;
  disconnected.connect.plans[0].state = 'out';
  await push(disconnected);
  const line = page.locator('[data-centre-line]');
  assert.equal(await line.getByText(strings.connButtonNone, { exact: true }).count(), 1);
  assert.equal(await line.getByRole('button', { name: words.connTitle, exact: true }).count(), 1);
  await session.send('Page.setFontSizes', { fontSizes: { standard: 16 } });
  await page.setViewportSize({ width: 1024, height: 720 });
});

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
