import assert from 'node:assert/strict';
import { fixture } from './work-items-browser/fixture.mjs';

await fixture(async function approvalDetailsAreCollapsedAndCopyable(page, push, language, strings) {
  const details = 'ui.screenshot: C:\\Users\\u\\Desktop\\shot.png';
  const title = language === 'zh' ? '允许智能体保存 shot.png 吗？' : 'Allow the agent to save shot.png?';
  const words = language === 'zh'
    ? { details: '详细信息', copy: '复制' }
    : { details: 'Details', copy: 'Copy' };
  const chat = {
    view: 'assistant', state: 'ready',
    items: [{ kind: 'approval', id: 7, title, details, allowAlways: true, answer: null }],
    pending: [], notes: [], attachments: [], loading: [], picked: { groups: [], omitted: null },
    selection: { groups: [], omitted: null }, agents: [], modes: [], models: [], missing: [], skills: [], commands: [],
    running: false, dfm: { display: 'off', selected: null }, permissions: 'ask', radius: 0,
    strings: { ...strings, ...words, turnLabel: 'Message {n}' },
  };
  await push(chat);
  const visible = await page.locator('body').innerText();
  assert.ok(visible.includes(title), `${language}: the visible sentence is the plain title: ${visible}`);
  assert.ok(!visible.includes('ui.screenshot') && !visible.includes('C:\\Users'),
    `${language}: the visible sentence has no method or path: ${visible}`);
  assert.equal(await page.locator('[data-approval-details]').count(), 0, `${language}: details start collapsed`);
  const toggle = page.getByRole('button', { name: words.details, exact: true });
  assert.equal(await toggle.count(), 1, `${language}: the card offers its technical details`);
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false');
  await toggle.click();
  assert.equal(await toggle.getAttribute('aria-expanded'), 'true');
  const region = page.locator('[data-approval-details]');
  assert.equal(await region.count(), 1, `${language}: the technical area opens`);
  assert.ok((await region.innerText()).includes(details), `${language}: the full method and path are shown there`);
  const copy = region.getByRole('button', { name: words.copy, exact: true });
  assert.equal(await copy.count(), 1, `${language}: the details can be copied`);
  await copy.click();
  const copied = await page.evaluate(() => window.messages.filter(message => message.type === 'copy').at(-1));
  assert.equal(copied?.text, details, `${language}: Copy sends the exact details`);
  await toggle.click();
  assert.equal(await page.locator('[data-approval-details]').count(), 0, `${language}: the details collapse again`);
});
