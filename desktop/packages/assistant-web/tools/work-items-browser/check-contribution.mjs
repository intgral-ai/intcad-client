import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function manualCopyOpensInAReview(page, push, language, words) {
  const pin = { reference: 'refs/heads/task/shape', tip: 'source' };
  const goal = { goal: 'shape', seen: pin.tip, title: 'Shape', requirements: [], tasks: [] };
  await push({ workItemsGoalPage: 'review-page', workItemsContributionPage: 'copy-page',
    workItemsInbox: { loaded: true, goals: [goal], requests: [] },
    workItems: { context: '1', items: [], detail: {
      id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title },
      editTarget: pin, locations: [pin], events: [],
    }} });
  const menu = page.locator('details').filter({ has: page.getByText(words.workItemsGoalManual, { exact: true }) });
  await menu.locator('summary').click();
  await menu.getByRole('button', { name: words.workItemsContributionStart, exact: true }).click();
  assert.equal(await page.locator('[data-work-items-review]').count(), 1,
    'manualCopyOpensInAReview: the copy form must open in the main-area review');
  assert.equal(await page.locator('[data-work-items-review]').getByRole('textbox').count(), 2);
});
