import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

// The goal card's status row: a bound Assistant conversation is the working turn, so the card
// never says "Ready for your review" while it is bound. Review work stays the secondary action
// when the gate lets its acceptance page open. Once no conversation is bound, a goal with work
// says it is ready for review. The other status rows keep their words.
await fixture(async function aBoundAssistantIsWorkingNotReadyForReview(page, push, language, words) {
  const goalOf = (entry) => ({ seen: 'goal-tip', description: '', designName: 'Bracket', designPath: 'Bracket.sc',
    session: null, acceptanceReady: false, assistantAvailable: true, outcome: null, requirements: [], tasks: [], ...entry });
  const show = async (goal, inbox = {}) => {
    const pin = { reference: `refs/heads/task/${goal.goal}`, tip: goal.seen };
    await push({ workItems: { context: '1', items: [{ id: goal.goal, title: goal.title, kind: 'goal', locations: [pin] }],
      detail: null, createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null },
      workItemsInbox: { loaded: true, generation: 7, goals: [goal], requests: [], ...inbox } });
    return page.locator('[data-goal-card]').filter({ hasText: goal.title });
  };
  const says = async (card, text, message) =>
    assert.equal(await card.getByText(text, { exact: true }).count(), 1, `${language}: ${message}`);
  const doesNotSay = async (card, text, message) =>
    assert.equal(await card.getByText(text, { exact: true }).count(), 0, `${language}: ${message}`);
  const action = (card, name) => card.getByRole('button', { name, exact: true });
  const primary = (card) => card.locator('button[data-variant="primary"]');
  const pendingRequirements = [
    { item: 'req-a', title: 'Keep it light', verdict: 'pending', confirmed: true },
    { item: 'req-b', title: 'Fit the slot', verdict: 'pending', confirmed: true },
  ];

  // (a) The reported goal: two confirmed requirements still pending, no tasks, and the bound
  // Assistant conversation. The gate already lets a person open acceptance; the card must still
  // say the Assistant is working rather than that anything is ready.
  const fresh = goalOf({ goal: 'fresh', title: 'Make this block meet both requirements', session: 3,
    acceptanceReady: true, requirements: pendingRequirements });
  const freshCard = await show(fresh);
  await says(freshCard, words.workItemsGoalWorking, 'a bound Assistant with nothing done yet is working');
  await doesNotSay(freshCard, words.workItemsGoalReviewReady,
    'a bound Assistant with nothing done yet never looks ready for review');
  assert.equal(await primary(freshCard).count(), 0,
    `${language}: the working card has no primary action`);
  const freshReview = action(freshCard, words.workItemsGoalReviewWork);
  assert.equal(await freshReview.count(), 1,
    `${language}: the gate's review stays reachable while the Assistant is bound`);
  assert.equal(await freshReview.getAttribute('data-variant'), 'ghost',
    `${language}: the gate's review is only the secondary action while the Assistant is bound`);

  // The same binding with the Assistant unavailable: the existing hand-off words, still no review.
  const unavailable = goalOf({ goal: 'unavailable', title: 'Make the unavailable block meet both requirements',
    session: 4, assistantAvailable: false, acceptanceReady: true, requirements: pendingRequirements });
  const unavailableCard = await show(unavailable);
  await says(unavailableCard, words.workItemsHandoffBound, 'a bound goal without a usable Assistant says so');
  await doesNotSay(unavailableCard, words.workItemsGoalReviewReady,
    'a bound goal without a usable Assistant never looks ready for review');

  // (b) Work exists and the gate accepts it: the bound conversation has finished its work, so
  // the card says it is ready for review. The page has no turn state; the work and the gate are
  // what tell it there is something to review.
  const worked = goalOf({ goal: 'worked', title: 'Finish the worked bracket', session: 2,
    acceptanceReady: true,
    requirements: [{ item: 'req', title: 'Keep it light', verdict: 'pass', confirmed: true }],
    tasks: [{ item: 'ticket', title: 'Make the bracket lighter', integrated: true }] });
  const workedCard = await show(worked);
  await says(workedCard, words.workItemsGoalReviewReady, 'a goal with work and an accepting gate is ready');
  assert.equal((await primary(workedCard).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: Review work leads a goal that is ready for review`);

  // (c) The other rows keep their words.
  const delivered = goalOf({ goal: 'delivered', title: 'Finish the delivered bracket',
    outcome: { kind: 'delivered' } });
  await says(await show(delivered), words.workItemsGoalDelivered, 'a delivered goal keeps its recorded closure words');

  const confirm = { goal: 'confirming', item: 'req-a', kind: 'confirm', title: 'Confirm the two requirements' };
  const confirming = goalOf({ goal: 'confirming', title: 'Confirm the confirming bracket' });
  await says(await show(confirming, { requests: [confirm] }), confirm.title, 'a confirm request keeps the request title');

  const choose = { goal: 'choosing', item: 'req-a', kind: 'choose', title: 'Decide which requirement wins' };
  const choosing = goalOf({ goal: 'choosing', title: 'Decide the choosing bracket' });
  await says(await show(choosing, { requests: [choose] }), choose.title, 'a choose request keeps the request title');

  const stalled = goalOf({ goal: 'stalled', title: 'Continue the stalled bracket', session: 5 });
  await says(await show(stalled, { continuationStalled: true }), words.workItemsGoalStopped,
    'a stalled continuation keeps its stopped words');

  const undone = goalOf({ goal: 'undone', title: 'Undo the undone bracket', session: 5,
    outcome: { kind: 'undone' } });
  await says(await show(undone), words.workItemsGoalUndone, 'an undone goal with a bound Assistant keeps its undone words');

  const returned = goalOf({ goal: 'returned', title: 'Rework the returned bracket', session: 5,
    outcome: { kind: 'returned' } });
  await says(await show(returned), words.workItemsAcceptFeedbackRecorded,
    'a returned goal with a bound Assistant keeps its recorded feedback words');

  const handoff = goalOf({ goal: 'handoff', title: 'Hand off the handoff bracket', acceptanceReady: true });
  const handoffCard = await show(handoff);
  await says(handoffCard, words.workItemsGoalStopped, 'a recorded hand-off that never started keeps its stopped words');
  assert.equal((await primary(handoffCard).innerText()).trim(), words.workItemsHandoffOpen,
    `${language}: a recorded hand-off that never started still offers Open Assistant first`);
  assert.equal(await action(handoffCard, words.workItemsGoalReviewWork).getAttribute('data-variant'), 'ghost',
    `${language}: the gate's review stays secondary to Open Assistant`);

  const stopped = goalOf({ goal: 'stopped', title: 'Stop the stopped bracket', designPath: null });
  await says(await show(stopped), words.workItemsGoalStopped, 'a goal with no work and no hand-off keeps its stopped words');
});
