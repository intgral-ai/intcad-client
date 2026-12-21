import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

// Tickets → a delivered-then-undone goal → Manual → "Review one-file restore" reaches the manual
// history route. Its receipt list renders with restore controls, not the automatic-opening
// "View delivered model"/"Undo this delivery" route that deliveryWhyAndUndo covers.
await fixture(async function manualRestoreHistoryShowsReceipts(page, push, language, strings) {
  const zh = language === 'zh';
  const mainPin = { reference: 'refs/heads/main', tip: 'main-tip' };
  const goal = {
    goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', description: 'Keep the notes.',
    requirements: [], tasks: [], satisfied: true, acceptanceReady: false, assistantClosureReady: false,
    target: { name: 'main', tip: mainPin.tip },
    targetChoices: [{ name: 'main', main: true, tip: mainPin.tip }],
    outcome: {
      kind: 'undone', actor: 'private-delivery-actor', at: '2026-12-13T00:00:00Z',
      delivery: {
        commit: 'private-commit', path: 'private/receipt', target: mainPin.reference, tip: mainPin.tip,
        designName: 'Bracket', designPath: 'private/Bracket.sc',
      },
    },
  };
  const workItems = {
    context: '1', items: [], detail: {
      id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title }, locations: [],
      editTarget: { reference: 'refs/heads/task/bracket', tip: goal.seen }, events: [],
    },
  };
  const input = { workItems, workItemsGoalPage: 'page', workItemsInbox: { loaded: true, generation: 4, goals: [goal], requests: [] } };
  await push(input);

  const menu = page.locator('details').filter({ has: page.getByText(strings.workItemsGoalManual, { exact: true }) });
  await menu.locator('summary').click();
  await menu.getByRole('button', { name: strings.workItemsChangeRestore, exact: true }).click();
  const review = page.locator('[data-work-items-review]');
  await review.waitFor();
  assert.equal(await review.getByRole('heading', { name: strings.workItemsChangeRestore, exact: true }).count(), 1,
    'manualRestoreHistoryShowsReceipts: the manual route opens "Review one-file restore"');

  const message = async type => {
    await page.waitForFunction(type => window.messages.some(message => message.type === type), type);
    return page.evaluate(type => window.messages.find(message => message.type === type), type);
  };

  const targets = await message('ticket_work_items_history_targets');
  const listed = {
    ...workItems,
    detail: { ...workItems.detail, historyTargets: { status: 'ready', branches: [mainPin] } },
  };
  const targetsAnswer = { ask: targets.ask, n: 1, ok: true };
  await push({ ...input, workItems: listed, answered: [targetsAnswer] });

  const branch = review.locator('#work-item-history-branch');
  await branch.waitFor();
  assert.equal(await branch.getByRole('option', { name: strings.workItemsAcceptMain, exact: true }).count(), 1,
    'manualRestoreHistoryShowsReceipts: the main design is offered as a destination');
  await branch.selectOption(mainPin.reference);

  const inspect = review.getByRole('button', { name: strings.workItemsHistoryInspect, exact: true });
  assert.equal(await inspect.isDisabled(), false,
    'manualRestoreHistoryShowsReceipts: "Inspect pinned history" is available once a destination is chosen');
  await inspect.click();
  const read = await message('ticket_work_items_history_read');
  assert.equal(read.context, workItems.context);
  assert.equal(read.item, goal.goal);
  assert.equal(read.target, mainPin.reference);
  assert.equal(read.tip, mainPin.tip);

  const receipts = [
    {
      commit: 'private-history-commit', path: 'private/Bracket.sc', actor: 'private-actor',
      recordedAt: '2026-12-13T00:00:00Z', actorProvenance: 'reported_unverified',
      target: 'private-target', source: 'private-source', candidate: 'private-candidate',
      decision: null, present: true, undone: false,
    },
    {
      commit: 'private-undone-commit', path: 'private/Other.sc', actor: 'private-actor',
      recordedAt: '2026-12-13T00:00:00Z', actorProvenance: 'reported_unverified',
      target: 'private-target', source: 'private-source', candidate: 'private-candidate',
      decision: null, present: true, undone: true,
      undoneActor: 'private-undone-actor', undoneAt: '2026-12-14T00:00:00Z',
    },
  ];
  const history = { ...read, status: 'receipts', generation: 'manual-history', receipts };
  await push({
    ...input,
    workItems: { ...listed, history },
    answered: [targetsAnswer, { ask: read.ask, n: 2, ok: true }],
  });

  // fixture.mjs throws the first pageerror after every push, so reaching these assertions means
  // rendering the receipt list did not throw (no blank Tickets page).
  const rows = review.locator('ul > li');
  assert.equal(await rows.count(), 2,
    'manualRestoreHistoryShowsReceipts: both receipt rows are visible after the acknowledged reply');
  assert.equal(await review.getByText(strings.workItemsHistoryPresent, { exact: true }).count(), 2,
    'manualRestoreHistoryShowsReceipts: each receipt shows its recorded state');
  assert.equal(await rows.filter({ hasText: strings.workItemsHistoryUndone }).count(), 1,
    'manualRestoreHistoryShowsReceipts: the undone delivery receipt is marked as undone');
  assert.equal(await review.getByText(strings.workItemsHistoryUndone, { exact: true }).count(), 1,
    'manualRestoreHistoryShowsReceipts: the undone receipt says a verified undo is active');
  assert.equal(await review.getByText(strings.workItemsHistoryNotUndone, { exact: true }).count(), 1,
    'manualRestoreHistoryShowsReceipts: the live delivery receipt is not marked undone');

  const restoreControls = review.getByRole('button', { name: strings.workItemsChangeRestore, exact: true });
  assert.equal(await restoreControls.count(), receipts.length,
    'manualRestoreHistoryShowsReceipts: every receipt offers the one-file restore control');
  for (let index = 0; index < receipts.length; index += 1) {
    assert.equal(await restoreControls.nth(index).isDisabled(), false,
      `manualRestoreHistoryShowsReceipts: restore control ${index + 1} is available`);
  }
  assert.doesNotMatch(await review.innerText(), /private-/,
    'manualRestoreHistoryShowsReceipts: technical values stay out of visible text');
  const bodyText = await page.locator('body').innerText();
  assert.ok(bodyText.trim().length > 0, zh ? '页面不能空白' : 'the Tickets page must not go blank');
});
