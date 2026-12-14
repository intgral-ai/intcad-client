// Run the shipped panel against simulated native IPC. Only the native host is mocked.
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { scanWorkItemsSurfaces } from './scan.mjs';

const { chromium } = createRequire(import.meta.url)(process.env.WORK_ITEMS_PLAYWRIGHT);
const dist = resolve(process.argv[2]);
const locales = resolve(dist, '../../../assets/locales');
const pending = resolve(locales, 'pending');
const catalogFiles = (await readdir(pending)).filter(file => /^work-items-.*\.json$/.test(file));
const catalogs = await Promise.all(catalogFiles.map(async file =>
  JSON.parse(await readFile(resolve(pending, file), 'utf8'))));

async function words(language) {
  const base = JSON.parse(await readFile(resolve(locales, `${language}.json`), 'utf8'));
  return Object.fromEntries(Object.entries(Object.assign(base, ...catalogs.map(catalog => catalog[language])))
    .filter(([key]) => key.startsWith('ui.'))
    .map(([key, value]) => [key.slice(3).replace(/_plain$/, '').replace(/_([a-z])/g, (_, letter) => letter.toUpperCase()), value]));
}

const server = createServer(async (request, response) => {
  try {
    const path = request.url === '/' ? 'index.html' : request.url.slice(1);
    const type = { html: 'text/html', js: 'text/javascript', css: 'text/css' }[path.split('.').pop()];
    response.setHeader('Content-Type', type ?? 'application/octet-stream');
    response.end(await readFile(resolve(dist, path)));
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise(done => server.listen(0, '127.0.0.1', done));

async function saveFailureOffersOneAction(browser, language) {
  const strings = await words(language);
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  try {
    await page.addInitScript(() => {
      window.messages = [];
      window.ipc = { postMessage: message => window.messages.push(JSON.parse(message)) };
    });
    await page.goto(`http://127.0.0.1:${server.address().port}`);
    await page.waitForFunction(() => !!window.__assistantHost);
    const scanBase = { view: 'tickets', project: true, dark: false, language, strings,
      workItemsCanComment: true, workItemsContext: '1', tickets: [], selected: null, record: [], error: null };
    const scanPush = async value => {
      await page.evaluate(([base, next]) => window.__assistantHost.state({ ...base, ...next }), [scanBase, value]);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    };
    await scanWorkItemsSurfaces(page, scanPush, language, strings);
    const details = "fatal: Unable to create '/tmp/project/.git/index.lock': File exists";
    const zh = language === 'zh';
    const state = {
      view: 'tickets', project: true, dark: false, language, strings,
      workItemsCanComment: true, workItemsContext: '1',
      workItems: { context: '1', items: [], detail: null, error: null },
      tickets: [], selected: null, record: [], error: null,
      workItemsUnrecorded: { paths: ['Box.sc'], manual: [], inspect: null },
      workItemsRecord: {
        status: 'notRecorded', fileOutcome: 'saved', path: 'Box.sc', retryable: true, identity: false,
        fileSummary: zh ? '文件已保存。' : 'Your file was saved.',
        versionSummary: zh ? '尚未记录为版本。' : 'No version was recorded.',
        reason: {
          situation: 'not_recorded', action: 'retry', details,
          summary: '',
          next: zh ? '请使用“重试”来记录。' : 'Use Retry to record it.',
        },
      },
    };
    await page.evaluate(value => window.__assistantHost.state(value), state);
    const notice = page.locator('[data-work-items-record]');
    const retry = notice.getByRole('button', { name: strings.workItemsRecordRetry, exact: true });
    await retry.waitFor();
    assert.equal(await page.getByRole('button', { name: strings.workItemsRecordNow, exact: true }).count(), 0,
      `saveFailureOffersOneAction (${language}): Retry is the only primary recording action`);
    assert.equal(await notice.getByText(zh ? '文件已保存。' : 'Your file was saved.', { exact: true }).count(), 1);
    assert.equal(await notice.getByText(zh ? '尚未记录为版本。' : 'No version was recorded.', { exact: true }).count(), 1);
    assert.ok(!(await page.locator('body').innerText()).includes('/tmp/project'));
    const changed = page.locator('[data-work-items-unrecorded]');
    const inspect = changed.getByRole('button', { name: strings.workItemsRecordInspectChanges ?? strings.workItemsRecordInspect, exact: true });
    assert.equal(await inspect.count(), 1, 'Retry leaves read-only inspection reachable');
    await inspect.click();
    assert.ok(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_record_inspect')));
    await changed.getByRole('button', { name: strings.workItemsTechnicalDetails, exact: true }).click();
    assert.equal(await changed.getByText('Box.sc', { exact: true }).count(), 1);
    const disclosure = notice.getByRole('button', { name: strings.workItemsTechnicalDetails, exact: true });
    assert.equal(await disclosure.getAttribute('aria-expanded'), 'false');
    await disclosure.press('Enter');
    await notice.getByText(details, { exact: true }).waitFor();
    await notice.getByRole('button', { name: strings.workItemsTechnicalCopy, exact: true }).press('Enter');
    await disclosure.press('Space');
    assert.equal(await notice.getByText(details, { exact: true }).count(), 0);
    await retry.press('Enter');
    const messages = await page.evaluate(() => window.messages);
    assert.ok(messages.some(message => message.type === 'copy' && message.text === details));
    assert.ok(messages.some(message => message.type === 'ticket_work_items_record_retry' && message.context === '1'));

    const uncertain = {
      situation: 'incomplete', action: 'recover', details,
      summary: zh ? '无法确认发生了哪些更改。' : "We couldn't verify what changed.",
      next: zh ? '请先使用“恢复”检查，再重试。' : 'Use Recover to check before trying again.',
    };
    state.workItemsRecord = { status: 'unverified', fileOutcome: 'saved', reason: uncertain,
      fileSummary: zh ? '文件已保存。' : 'Your file was saved.',
      versionSummary: strings.workItemsRecordVersionUnverified };
    await page.evaluate(value => window.__assistantHost.state(value), state);
    await notice.getByText(uncertain.summary, { exact: true }).waitFor();
    await notice.getByText(strings.workItemsRecordVersionUnverified, { exact: true }).waitFor();
    const recover = notice.getByRole('button', { name: strings.workItemsRecordInspect, exact: true });
    assert.equal(await retry.count(), 0);
    await recover.press('Enter');
    assert.ok(await page.evaluate(() => window.messages.some(message =>
      message.type === 'ticket_work_items_recovery_run' && message.context === '1')));
    await page.evaluate(value => window.__assistantHost.state(value), { ...state, workItemsCanComment: false });
    await recover.waitFor({ state: 'hidden' });
    const closeInspection = changed.getByRole('button', { name: strings.workItemsRecordCloseInspection, exact: true });
    assert.equal(await inspect.count() + await closeInspection.count(), 1, 'signed-out people can inspect');

    await page.evaluate(value => window.__assistantHost.state(value), {
      ...state, workItemsUnrecorded: null, workItemsRecord: {
        status: 'recorded', commit: 'abc', fileOutcome: 'saved',
        fileSummary: zh ? '文件已保存。' : 'Your file was saved.',
        versionSummary: zh ? '已在本地记录。' : 'Recorded locally.',
      },
    });
    await notice.getByText(zh ? '已在本地记录。' : 'Recorded locally.', { exact: true }).waitFor();
    assert.equal(await notice.getByText(zh ? '文件已保存。' : 'Your file was saved.', { exact: true }).count(), 1);

    const projectError = { ...uncertain, action: 'refresh', summary: 'Project failure' };
    const goalError = { ...uncertain, action: 'refresh', summary: 'Goal failure' };
    const id = '11111111-1111-1111-1111-111111111111';
    state.workItems = {
      ...state.workItems,
      error: projectError,
      detail: { id, locations: [{ reference: `refs/heads/task/${id}`, tip: 'private-version', error: null }], events: [], error: goalError, definition: { id, title: 'Example goal', kind: 'goal' } },
    };
    await page.evaluate(value => window.__assistantHost.state(value), { ...state, workItemsRecord: null, workItemsUnrecorded: null });
    await page.locator('[data-work-items-project-error]').getByText(projectError.summary, { exact: true }).waitFor();
    await page.locator('[data-work-items-item-card]').getByText(goalError.summary, { exact: true }).waitFor();
    assert.ok(!(await page.locator('body').innerText()).includes(id));
    assert.ok(!(await page.locator('body').innerText()).includes('private-version'));
    await page.locator('#work-item-comment').fill('Keep my draft');
    await page.evaluate(value => window.__assistantHost.state(value), {
      ...state, workItemsRecord: null, workItemsUnrecorded: null, workItems: { ...state.workItems, detail: null },
    });
    const draft = page.locator('[data-recovery-draft]');
    await draft.waitFor();
    assert.equal(await draft.inputValue(), 'Keep my draft');
    assert.ok(!(await page.locator('body').innerText()).includes(id), 'orphan draft identifiers stay in details');
    console.log(`saveFailureOffersOneAction (${language}): passed`);
  } finally {
    await page.close();
  }
}

try {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  try {
    const results = await Promise.allSettled(['en', 'zh'].map(language => saveFailureOffersOneAction(browser, language)));
    const failures = results.flatMap(result => result.status === 'rejected' ? [result.reason] : []);
    for (const failure of failures) console.error(failure);
    if (failures.length > 0) process.exitCode = 1;
  } finally {
    await browser.close();
  }
} finally {
  server.close();
}
