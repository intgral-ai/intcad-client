import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function editingCopyReturnsToMain(page, push, language) {
  const zh = language === 'zh';
  await push({
    workItems: {
      context: '1', detail: null, error: null, items: [],
      checkout: { kind: 'contribution', branch: 'refs/heads/work/private-ticket/secret', item: 'private-ticket', root: '/private/example', label: 'Alice' },
    },
    workItemsInbox: { loaded: true, requests: [], goals: [{
      goal: 'goal', title: 'Make the bracket', requirements: [], tasks: [],
      editingHere: true, session: null, satisfied: false,
    }] },
    workItemsCanReturnToMain: true,
  });
  const banner = page.locator('[data-goal-copy]');
  const back = banner.getByRole('button', { name: zh ? '回到主设计' : 'Return to main design' });
  assert.equal(await back.count(), 1, `editingCopyReturnsToMain (${language}): an editing copy can return to the main design`);
  assert.equal(await page.getByText(zh ? '你在这里' : 'You are here', { exact: true }).count(), 1);
  assert.ok(!(await page.locator('body').innerText()).includes('/private/example'));
  assert.ok(!(await page.locator('body').innerText()).includes('refs/heads'));
  await back.press('Enter');
  assert.ok(await page.evaluate(() => window.messages.some(message =>
    message.type === 'ticket_work_items_return_to_main' && message.context === '1' && !message.path)));
  console.log(`editingCopyReturnsToMain (${language}): passed`);
});
