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
  const missing = progress('missing-destination', 'Choose a destination', { seen: 'old', targetChoices: [{ name: 'main' }] });
  const fetched = { id: 'fetched', title: 'Goal from another copy', kind: 'goal', locations: [{ reference: 'refs/remotes/origin/task/fetched' }] };
  const goals = [legacy, stopped, done, waiting, working, undone, missing];
  const workItems = { context: '1', items: goals.map(goal => ({
    id: goal.goal, title: goal.title, kind: 'goal', locations: [],
  })).concat(fetched), detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'head' } };
  const inbox = { generation: 2, loaded: true, goals, requests: [
    { goal: waiting.goal, item: 'req', kind: 'confirm', title: 'Review dimensions' },
    { goal: missing.goal, item: missing.goal, seen: 'old', kind: 'setTarget', title: missing.title },
  ] };
  await push({ workItems, workItemsInbox: inbox });
  const cards = page.locator('[data-goal-card]');
  assert.equal(await cards.first().getByText(waiting.title, { exact: true }).count(), 1,
    `goalHomeAndFlow (${language}): a pending goal leads the home`);
  const card = goal => cards.filter({ hasText: goal.title });
  const action = (goal, name) => card(goal).getByRole('button', { name, exact: true });
  assert.equal(await action(legacy, zh ? '新目标' : 'New goal').count(), 1);
  const progressAction = zh ? '查看进度' : 'View progress';
  assert.equal(await action(stopped, progressAction).count(), 1, 'goalHomeAndFlow: stopped goals offer progress while dispatch is off');
  assert.equal(await action(undone, progressAction).count(), 1);
  assert.equal(await card(fetched).count(), 1, 'goalHomeAndFlow: fetched-only goal stays visible');
  assert.equal(await card(fetched).getByText(zh ? '此副本中还没有这个目标。' : 'This goal is not yet in this copy.').count(), 1);
  assert.equal(await action(done, zh ? '查看结果' : 'View result').isVisible(), false);
  await page.getByText(zh ? '已完成' : 'Completed', { exact: true }).click();
  assert.equal(await action(done, zh ? '查看结果' : 'View result').count(), 1);
  const finishedTitle = card(done).getByRole('button', { name: done.title });
  await finishedTitle.focus();
  const scan = { ...inbox, loaded: false, refreshing: true, goals: goals.map(goal => ({
    ...goal, outcome: null, unknown: true,
    scanLayout: { outcome: goal.outcome?.kind, allTasksIntegrated: goal.tasks.every(task => task.integrated) },
  })) };
  await push({ workItems, workItemsInbox: scan });
  assert.ok(await finishedTitle.isVisible(), 'goalHomeAndFlow: routine scans keep Completed open');
  assert.equal(await finishedTitle.evaluate(button => button === document.activeElement), true);
  await push({ workItems, workItemsInbox: inbox });
  const destination = zh ? '选择交付去向' : 'Choose where to deliver';
  await action(missing, destination).click();
  await push({ workItems: { ...workItems, detail: { id: missing.goal, definition: { title: missing.title, kind: 'goal' }, locations: [], events: [] } }, workItemsInbox: inbox });
  await page.getByLabel(destination, { exact: true }).selectOption('main');
  await page.getByRole('button', { name: destination, exact: true }).click();
  assert.ok(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_set_destination' && message.name === 'main' && message.generation === 2)));
  await push({ workItems, workItemsInbox: inbox });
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
  const reviewGoal = { ...working, outcome: { kind: 'closed' } };
  const reviewInbox = { ...inbox, goals: [reviewGoal] };
  const reviewView = { ...workItems, detail: { id: reviewGoal.goal, definition: { title: reviewGoal.title, kind: 'goal' },
    locations: [{ reference: `refs/heads/task/${reviewGoal.goal}`, tip: 'goal-tip' }], events: [] } };
  await push({ workItems: reviewView, workItemsInbox: reviewInbox, workItemsGoalPage: 'review-page' });
  await page.getByRole('button', { name: zh ? '检查目标' : 'Review goal', exact: true }).click();
  const closeReview = page.getByRole('button', { name: zh ? '关闭目标检查' : 'Close goal review', exact: true });
  await closeReview.focus();
  await push({ workItems: reviewView, workItemsGoalPage: 'review-page',
    workItemsInbox: { ...reviewInbox, loaded: false, refreshing: true, goals: [{ ...reviewGoal, outcome: null, unknown: true, scanLayout: { outcome: 'closed', allTasksIntegrated: false } }] } });
  assert.equal(await closeReview.count(), 1, 'goalHomeAndFlow: routine scans never remount an open review');
  assert.equal(await closeReview.evaluate(button => button === document.activeElement), true);
  await closeReview.click();
  await push({ workItems, workItemsInbox: inbox });
  await action(legacy, zh ? '新目标' : 'New goal').click();
  assert.equal(await page.locator('#work-item-kind').count(), 0);
  assert.equal(await page.locator('#work-item-title').inputValue(), legacy.title);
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

const reviewFollowup = await Promise.allSettled([
  fixture(async function readFailureKeepsGoalDraftReadOnly(page, push, language) {
    const zh = language === 'zh';
    const goal = { goal: 'goal', title: 'Editable goal', requirements: [], tasks: [] };
    const pin = { reference: 'refs/heads/task/goal', tip: 'shown' };
    const workItems = { context: '1', items: [{ id: 'goal', kind: 'goal', locations: [pin] }], error: null,
      detail: { id: 'goal', definition: { id: 'goal', kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [] } };
    await push({ workItems, workItemsInbox: { loaded: true, goals: [goal], requests: [] } });
    await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
    await page.getByRole('button', { name: zh ? '编辑定义' : 'Edit definition', exact: true }).click();
    const title = page.locator('#work-item-title');
    await title.fill('Keep this draft');
    const save = page.locator('form').filter({ has: title }).locator('button[type=submit]');
    assert.equal(await save.isEnabled(), true);
    const readNotice = zh ? '未能读取全部内容。显示的进度可能不完整。' : 'Could not read everything. The progress shown may be incomplete.';
    await push({ workItems, workItemsInbox: { loaded: true, readNotice, goals: [{ ...goal, unknown: true, readOnly: true }], requests: [] } });
    assert.equal(await save.isDisabled(), true, 'readFailureKeepsGoalDraftReadOnly: an unreadable goal cannot submit an open editor');
    assert.equal(await title.inputValue(), 'Keep this draft');
    assert.equal(await page.locator('form').filter({ has: title }).getByText(readNotice, { exact: true }).count(), 1);
  }),
  fixture(async function missingDestinationWithoutChoices(page, push, language) {
    const zh = language === 'zh';
    const goal = { goal: 'goal', title: 'Goal without a destination', requirements: [], tasks: [], targetChoices: [] };
    const workItems = { context: '1', items: [{ id: 'goal', kind: 'goal', locations: [] }], error: null, detail: null };
    const workItemsInbox = { loaded: true, goals: [goal], requests: [{ kind: 'setTarget', goal: 'goal', item: 'goal', answerable: false }] };
    await push({ workItems, workItemsInbox });
    const card = page.locator('[data-goal-card]');
    assert.equal(await card.getByRole('button', { name: zh ? '选择交付去向' : 'Choose where to deliver' }).count(), 0,
      'missingDestinationWithoutChoices: no picker action when no destination exists');
    const words = zh ? '当前没有可选的交付去向，请打开项目的主设计后再查看。'
      : 'No delivery destination is available; open the project’s main design and check again.';
    assert.equal(await card.getByText(words, { exact: true }).count(), 1);
    await push({ workItems: { ...workItems, detail: { id: 'goal', definition: { kind: 'goal', title: goal.title },
      locations: [], events: [] } }, workItemsInbox });
    assert.equal(await page.locator('#work-item-missing-destination').count(), 0);
  }),
]);
for (const result of reviewFollowup) if (result.status === 'rejected') console.error(result.reason);
assert.ok(reviewFollowup.every(result => result.status === 'fulfilled'));
