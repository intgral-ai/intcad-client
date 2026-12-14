import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

// Usage: node check-definition-pending.mjs <dist> <browser-fixture-folder>
const dist = resolve(process.argv[2]);
const { chromium } = createRequire(resolve(process.argv[3], 'package.json'))('playwright');
const strings = {
  workItemsTitle: 'Work Items', workItemsNew: 'New item', workItemsEdit: 'Edit item',
  workItemsCreate: 'Create', workItemsSave: 'Save', workItemsCancel: 'Cancel',
  workItemsDefRetainedDraft: 'Retained draft',
  workItemsDefMissingReceipt: 'The app could not check the result.',
};
const types = { html: 'text/html', js: 'text/javascript', css: 'text/css' };
const server = createServer(async (request, response) => {
  const file = request.url === '/' ? 'index.html' : request.url.slice(1);
  if (!/^[\w.-]+$/.test(file) || !types[file.split('.').at(-1)]) {
    response.writeHead(404).end();
    return;
  }
  try {
    const contents = await readFile(resolve(dist, file));
    response.setHeader('Content-Type', types[file.split('.').at(-1)]);
    response.end(contents);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  for (const operation of ['create', 'edit']) {
    const page = await browser.newPage();
    await page.clock.install();
    page.setDefaultTimeout(3000);
    await page.addInitScript(() => {
      window.messages = [];
      window.ipc = { postMessage: text => window.messages.push(JSON.parse(text)) };
    });
    await page.goto(`http://127.0.0.1:${server.address().port}`);
    await page.waitForFunction(() => !!window.__assistantHost);
    const tip = 'a'.repeat(40);
    const target = { reference: 'refs/heads/task/t1', tip };
    const workItems = {
      context: '5', items: [], readVersion: 1,
      createBase: { reference: 'refs/heads/main', tip },
      detail: operation === 'edit' ? {
        id: 't1', definition: { id: 't1', title: 'Original', kind: 'ticket', links: [] },
        editTarget: target, locations: [target], events: [], deliveryTargets: [], contributions: [],
      } : null,
    };
    const push = (snapshot, extra = {}) => page.evaluate(state => window.__assistantHost.state(state), {
      view: 'tickets', project: true, language: 'en', strings, tickets: [], selected: null,
      record: [], error: null, workItemsCanComment: true, ticketActivation: '9',
      workItemsRoot: '/project', workItemsContext: '5', workItems: snapshot, ...extra,
    });
    const button = name => page.getByRole('button', { name, exact: true });
    const back = button(strings.workItemsTitle);
    await push(workItems);
    await button(operation === 'edit' ? strings.workItemsEdit : strings.workItemsNew).click();
    await back.waitFor();
    const title = page.locator('#work-item-title');
    await title.fill('Retained definition');
    const submit = page.locator('form').filter({ has: title }).locator('button[type="submit"]');
    const sent = () => page.evaluate(kind => window.messages.filter(message => message.type === kind),
      `ticket_work_items_${operation}`);
    await submit.click();
    const [pending] = await sent();
    assert.ok(pending?.request);
    assert.equal(await back.count(), 1, `${operation} must have Back while its receipt is outstanding`);
    await back.click();
    const list = { ...workItems, detail: null };
    if (operation === 'edit') await push(list);
    await title.waitFor({ state: 'hidden' });
    assert.equal(await button(strings.workItemsNew).count(), 0, 'a second definition could be created from the list');

    // A partial reread does not advance the counter, even if it arrives while the form is hidden.
    await push(list, { dark: true });
    if (operation === 'create') await page.clock.runFor(10_001);
    await button(strings.workItemsDefRetainedDraft).click();
    if (operation === 'edit') await push(workItems);
    await title.waitFor();
    if (operation === 'create') {
      await page.getByText(strings.workItemsDefMissingReceipt, { exact: true }).waitFor();
    }
    assert.equal(await submit.isDisabled(), true);
    assert.equal(await title.inputValue(), 'Retained definition');
    const refused = {
      operation, status: 'refused', identity: false,
      error: { situation: 'unknown', summary: 'Could not record.', next: '', action: 'none', details: '' },
    };
    await push({ ...workItems, definitionReceipt: { ...refused, request: 'other-request' } });
    assert.equal(await submit.isDisabled(), true, 'an unrelated receipt unlocked Submit');
    assert.equal((await sent()).length, 1, 'a second write escaped while the first was outstanding');
    await push({ ...workItems, definitionReceipt: { ...refused, request: pending.request } });
    await back.waitFor();
    assert.equal(await submit.isEnabled(), true, 'the original request no longer matches after the reread');
    assert.equal(await title.inputValue(), 'Retained definition');
    await back.click();
    await title.waitFor({ state: 'detached' });
    await page.close();
    console.log(`PASS pending ${operation}: can leave and resume; only the matching receipt unlocked Submit`);
  }
} finally {
  await browser?.close();
  server.close();
}
