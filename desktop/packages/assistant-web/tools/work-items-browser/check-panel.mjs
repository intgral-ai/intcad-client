import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function goalHomeAndFlow(page, push, language) {
  const zh = language === 'zh';
  const progress = (goal, title, extra = {}) => ({
    goal, title, description: '', requirements: [], tasks: [], session: null, satisfied: true,
    assistantClosureReady: false, ...extra,
  });
  const legacy = progress('old-internal-id', 'Earlier goal', { legacy: true });
  const stopped = progress('stopped-internal-id', 'Stopped goal');
  const done = progress('delivered-internal-id', 'Finished goal', { outcome: { kind: 'delivered', actor: 'Alice', at: '2026-12-13T00:00:00Z' } });
  const waiting = progress('waiting-internal-id', 'Waiting goal', {
    requirements: [{ item: 'req', title: 'Review dimensions', verdict: 'pending', confirmed: false }],
  });
  const working = progress('working-internal-id', 'Working goal', {
    session: 10, currentTicket: 'ticket', tasks: [{ item: 'ticket', title: 'Make the bracket', integrated: false }],
    requirements: [{ item: 'confirmed', title: 'Keep it light', verdict: 'pass', confirmed: true }],
  });
  const undone = progress('undone-internal-id', 'Undone goal', { outcome: { kind: 'undone' } });
  const goals = [legacy, stopped, done, waiting, working, undone];
  const workItems = { context: '1', items: goals.map(goal => ({
    id: goal.goal, title: goal.title, kind: 'goal', locations: [],
  })), detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'head' } };
  const inbox = { loaded: true, goals, requests: [{ goal: waiting.goal, item: 'req', kind: 'confirm', title: 'Review dimensions' }] };
  await push({ workItems, workItemsInbox: inbox });
  const cards = page.locator('[data-goal-card]');
  assert.equal(await cards.first().getByText(waiting.title, { exact: true }).count(), 1,
    `goalHomeAndFlow (${language}): a pending goal leads the home`);
  const card = goal => cards.filter({ hasText: goal.title });
  const action = (goal, name) => card(goal).getByRole('button', { name, exact: true });
  assert.equal(await action(legacy, zh ? '新目标' : 'New goal').count(), 1);
  assert.equal(await action(stopped, zh ? '让助手继续' : 'Let the assistant continue').count(), 1);
  assert.equal(await action(undone, zh ? '让助手继续' : 'Let the assistant continue').count(), 1);
  assert.equal(await action(done, zh ? '查看结果' : 'View result').isVisible(), false);
  await page.getByText(zh ? '已完成' : 'Completed', { exact: true }).click();
  assert.equal(await action(done, zh ? '查看结果' : 'View result').count(), 1);
  assert.equal(await card(working).getByText('Make the bracket', { exact: true }).count(), 1);
  assert.match(await card(working).innerText(), /1\s*\/\s*1/);
  assert.equal(await cards.filter({ hasText: waiting.title }).count(), 1);
  await action(waiting, zh ? '去确认' : 'Confirm requirements').click();
  assert.ok(await page.evaluate(id => window.messages.some(message => message.type === 'ticket_work_items_open' && message.id === id), waiting.goal));
  await push({
    workItems: { ...workItems, detail: { id: waiting.goal, definition: { title: waiting.title, kind: 'goal' }, locations: [], events: [] } },
    workItemsInbox: inbox,
  });
  const flow = page.locator('[data-goal-flow]');
  assert.deepEqual(await flow.locator('[data-goal-step]').evaluateAll(nodes => nodes.map(node => node.dataset.goalStep)),
    ['requirements', 'tasks', 'checks', 'delivery']);
  assert.ok(!(await page.locator('body').innerText()).includes('waiting-internal-id'));
  await push({ workItems, workItemsInbox: inbox });
  await action(legacy, zh ? '新目标' : 'New goal').click();
  assert.equal(await page.locator('#work-item-kind').count(), 0);
  assert.ok((await page.locator('input').evaluateAll(inputs => inputs.map(input => input.value))).includes(legacy.title));
  await page.getByRole('button', { name: zh ? '工作项' : 'Work Items', exact: true }).click();
  await push({ workItems, workItemsCanComment: false, workItemsInbox: inbox });
  assert.equal(await card(legacy).getByRole('button', { name: zh ? '新目标' : 'New goal' }).count(), 0);
  await push({ workItems: { ...workItems, items: [] }, workItemsInbox: { ...inbox, goals: [], requests: [] } });
  assert.equal(await page.getByText(zh ? '还没有目标。' : 'No goals yet.', { exact: true }).count(), 1);
  await push({ project: false, workItems: null });
  const setup = page.getByRole('button', { name: zh ? '为这个设计建立项目' : 'Create a project for this design' });
  await setup.click();
  assert.ok(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_create_project')));
  console.log(`goalHomeAndFlow (${language}): passed`);
});
