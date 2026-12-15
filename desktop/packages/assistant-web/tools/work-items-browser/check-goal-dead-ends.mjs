import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function handOffThatNeverStartedOffersTheAssistant(page, push, _language, words) {
  const goal = {
    goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', description: '',
    designName: 'Bracket', designPath: 'Bracket.sc', session: null, outcome: null, acceptanceReady: true,
    requirements: [{ item: 'req', title: 'Keep it light', verdict: 'pending', confirmed: false }], tasks: [],
  };
  const pin = { reference: 'refs/heads/task/bracket', tip: goal.seen };
  const workItems = { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
    detail: null, createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null };
  const inbox = { loaded: true, generation: 7, goals: [goal], requests: [] };
  await push({ workItems, workItemsInbox: inbox });

  const card = page.locator('[data-goal-card]').filter({ hasText: goal.title });
  const primary = card.locator('button[data-variant="primary"]');
  assert.equal(await primary.count(), 1, 'handOffThatNeverStarted: a goal card has one primary action');
  assert.equal((await primary.innerText()).trim(), words.workItemsHandoffOpen,
    'handOffThatNeverStarted: the hand-off that never started offers Open Assistant first, not Review work');
  const review = card.getByRole('button', { name: words.workItemsGoalReviewWork, exact: true });
  assert.equal(await review.count(), 1, 'handOffThatNeverStarted: Review work stays reachable as a secondary action');
  assert.equal(await review.getAttribute('data-variant'), 'ghost',
    'handOffThatNeverStarted: Review work is secondary to Open Assistant');

  await primary.click();
  const resume = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_resume_goal').at(-1));
  assert.ok(resume && Number.isInteger(resume.ask), 'handOffThatNeverStarted: Open Assistant asks the host to resume the goal');
  assert.equal(resume.goal, goal.goal);

  await review.click();
  const opened = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_open').at(-1));
  assert.ok(opened && Number.isInteger(opened.ask), 'handOffThatNeverStarted: Review work asks the host to open the goal');
  assert.equal(opened.id, goal.goal);
  await push({ workItems, workItemsInbox: inbox, answered: [{ n: 1, ask: opened.ask, ok: false }] });
  const notice = page.locator('[data-work-items-open-notice]');
  assert.equal(await notice.count(), 1, 'handOffThatNeverStarted: a refused open is stated on the page');
  assert.equal((await notice.innerText()).trim(), words.workItemsOpenStale,
    'handOffThatNeverStarted: the refusal reads in plain words, with no ids or raw errors');
  assert.doesNotMatch((await notice.innerText()).trim(), /out of date|stale|过期/,
    'handOffThatNeverStarted: the refusal does not claim the list is out of date');

  const pageWorkItems = { ...workItems, items: workItems.items, detail: { id: goal.goal,
    definition: { id: goal.goal, kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [] } };
  await push({ workItems: pageWorkItems, workItemsGoalPage: 'page',
    workItemsInbox: { ...inbox, loaded: false, refreshing: true } });
  const reviewEntry = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await reviewEntry.count(), 1, 'handOffThatNeverStarted: the goal page keeps one review entry');
  assert.equal(await reviewEntry.isDisabled(), true, 'handOffThatNeverStarted: a blocked review entry cannot be pressed');
  assert.equal(await page.locator('[data-work-items-review-blocked]').innerText(), words.workItemsAcceptReviewBlocked,
    'handOffThatNeverStarted: a blocked review entry says why in plain words');
});
