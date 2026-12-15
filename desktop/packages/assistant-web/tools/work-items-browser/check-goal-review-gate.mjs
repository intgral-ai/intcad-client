import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function reviewDeliveryWaitsForTheGateOnBothSurfaces(page, push, _language, words) {
  const goalOf = (entry) => ({ seen: 'goal-tip', description: '', designName: 'Bracket', designPath: 'Bracket.sc',
    session: null, acceptanceReady: false, outcome: null, requirements: [], tasks: [], ...entry });
  const show = async (goal, page1) => {
    const pin = { reference: `refs/heads/task/${goal.goal}`, tip: goal.seen };
    await push({ workItems: { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
      detail: page1 ? { id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title }, editTarget: pin,
        locations: [pin], events: [] } : null, createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null },
      workItemsInbox: { loaded: true, generation: 7, goals: [goal], requests: [] },
      ...(page1 ? { workItemsGoalPage: 'page' } : {}) });
  };
  for (const entry of [
    { goal: 'not-ready', title: 'Finish the not-ready bracket' },
    { goal: 'returned', title: 'Finish the returned bracket', outcome: { kind: 'returned' } },
  ]) {
    const goal = goalOf(entry);
    await show(goal, false);
    const card = page.locator('[data-goal-card]').filter({ hasText: goal.title });
    assert.equal((await card.locator('button[data-variant="primary"]').innerText()).trim(), words.workItemsHandoffOpen,
      `${entry.goal}: the hand-off leads the card while acceptance cannot open`);
    assert.equal(await card.getByRole('button', { name: words.workItemsGoalReviewWork, exact: true }).count(), 0,
      `${entry.goal}: the card offers no review while acceptance cannot open`);
    await show(goal, true);
    assert.equal(await page.getByRole('button', { name: words.workItemsAcceptReview, exact: true }).count(), 0,
      `${entry.goal}: the goal page offers no review while acceptance cannot open`);
  }
  const ready = goalOf({ goal: 'ready', title: 'Finish the ready bracket', acceptanceReady: true });
  await show(ready, false);
  const card = page.locator('[data-goal-card]').filter({ hasText: ready.title });
  assert.equal((await card.locator('button[data-variant="primary"]').innerText()).trim(), words.workItemsHandoffOpen,
    'ready: the hand-off still leads the card');
  const cardReview = card.getByRole('button', { name: words.workItemsGoalReviewWork, exact: true });
  assert.equal(await cardReview.count(), 1, 'ready: the card keeps Review work when acceptance can open');
  assert.equal(await cardReview.getAttribute('data-variant'), 'ghost', 'ready: Review work is the secondary action');
  await show(ready, true);
  const assistant = page.getByRole('button', { name: words.workItemsHandoffOpen, exact: true });
  assert.equal(await assistant.count(), 1, 'ready: the goal page keeps Open Assistant');
  assert.equal(await assistant.getAttribute('data-variant'), 'primary', 'ready: Open Assistant leads the goal page');
  const review = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await review.count(), 1, 'ready: the goal page keeps Review delivery when acceptance can open');
  assert.equal(await review.getAttribute('data-variant'), 'ghost', 'ready: Review delivery is secondary on the goal page');
  // A returned goal the gate would let a person review keeps Review on both surfaces: the card
  // and the goal page decide its secondary action the same way.
  const returnedReady = goalOf({ goal: 'returned-ready', title: 'Finish the returned ready bracket',
    acceptanceReady: true, outcome: { kind: 'returned' } });
  await show(returnedReady, false);
  const returnedCard = page.locator('[data-goal-card]').filter({ hasText: returnedReady.title });
  assert.equal((await returnedCard.locator('button[data-variant="primary"]').innerText()).trim(), words.workItemsHandoffOpen,
    'returned + gate-ready: the hand-off leads the card');
  const returnedCardReview = returnedCard.getByRole('button', { name: words.workItemsGoalReviewWork, exact: true });
  assert.equal(await returnedCardReview.count(), 1, 'returned + gate-ready: the card keeps Review work');
  assert.equal(await returnedCardReview.getAttribute('data-variant'), 'ghost',
    'returned + gate-ready: Review work is the secondary action on the card');
  await show(returnedReady, true);
  assert.equal((await page.getByRole('button', { name: words.workItemsHandoffOpen, exact: true }).getAttribute('data-variant')),
    'primary', 'returned + gate-ready: Open Assistant leads the goal page');
  const returnedPageReview = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await returnedPageReview.count(), 1, 'returned + gate-ready: the goal page keeps Review delivery');
  assert.equal(await returnedPageReview.getAttribute('data-variant'), 'ghost',
    'returned + gate-ready: the goal page agrees with the card that Review delivery is secondary');
});
