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
  assert.equal(await page.getByText(words.workItemsDeliveryOpen, { exact: true }).count(), 0,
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
