import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

// The goal card's status row follows the goal's own Assistant turn: `goal.session` is set only
// for this window's bound conversation, and the inbox says whether that chat's turn is running
// (the same busy state the chat header shows). A running turn is working and never "Ready for
// your review", even when an earlier integrated task or waiver would open the gate, and its
// Review work stays the gated secondary action on the card and on the goal detail. An idle
// conversation with nothing to review says it stopped, not that it is working.
await fixture(async function theGoalCardFollowsItsOwnRunningTurn(page, push, language, words) {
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
  const workedRequirements = [{ item: 'req', title: 'Keep it light', verdict: 'pass', confirmed: true }];
  const workedTasks = [{ item: 'ticket', title: 'Make the bracket lighter', integrated: true }];

  // (a) The reported goal: two confirmed requirements still pending, no tasks, and the bound
  // Assistant's turn running. The gate already lets a person open acceptance; the card must say
  // the Assistant is working rather than that anything is ready.
  const fresh = goalOf({ goal: 'fresh', title: 'Make this block meet both requirements', session: 3,
    assistantRunning: true, acceptanceReady: true, requirements: pendingRequirements });
  const freshCard = await show(fresh);
  await says(freshCard, words.workItemsGoalWorking, 'a fresh bound goal with its turn running is working');
  await doesNotSay(freshCard, words.workItemsGoalReviewReady,
    'a fresh bound goal with its turn running never looks ready for review');
  assert.equal(await primary(freshCard).count(), 0, `${language}: the working card has no primary action`);
  const freshReview = action(freshCard, words.workItemsGoalReviewWork);
  assert.equal(await freshReview.count(), 1, `${language}: the gate's review stays reachable while the turn runs`);
  assert.equal(await freshReview.getAttribute('data-variant'), 'ghost',
    `${language}: the gate's review is only the secondary action while the turn runs`);

  // The running turn with the Assistant unavailable: the existing hand-off words, still no review.
  const unavailable = goalOf({ goal: 'unavailable', title: 'Make the unavailable block meet both requirements',
    session: 4, assistantRunning: true, assistantAvailable: false, acceptanceReady: true,
    requirements: pendingRequirements });
  const unavailableCard = await show(unavailable);
  await says(unavailableCard, words.workItemsHandoffBound, 'a running goal without a usable Assistant says so');
  await doesNotSay(unavailableCard, words.workItemsGoalReviewReady,
    'a running goal without a usable Assistant never looks ready for review');

  // (b) An earlier integrated task and an applicable waiver do not make a new running turn ready:
  // the turn is still working, and its gate review is only secondary.
  const rework = goalOf({ goal: 'rework', title: 'Rework the bracket again', session: 5, assistantRunning: true,
    acceptanceReady: true,
    requirements: [{ item: 'req', title: 'Keep it light', verdict: 'waived', confirmed: true }],
    tasks: workedTasks });
  const reworkCard = await show(rework);
  await says(reworkCard, words.workItemsGoalWorking, 'an earlier task and waiver do not hide a new running turn');
  await doesNotSay(reworkCard, words.workItemsGoalReviewReady,
    'an earlier task and waiver do not make a running turn ready for review');

  // (c) The same goal once its turn ended: the gate's review leads again.
  const ended = goalOf({ ...rework, assistantRunning: false });
  const endedCard = await show(ended);
  await says(endedCard, words.workItemsGoalReviewReady, 'a goal whose turn ended and whose gate is ready is reviewable');
  assert.equal((await primary(endedCard).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: Review work leads a goal that is ready for review`);

  // (d) A taskless goal that needs only manual confirmation is reviewable once the turn ended.
  const manual = goalOf({ goal: 'manual', title: 'Confirm the manual bracket', session: 6, assistantRunning: false,
    acceptanceReady: true, requirements: pendingRequirements });
  const manualCard = await show(manual);
  await says(manualCard, words.workItemsGoalReviewReady, 'a taskless, gate-ready goal is reviewable after the turn');
  assert.equal((await primary(manualCard).innerText()).trim(), words.workItemsGoalReviewWork,
    `${language}: Review work leads the taskless gate-ready goal`);

  // (e) From the working card, Review work opens the goal detail, which keeps the same gated
  // review action and opens acceptance from there.
  const freshCardAgain = await show(fresh);
  await freshCardAgain.getByRole('button', { name: words.workItemsGoalReviewWork, exact: true }).click();
  const cardOpen = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_open').at(-1));
  assert.ok(cardOpen, `${language}: the working card's Review work opens the goal detail`);
  assert.equal(cardOpen.id, fresh.goal, `${language}: the working card opens this goal`);
  const pin = { reference: `refs/heads/task/${fresh.goal}`, tip: fresh.seen };
  const detail = { id: fresh.goal, definition: { id: fresh.goal, kind: 'goal', title: fresh.title },
    editTarget: pin, locations: [pin], events: [] };
  await push({ workItems: { context: '1', items: [{ id: fresh.goal, title: fresh.title, kind: 'goal', locations: [pin] }],
    detail, createBase: { reference: 'refs/heads/main', tip: 'head' }, error: null }, workItemsGoalPage: 'page',
  workItemsInbox: { loaded: true, generation: 7, goals: [fresh], requests: [] } });
  const detailStatus = page.locator('[data-goal-flow] [role="status"]');
  assert.equal((await detailStatus.innerText()).trim(), words.workItemsGoalWorking,
    `${language}: the goal detail keeps the working words while the turn runs`);
  const detailReview = page.getByRole('button', { name: words.workItemsAcceptReview, exact: true });
  assert.equal(await detailReview.count(), 1, `${language}: the goal detail keeps the gated review action while working`);
  assert.equal(await detailReview.getAttribute('data-variant'), 'ghost',
    `${language}: the goal detail's working review action is secondary`);
  await detailReview.click();
  const opened = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_goal_accept_review').at(-1));
  assert.ok(opened, `${language}: the working goal detail asks the host to open acceptance`);
  assert.equal(opened.item, fresh.goal, `${language}: the acceptance request names the goal`);

  // (f) The other rows keep their words.
  const delivered = goalOf({ goal: 'delivered', title: 'Finish the delivered bracket',
    outcome: { kind: 'delivered' } });
  await says(await show(delivered), words.workItemsGoalDelivered, 'a delivered goal keeps its recorded closure words');

  const confirm = { goal: 'confirming', item: 'req-a', kind: 'confirm', title: 'Confirm the two requirements' };
  const confirming = goalOf({ goal: 'confirming', title: 'Confirm the confirming bracket' });
  await says(await show(confirming, { requests: [confirm] }), confirm.title, 'a confirm request keeps the request title');

  const choose = { goal: 'choosing', item: 'req-a', kind: 'choose', title: 'Decide which requirement wins' };
  const choosing = goalOf({ goal: 'choosing', title: 'Decide the choosing bracket' });
  await says(await show(choosing, { requests: [choose] }), choose.title, 'a choose request keeps the request title');

  const stalled = goalOf({ goal: 'stalled', title: 'Continue the stalled bracket', session: 7, assistantRunning: true });
  await says(await show(stalled, { continuationStalled: true }), words.workItemsGoalStopped,
    'a stalled continuation keeps its stopped words');

  const undone = goalOf({ goal: 'undone', title: 'Undo the undone bracket', session: 8,
    outcome: { kind: 'undone' } });
  await says(await show(undone), words.workItemsGoalUndone, 'an undone goal with a bound Assistant keeps its undone words');

  const returned = goalOf({ goal: 'returned', title: 'Rework the returned bracket', session: 9,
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

  // (g) A bound conversation whose turn ended and that has nothing to review says it stopped
  // (issue #274), with the existing progress action, not that the Assistant is working.
  const idle = goalOf({ goal: 'idle', title: 'Wait on the idle bracket', session: 10, assistantRunning: false,
    requirements: pendingRequirements });
  const idleCard = await show(idle);
  await says(idleCard, words.workItemsGoalStopped, 'an idle bound goal with nothing to review says it stopped');
  await doesNotSay(idleCard, words.workItemsGoalWorking, 'an idle bound goal does not claim the Assistant is working');
  assert.equal(await action(idleCard, words.workItemsGoalProgress).count(), 1,
    `${language}: an idle bound goal keeps the existing progress action`);
});
