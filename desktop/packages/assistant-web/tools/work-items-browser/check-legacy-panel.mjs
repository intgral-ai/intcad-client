import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function legacyGoalKeepsItsReadOnlyExplanation(page, push, language, words) {
  const goal = { goal: 'older', title: 'Older bracket', legacy: true, readOnly: true, requirements: [], tasks: [] };
  await push({ workItemsGoalPage: 'review-page', workItemsCanComment: false,
    workItemsInbox: { loaded: true, goals: [goal], requests: [] },
    workItems: { context: '1', items: [], detail: {
      id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title, description: 'Earlier requirements' },
      locations: [], events: [],
    }} });
  const goalCard = page.locator('[data-work-items-item-card]');
  assert.match(await goalCard.innerText(), /Earlier requirements/);
  assert.equal(await goalCard.getByText(words.workItemsGoalManual, { exact: true }).count(), 0);
  assert.equal(await goalCard.getByRole('button', { name: words.workItemsAcceptReview, exact: true }).count(), 0);
});
