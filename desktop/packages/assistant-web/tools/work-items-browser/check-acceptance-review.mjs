import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function reviewShowsTheRequirementAndDestination(page, push, language, words) {
  const pin = { reference: 'refs/heads/task/goal', tip: 'source' };
  const goal = { goal: 'goal', seen: pin.tip, title: 'Finish bracket', target: { name: 'hidden', tip: 'destination' },
    designName: 'Source bracket', requirements: [], tasks: [], outcome: { kind: 'closed' } };
  const workItems = { context: '1', items: [], detail: {
    id: 'goal', definition: { id: 'goal', kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [],
    deliveryTargets: [{ reference: 'refs/heads/hidden', tip: 'destination' }],
  }};
  const state = { workItems, workItemsGoalPage: 'page', workItemsInbox: { loaded: true, goals: [goal], requests: [] } };
  await push(state);
  assert.equal(await page.locator('#work-item-delivery-target').count(), 0,
    'a goal must not offer formal delivery from a comparison');
  await page.getByRole('button', { name: words.workItemsAcceptReview, exact: true }).first().click();
  const request = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_goal_accept_review'));
  await push({ ...state, workItemsGoal: { ...request, operation: 'accept_review', status: 'acceptance_ready', review: {
    id: 'review', item: 'goal', tip: pin.tip, title: goal.title, canAccept: true, designName: 'Source bracket',
    destination: { designName: 'Release bracket', main: false, updatedAt: '2026-12-13T00:00:00Z', updatedBy: 'Bea' },
    rows: [{ id: 'manual', title: 'Finish', manual: true, description: 'Check the whole mounting face.', sourceQuote: 'No visible weld marks.' }],
  }}});
  const shell = page.locator('[data-work-items-review]');
  assert.match(await shell.innerText(), /Check the whole mounting face/);
  assert.match(await shell.innerText(), /No visible weld marks/);
  assert.match(await shell.innerText(), /Release bracket/);
  assert.doesNotMatch(await shell.innerText(), /Source bracket|refs\/heads/);
  assert.equal(await shell.getByRole('button', { name: words.workItemsAcceptDeliver }).isDisabled(), true);
});

await fixture(async function boundAssistantConflictAsksOnlyTheContinuation(page, push, _language, words) {
  const goal = { goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', session: 7, assistantAvailable: true,
    requirements: [], tasks: [], outcome: { kind: 'closed' }, target: { name: 'private-destination', tip: 'target-tip' } };
  const pin = { reference: 'refs/heads/task/bracket', tip: goal.seen };
  const workItems = { context: '1', items: [], detail: { id: goal.goal, definition: { kind: 'goal', title: goal.title },
    locations: [pin], editTarget: pin, events: [] } };
  const inbox = { loaded: true, generation: 9, goals: [goal], requests: [] };
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page' });
  const entry = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await entry.count(), 1, 'boundAssistantConflictAsksOnlyTheContinuation: a ready goal has one delivery review entry');
  await entry.click();
  const sent = await page.evaluate(() => window.messages.filter(message =>
    message.type === 'ticket_work_items_goal_accept_review').at(-1));
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page',
    workItemsGoal: { ...sent, status: 'failed', error: { refusal: 'choose_each_file', situation: 'foreign_changes' } } });
  const ask = page.getByRole('button', { name: words.workItemsAcceptAskAssistant, exact: true });
  assert.equal(await ask.count(), 1, 'boundAssistantConflictAsksOnlyTheContinuation: a bound assistant offers the continuation');
  await ask.click();
  const posted = await page.evaluate(() => window.messages.map(message => message.type));
  assert.equal(posted.filter(type => type === 'ticket_work_items_continue_goal').length, 1,
    'boundAssistantConflictAsksOnlyTheContinuation: the conflict action starts one continuation');
  assert.equal(posted.includes('ticket_work_items_resume_goal'), false,
    'boundAssistantConflictAsksOnlyTheContinuation: the conflict action must not also take the older route');
});
