import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function newGoalHasNoKindPicker(page, push, language) {
  const zh = language === 'zh';
  await push({
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [] },
    workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }],
  });
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  assert.equal(await page.locator('#work-item-kind').count(), 0);
  const handoff = page.getByRole('button', { name: zh ? '交给助手' : 'Hand to the assistant', exact: true });
  assert.equal(await handoff.count(), 1, `newGoalHasNoKindPicker (${language}): the goal form hands off to the Assistant`);
  await page.locator('#work-item-title').fill('Improve the bracket');
  await page.locator('#work-item-goal-requirements').fill('Keep the mounting holes\nCheck the finish');
  await handoff.click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(sent.design, 'Box.sc');
  assert.deepEqual(sent.requirements, ['Keep the mounting holes', 'Check the finish']);
  console.log(`newGoalHasNoKindPicker (${language}): passed`);
});
