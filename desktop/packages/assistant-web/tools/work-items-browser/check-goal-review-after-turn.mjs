import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

// What a person finds when the Assistant's turn is over. The goal's own evidence decides the
// card: once its work is in (a measured pass, or every task included) and the gate lets a
// person review, "Review work" is the primary action whether or not this window's conversation
// is still bound to the goal. Changing tabs ends that binding; it must not turn finished work
// into "Stopped".
const passed = [
  { item: 'req-a', title: 'Volume at most 20,000 cubic millimeters', verdict: 'pass', confirmed: true, measured: 19800 },
  { item: 'req-b', title: 'Fits in 20 x 30 x 35 mm', verdict: 'pass', confirmed: true, extentsMm: [20, 30, 33] },
];
const missed = passed.map(row => ({ ...row, verdict: 'miss' }));
const included = [{ item: 'ticket', title: 'Resize the block', integrated: true }];
const goalOf = entry => ({ seen: 'goal-tip', description: '', designName: 'Block', designPath: 'Block.sc',
  assistantAvailable: true, outcome: null, satisfied: false, target: { name: 'main', tip: 'target-tip' }, ...entry });

await fixture(async function finishedWorkIsReviewedFirstWithOrWithoutABoundConversation(page, push, language, words) {
  const show = async goal => {
    const pin = { reference: `refs/heads/task/${goal.goal}`, tip: goal.seen };
    await push({ workItems: { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
      detail: null, createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null },
      workItemsInbox: { loaded: true, generation: 7, goals: [goal], requests: [], assistantTurn: 'idle' } });
    return page.locator('[data-goal-card]').filter({ hasText: goal.title });
  };
  const says = async (card, text) => card.getByText(text, { exact: true }).count();
  const primary = card => card.locator('button[data-variant="primary"]');
  const action = (card, name) => card.getByRole('button', { name, exact: true });

  // Ready, conversation bound and at rest.
  const bound = await show(goalOf({ goal: 'bound', title: 'Bound and ready', session: 3,
    acceptanceReady: true, satisfied: true, requirements: passed, tasks: included }));
  assert.equal(await says(bound, words.workItemsGoalReviewReady), 1, `${language}: a bound ready goal is ready for review`);
  assert.equal((await primary(bound).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: a bound ready goal offers Review work first`);

  // Ready, conversation no longer bound: the state the real window showed as "Stopped".
  const unbound = await show(goalOf({ goal: 'unbound', title: 'Unbound and ready', session: null,
    acceptanceReady: true, satisfied: true, requirements: passed, tasks: included }));
  assert.equal(await says(unbound, words.workItemsGoalReviewReady), 1,
    `${language}: finished work is ready for review without a bound conversation`);
  assert.equal(await says(unbound, words.workItemsGoalStopped), 0,
    `${language}: finished work does not say it stopped`);
  assert.equal(await primary(unbound).count(), 1, `${language}: the card has one primary action`);
  assert.equal((await primary(unbound).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: finished work offers Review work first without a bound conversation`);
  const again = action(unbound, words.workItemsHandoffOpen);
  assert.equal(await again.count(), 1, `${language}: the Assistant stays reachable beside the review`);
  assert.equal(await again.getAttribute('data-variant'), 'ghost', `${language}: Open Assistant is the secondary action`);

  // Every task included is evidence enough, even when a person still has a requirement to check.
  const manual = await show(goalOf({ goal: 'manual', title: 'Unbound with a manual check', session: null,
    acceptanceReady: true, requirements: [{ item: 'req', title: 'Keep the corners sharp', verdict: 'uncovered', confirmed: true }],
    tasks: included }));
  assert.equal((await primary(manual).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: included work with a manual check offers Review work first`);

  // Not ready, bound and at rest: stopped, with progress and no review.
  const boundMiss = await show(goalOf({ goal: 'bound-miss', title: 'Bound and not ready', session: 4,
    acceptanceReady: false, requirements: missed, tasks: included }));
  assert.equal(await says(boundMiss, words.workItemsGoalStopped), 1, `${language}: a bound goal with nothing to review stopped`);
  assert.equal(await action(boundMiss, words.workItemsGoalReviewWork).count(), 0,
    `${language}: a goal the gate refuses offers no review`);

  // Not ready and not bound: stopped, and the Assistant is the way on.
  const unboundMiss = await show(goalOf({ goal: 'unbound-miss', title: 'Unbound and not ready', session: null,
    acceptanceReady: false, requirements: missed, tasks: included }));
  assert.equal(await says(unboundMiss, words.workItemsGoalStopped), 1, `${language}: an unbound goal with nothing to review stopped`);
  assert.equal((await primary(unboundMiss).innerText()).trim(), words.workItemsHandoffOpen,
    `${language}: an unbound goal that is not ready offers the Assistant first`);
  assert.equal(await action(unboundMiss, words.workItemsGoalReviewWork).count(), 0,
    `${language}: an unbound goal the gate refuses offers no review`);

  // The goal's own page says the same for the unbound finished goal.
  const goal = goalOf({ goal: 'unbound', title: 'Unbound and ready', session: null,
    acceptanceReady: true, satisfied: true, requirements: passed, tasks: included });
  const pin = { reference: 'refs/heads/task/unbound', tip: goal.seen };
  await push({ workItems: { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
    detail: { id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [] },
    createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null }, workItemsGoalPage: 'page',
    workItemsInbox: { loaded: true, generation: 7, goals: [goal], requests: [], assistantTurn: 'idle' } });
  const flow = page.locator('[data-goal-flow]');
  assert.equal(await flow.getByText(words.workItemsGoalReviewReady, { exact: true }).count(), 1,
    `${language}: the goal page says finished work is ready for review`);
  const entry = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await entry.count(), 1, `${language}: the goal page has one review entry`);
  assert.equal(await entry.getAttribute('data-variant'), 'primary', `${language}: the goal page offers the review first`);
  assert.equal(await page.getByRole('button', { name: words.workItemsHandoffOpen, exact: true }).getAttribute('data-variant'), 'ghost',
    `${language}: the goal page keeps Open Assistant as the secondary action`);
});

// The goal's page was open while the goal's branch moved. The review is refused as moved; the
// notice's Refresh rereads the goal, and the page then asks for the review again by itself.
await fixture(async function aReviewRefusedAsMovedOpensByItselfAfterRefresh(page, push, language, words) {
  const goal = goalOf({ goal: 'block', title: 'Make this block meet both requirements', session: null,
    acceptanceReady: true, satisfied: true, requirements: passed, tasks: included });
  const state = tip => {
    const pin = { reference: 'refs/heads/task/block', tip };
    return { workItems: { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
      detail: { id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [] },
      createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null }, workItemsGoalPage: 'page',
      workItemsInbox: { loaded: true, generation: 7, goals: [goal], requests: [], assistantTurn: 'idle' } };
  };
  const asked = () => page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_goal_accept_review'));
  await push(state('older-tip'));
  await page.getByRole('button', { name: words.workItemsAcceptReview, exact: true }).click();
  const [first] = await asked();
  assert.equal(first.tip, 'older-tip');
  const refusal = { ...first, operation: 'accept_review', status: 'failed', error: {
    situation: 'refused', refusal: 'checkout_changed', action: 'refresh', summary: 'The project changed since you looked.',
    next: 'Refresh, then try again.', details: 'the goal moved; open the review again' } };
  await push({ ...state('older-tip'), workItemsGoal: refusal });
  assert.equal((await asked()).length, 1, `${language}: nothing is asked again before the goal is reread`);
  await page.locator('[data-work-items-review]').getByRole('button', { name: words.workItemsRefresh, exact: true }).click();
  const refreshed = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_refresh'));
  assert.equal(refreshed.length, 1, `${language}: Refresh rereads the project`);
  // The host keeps the refused answer and sends the goal as it is now.
  await push({ ...state('goal-tip'), workItemsGoal: refusal });
  const requests = await asked();
  assert.equal(requests.length, 2, `${language}: the page asks for the review again after Refresh`);
  assert.equal(requests[1].tip, 'goal-tip', `${language}: the second request carries the goal as it is now`);
  assert.notEqual(requests[1].request, first.request, `${language}: the second request is a new one`);
  await push({ ...state('goal-tip'), workItemsGoal: { ...requests[1], operation: 'accept_review', status: 'acceptance_ready', review: {
    id: 'review', item: goal.goal, tip: 'goal-tip', title: goal.title, canAccept: true, designName: 'Block',
    destination: { designName: 'Block', main: true }, destinationTip: 'target-tip',
    rows: passed.map(row => ({ id: row.item, title: row.title, manual: false, verdict: 'pass' })) } } });
  const shell = page.locator('[data-work-items-review]');
  assert.equal(await shell.getByRole('button', { name: words.workItemsAcceptDeliver, exact: true }).isDisabled(), false,
    `${language}: the reopened review can be delivered`);
  // A second refusal for the goal as now shown is not retried: the notice stays.
  await push({ ...state('goal-tip'), workItemsGoal: { ...requests[1], operation: 'accept_review', status: 'failed', error: refusal.error } });
  assert.equal((await asked()).length, 2, `${language}: a refusal for the goal as shown is not asked again`);
});
