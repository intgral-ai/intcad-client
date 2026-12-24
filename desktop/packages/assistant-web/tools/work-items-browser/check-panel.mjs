import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

async function manualActionsRemainAvailable(page, push, language, words) {
  const pin = { reference: 'refs/heads/task/private-goal', tip: 'private-tip' };
  const main = { name: 'main', tip: 'main-tip', main: true };
  const redirect = { name: 'private-alternate', tip: 'alternate-tip', destination: { designName: 'Bracket' } };
  const goal = { goal: 'private-goal', seen: pin.tip, title: 'Finish the bracket', description: 'Keep these notes.',
    requirements: [], tasks: [], target: main, targetChoices: [main, redirect] };
  await push({ workItemsGoalPage: 'page', workItemsInbox: { goals: [goal], requests: [], loaded: true, generation: 3 },
    workItems: { context: '1', items: [], detail: { id: goal.goal, editTarget: pin, locations: [pin], events: [],
      definition: { id: goal.goal, kind: 'goal', title: goal.title, description: goal.description } } } });
  const manual = page.locator('details').filter({ has: page.getByText(words.workItemsGoalManual, { exact: true }) });
  await manual.locator('summary').click();
  const description = language === 'zh' ? '修改目标描述' : 'Edit goal description';
  assert.equal(await manual.getByRole('button', { name: description }).count(), 1,
    'manualActionsRemainAvailable: the goal menu must offer its description as a named action');
  await manual.getByRole('button', { name: description }).click();
  assert.equal(await page.locator('[data-work-items-review]').getByRole('textbox').count(), 1,
    'manualActionsRemainAvailable: edit the description in the main-area review');
  assert.equal(await page.locator('#work-item-delivery-target').count(), 0);
  await page.getByRole('button', { name: words.workItemsManualBack }).click();
  await manual.locator('summary').click();
  await manual.getByRole('button', { name: words.workItemsManualDestination }).click();
  const destination = page.locator('[data-work-items-review]');
  assert.doesNotMatch(await destination.innerText(), /private-alternate|alternate-tip/);
  await destination.locator('select').selectOption(redirect.name);
  await destination.locator('button[type=submit]').click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_set_destination'));
  assert.equal(sent.name, redirect.name);
  assert.equal(sent.seen, pin.tip);
  assert.equal(sent.redirect, true);
}

await fixture(async function decisionFromEitherSurface(page, push, language, strings) {
  await page.setViewportSize({ width: 1024, height: 720 });
  const goal = { goal: 'bracket', title: 'Bracket', session: 1, requirements: [], tasks: [] };
  const row = { kind: 'choose', goal: goal.goal, item: 'shape', seen: 'decision-tip', title: 'Choose a shape',
    answerable: true, alternatives: [{ id: 'wide', title: 'Wide' }, { id: 'narrow', title: 'Narrow' }] };
  const words = { choose: strings.workItemsGoalDecide, review: strings.workItemsDecisionReview ?? 'Review options' };
  const inbox = { loaded: true, generation: 3, humanControlsReady: true, goals: [goal], requests: [row], words };
  const workItems = { context: '1', items: [], detail: null };
  const sidebar = { workItems, workItemsInbox: inbox };
  const chat = { view: 'assistant', workItemsInbox: inbox, state: 'ready', items: [], pending: [], notes: [],
    attachments: [], loading: [], picked: { groups: [], omitted: null }, selection: { groups: [], omitted: null },
    agents: [], modes: [], models: [], missing: [], skills: [], commands: [], running: true,
    dfm: { display: 'off', selected: null }, permissions: 'ask', radius: 0,
    strings: { ...strings, turnLabel: 'Message {n}' } };
  await push(sidebar);
  const card = page.locator('[data-work-items-request]');
  const open = () => card.getByRole('button', { name: words.review, exact: true });
  assert.equal(await open().count(), 1, 'decisionFromEitherSurface: the sidebar decision card opens the main review');
  await open().click();
  const last = type => page.evaluate(type => window.messages.filter(message => message.type === type).at(-1), type);
  const sidebarRequest = await last('ticket_work_items_request_open');
  await push(chat);
  await open().click();
  const chatRequest = await last('ticket_work_items_request_open');
  for (const key of ['goal', 'item', 'seen', 'generation']) assert.equal(chatRequest[key], sidebarRequest[key]);
  const ready = {
    id: 'reviewed', goal: goal.goal, item: row.item, title: row.title, description: 'The shape affects the size.',
    options: [
      { id: 'wide', title: 'Wide', ready: true, canPreview: true,
        picture: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jvZ8AAAAASUVORK5CYII=',
        checks: [{ title: 'Maximum width', verdict: 'miss', waiver: true }] },
      { id: 'narrow', title: 'Narrow', ready: true, canPreview: false, requirementChanged: false, checks: [] },
      { id: 'blocked', title: 'Blocked', ready: false, canPreview: false, requirementChanged: true, checks: [] },
    ],
  };
  const state = { ...sidebar, workItemsDecision: ready };
  await push(state);
  const review = page.locator('[data-work-items-review]');
  const options = review.locator('[data-work-items-option]');
  assert.equal(await options.count(), 3);
  assert.equal(await options.first().getByText('Maximum width', { exact: false }).count(), 1);
  assert.equal(await options.first().locator('img').count(), 1);
  assert.equal(await options.last().getByText(strings.workItemsDecisionNoPicture, { exact: true }).count(), 1);
  const changed = language === 'zh' ? '要求已更改。请重新检查此方案。' : 'A requirement changed. Check this option again.';
  assert.equal(await options.last().getByText(changed, { exact: true }).count(), 1,
    'decisionFromEitherSurface: explain why a changed requirement needs another check');
  const optionRadio = options.nth(1).getByRole('radio');
  // The person starts from the page, not a focused control, and uses Tab and Enter only.
  await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  const reach = async locator => {
    for (let index = 0; index < 120; index += 1) {
      await page.keyboard.press('Tab');
      if (await locator.evaluate(node => node === document.activeElement)) return true;
    }
    return false;
  };
  assert.equal(await reach(optionRadio), true,
    'decisionFromEitherSurface: Tab reaches the second option');
  await page.keyboard.press('Enter');
  assert.equal(await optionRadio.isChecked(), true,
    'decisionFromEitherSurface: Enter selects the second option');
  assert.equal(await options.first().getByRole('radio').isChecked(), false);
  const reason = review.getByRole('textbox');
  await reason.fill('Keep the wider mounting feet.');
  await push({ ...state, workItemsInbox: { ...inbox, loaded: false, refreshing: true } });
  assert.equal(await reason.inputValue(), 'Keep the wider mounting feet.');
  assert.equal(await reason.evaluate(node => node === document.activeElement), true);
  await push(state);
  const previewButton = options.first().getByRole('button', { name: strings.workItemsDecisionPreview, exact: true });
  await previewButton.click();
  assert.equal((await last('ticket_work_items_preview_open')).option, 'wide');
  await push({ ...state, workItemsDecision: { ...ready, preview: { option: 'wide', title: 'Wide', picture: ready.options[0].picture } } });
  await page.keyboard.press('ArrowLeft');
  assert.equal((await last('ticket_work_items_preview_orbit')).dx, -24);
  const surface = review.getByRole('region');
  const bounds = await surface.boundingBox();
  const image = surface.locator('img');
  const initialPicture = await image.getAttribute('src');
  const preview = { option: 'wide', title: 'Wide', picture: ready.options[0].picture };
  const showPicture = picture => push({ ...state, workItemsDecision: { ...ready, preview: { ...preview, picture } } });
  const count = type => page.evaluate(type => window.messages.filter(action => action.type === type).length, type);
  const waitForAction = async (type, previous, message) => {
    const posted = await page.waitForFunction(([type, previous]) =>
      window.messages.filter(action => action.type === type).length > previous, [type, previous], { timeout: 2000 }).catch(() => null);
    assert.ok(posted, message);
  };
  const previousOrbit = await count('ticket_work_items_preview_orbit');
  await page.mouse.move(bounds.x + 80, bounds.y + 80);
  await page.mouse.down();
  await page.mouse.move(bounds.x + 125, bounds.y + 100, { steps: 4 });
  await waitForAction('ticket_work_items_preview_orbit', previousOrbit,
    'decisionFromEitherSurface: dragging posts an orbit before pointer release');
  assert.equal(await image.getAttribute('src'), initialPicture, 'the last picture stays visible while rendering');
  await showPicture(`${preview.picture}AQ==`);
  assert.notEqual(await image.getAttribute('src'), initialPicture);
  await page.mouse.up();
  const previousZoom = await count('ticket_work_items_preview_zoom');
  await page.mouse.wheel(0, -80);
  await waitForAction('ticket_work_items_preview_zoom', previousZoom, 'wheel zoom changes the detached preview');
  const draggedPicture = await image.getAttribute('src');
  await showPicture(`${preview.picture}Ag==`);
  assert.notEqual(await image.getAttribute('src'), draggedPicture);
  const previousPan = await count('ticket_work_items_preview_pan');
  await page.mouse.down({ button: 'middle' });
  await page.mouse.move(bounds.x + 150, bounds.y + 115, { steps: 4 });
  await waitForAction('ticket_work_items_preview_pan', previousPan, 'middle drag pans the detached preview');
  await page.mouse.up({ button: 'middle' });
  await review.getByRole('button', { name: language === 'zh' ? '重置视图' : 'Reset view', exact: true }).click();
  assert.equal(await count('ticket_work_items_preview_reset'), 1);
  await showPicture(preview.picture);
  assert.equal(await image.getAttribute('src'), initialPicture);
  const pictureBox = await image.boundingBox();
  assert.ok(pictureBox.y >= 0 && pictureBox.y + pictureBox.height <= 720);
  const backBox = await review.getByRole('button', { name: strings.workItemsDecisionBack, exact: true }).boundingBox();
  assert.ok(backBox.y >= 0 && backBox.y + backBox.height <= 720);
  await review.getByRole('button', { name: strings.workItemsDecisionBack, exact: true }).click();
  assert.equal((await last('ticket_work_items_preview_close')).option, 'wide');
  await push(state);
  assert.equal(await previewButton.evaluate(node => node === document.activeElement), true);
  assert.equal(await reason.inputValue(), 'Keep the wider mounting feet.');
  const choose = review.getByRole('button', { name: strings.workItemsDecisionChoose, exact: true });
  const chooseBox = await choose.boundingBox();
  assert.ok(chooseBox.y >= 0 && chooseBox.y + chooseBox.height <= 720);
  assert.equal(await reach(choose), true, 'decisionFromEitherSurface: Tab reaches the choice');
  await page.keyboard.press('Enter');
  const chosen = await last('ticket_work_items_decision_choose');
  assert.equal(chosen.option, 'narrow');
  assert.equal(chosen.review, ready.id);
  assert.equal(chosen.reason, 'Keep the wider mounting feet.');
  await review.getByRole('button', { name: strings.workItemsDecisionLater, exact: true }).click();
  assert.equal((await last('ticket_work_items_decision_close')).review, ready.id);
  assert.equal(await page.evaluate(() => window.messages.filter(action => action.type === 'ticket_work_items_decision_choose').length), 1);
});


await fixture(async function goalHomeAndFlow(page, push, language) {
  const zh = language === 'zh';
  const progress = (goal, title, extra = {}) => ({
    goal, title, description: '', requirements: [], tasks: [], session: null, satisfied: true,
    assistantClosureReady: false, ...extra,
  });
  const legacy = progress('old-internal-id', 'Earlier goal', { legacy: true });
  const stopped = progress('stopped-internal-id', 'Stopped goal');
  const done = progress('delivered-internal-id', 'Finished goal', { outcome: { kind: 'delivered', actor: 'Alice', at: '2026-12-13T00:00:00Z' } });
  const waiting = progress('waiting-internal-id', 'Waiting goal', {
    requirements: [{ item: 'req', title: 'Review dimensions', verdict: 'pending', confirmed: false }],
  });
  const working = progress('working-internal-id', 'Working goal', {
    session: 10, currentTicket: 'ticket', tasks: [{ item: 'ticket', title: 'Make the bracket', integrated: false }],
    requirements: [{ item: 'confirmed', title: 'Keep it light', verdict: 'pass', confirmed: true }],
  });
  const undone = progress('undone-internal-id', 'Undone goal', { outcome: { kind: 'undone' } });
  const handDone = progress('hand-done-internal-id', 'Hand-built bracket', { acceptanceReady: true, target: { name: 'main' },
    requirements: [{ item: 'hand-check', title: 'Check the finish', verdict: 'pass', confirmed: true }] });
  const missing = progress('missing-destination', 'Choose a destination', { seen: 'old', targetChoices: [{ name: 'main', main: true }] });
  const fetched = { id: 'fetched', title: 'Goal from another copy', kind: 'goal', locations: [{ reference: 'refs/remotes/origin/task/fetched' }] };
  const goals = [legacy, stopped, done, waiting, working, handDone, undone, missing];
  const workItems = { context: '1', items: goals.map(goal => ({
    id: goal.goal, title: goal.title, kind: 'goal', locations: [],
  })).concat(fetched), detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'head' } };
  const inbox = { generation: 2, loaded: true, goals, requests: [
    { goal: waiting.goal, item: 'req', kind: 'confirm', title: 'Review dimensions' },
    { goal: missing.goal, item: missing.goal, seen: 'old', kind: 'setTarget', title: missing.title },
  ] };
  await push({ workItems, workItemsInbox: inbox });
  const cards = page.locator('[data-goal-card]');
  assert.equal(await cards.first().getByText(waiting.title, { exact: true }).count(), 1,
    `goalHomeAndFlow (${language}): a pending goal leads the home`);
  const card = goal => cards.filter({ hasText: goal.title });
  const action = (goal, name) => card(goal).getByRole('button', { name, exact: true });
  assert.equal(await action(legacy, zh ? '新目标' : 'New goal').count(), 1);
  const progressAction = zh ? '查看进度' : 'View progress';
  assert.equal(await action(stopped, progressAction).count(), 1, 'goalHomeAndFlow: stopped goals offer progress while dispatch is off');
  assert.equal(await action(undone, progressAction).count(), 1);
  // The gate's own answer opens acceptance even when the goal has no child tasks.
  assert.equal(await action(handDone, zh ? '去验收' : 'Review work').count(), 1,
    'goalHomeAndFlow: a goal the gate accepts offers Review work with no child tasks');
  assert.equal(await card(fetched).count(), 1, 'goalHomeAndFlow: fetched-only goal stays visible');
  assert.equal(await card(fetched).getByText(zh ? '此副本中还没有这个目标。' : 'This goal is not yet in this copy.').count(), 1);
  assert.equal(await action(done, zh ? '查看结果' : 'View result').isVisible(), false);
  await page.getByText(zh ? '已完成' : 'Completed', { exact: true }).click();
  assert.equal(await action(done, zh ? '查看结果' : 'View result').count(), 1);
  const finishedTitle = card(done).getByRole('button', { name: done.title });
  await finishedTitle.focus();
  const scan = { ...inbox, loaded: false, refreshing: true, goals: goals.map(goal => ({
    ...goal, outcome: null, unknown: true,
    scanLayout: { outcome: goal.outcome?.kind, allTasksIntegrated: goal.tasks.every(task => task.integrated) },
  })) };
  await push({ workItems, workItemsInbox: scan });
  assert.ok(await finishedTitle.isVisible(), 'goalHomeAndFlow: routine scans keep Completed open');
  assert.equal(await finishedTitle.evaluate(button => button === document.activeElement), true);
  await push({ workItems, workItemsInbox: inbox });
  const destination = zh ? '选择交付去向' : 'Choose where to deliver';
  await action(missing, destination).click();
  await push({ workItems: { ...workItems, detail: { id: missing.goal, definition: { title: missing.title, kind: 'goal' }, locations: [], events: [] } }, workItemsInbox: inbox });
  assert.equal(await page.getByLabel(destination, { exact: true }).locator('option[value="main"]').textContent(), zh ? '主设计' : 'Main design');
  await page.getByLabel(destination, { exact: true }).selectOption('main');
  await page.getByRole('button', { name: destination, exact: true }).click();
  assert.ok(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_set_destination' && message.name === 'main' && message.generation === 2)));
  await push({ workItems, workItemsInbox: inbox });
  assert.equal(await card(working).getByText('Make the bracket', { exact: true }).count(), 1);
  assert.match(await card(working).innerText(), /1\s*\/\s*1/);
  assert.equal(await cards.filter({ hasText: waiting.title }).count(), 1);
  await action(waiting, zh ? '去确认' : 'Confirm requirements').click();
  assert.ok(await page.evaluate(id => window.messages.some(message => message.type === 'ticket_work_items_open' && message.id === id), waiting.goal));
  await push({
    workItems: { ...workItems, detail: { id: waiting.goal, definition: { title: waiting.title, kind: 'goal' }, locations: [], events: [] } },
    workItemsInbox: inbox,
  });
  const flow = page.locator('[data-goal-flow]');
  assert.deepEqual(await flow.locator('[data-goal-step]').evaluateAll(nodes => nodes.map(node => node.dataset.goalStep)),
    ['requirements', 'tasks', 'checks', 'delivery']);
  assert.ok(!(await page.locator('body').innerText()).includes('waiting-internal-id'));
  const reviewGoal = { ...working, outcome: { kind: 'closed' } };
  const reviewInbox = { ...inbox, goals: [reviewGoal] };
  const reviewView = { ...workItems, detail: { id: reviewGoal.goal, definition: { title: reviewGoal.title, kind: 'goal' },
    locations: [{ reference: `refs/heads/task/${reviewGoal.goal}`, tip: 'goal-tip' }], events: [],
    deliveryTargets: [{ reference: 'refs/heads/main', tip: 'main-tip' }, { reference: 'refs/heads/private-release', tip: 'release-tip' }] } };
  await push({ workItems: reviewView, workItemsInbox: reviewInbox, workItemsGoalPage: 'review-page',
    workItemsMainDeliveryTarget: 'refs/heads/main' });
  const facts = flow.locator('[data-goal-step="requirements"]');
  assert.equal(await facts.getByText('Keep it light', { exact: true }).isVisible(), true,
    'a short set of requirements is visible on entry, without opening the manual editor');
  assert.equal(await facts.getByText(zh ? '测量达标' : 'Measured pass', { exact: true }).isVisible(), true);
  assert.equal(await page.locator('#work-item-delivery-target').count(), 0, 'a goal has no comparison delivery picker');
  await page.getByRole('button', { name: zh ? '去验收' : 'Review delivery', exact: true }).click();
  const closeReview = page.getByRole('button', { name: zh ? '关闭目标检查' : 'Close goal review', exact: true });
  await closeReview.focus();
  await push({ workItems: reviewView, workItemsGoalPage: 'review-page',
    workItemsInbox: { ...reviewInbox, loaded: false, refreshing: true, goals: [{ ...reviewGoal, outcome: null, unknown: true, scanLayout: { outcome: 'closed', allTasksIntegrated: false } }] } });
  assert.equal(await closeReview.count(), 1, 'goalHomeAndFlow: routine scans never remount an open review');
  assert.equal(await closeReview.evaluate(button => button === document.activeElement), true);
  await closeReview.click();
  await push({ workItems, workItemsInbox: inbox });
  await action(legacy, zh ? '新目标' : 'New goal').click();
  assert.equal(await page.locator('#work-item-kind').count(), 0);
  assert.equal(await page.locator('#work-item-title').inputValue(), legacy.title);
  await page.getByRole('button', { name: zh ? '工单' : 'Tickets', exact: true }).click();
  await push({ workItems, workItemsCanComment: false, workItemsInbox: inbox });
  assert.equal(await card(legacy).getByRole('button', { name: zh ? '新目标' : 'New goal' }).count(), 0);
  await push({ workItems: { ...workItems, items: [] }, workItemsInbox: { ...inbox, goals: [], requests: [] } });
  assert.equal(await page.getByText(zh ? '还没有目标。' : 'No goals yet.', { exact: true }).count(), 1);
  await push({ project: false, workItems: null });
  const setup = page.getByRole('button', { name: zh ? '为这个设计建立项目' : 'Create a project for this design' });
  await setup.click();
  assert.ok(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_create_project')));
  console.log(`goalHomeAndFlow (${language}): passed`);
});

const reviewFollowup = await Promise.allSettled([
  fixture(async function readFailureKeepsGoalDraftReadOnly(page, push, language) {
    const zh = language === 'zh';
    const goal = { goal: 'goal', title: 'Editable goal', requirements: [], tasks: [] };
    const pin = { reference: 'refs/heads/task/goal', tip: 'shown' };
    const workItems = { context: '1', items: [{ id: 'goal', kind: 'goal', locations: [pin] }], error: null,
      detail: { id: 'goal', definition: { id: 'goal', kind: 'goal', title: goal.title }, editTarget: pin, locations: [pin], events: [] } };
    await push({ workItems, workItemsInbox: { loaded: true, goals: [goal], requests: [] } });
    await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
    await page.getByRole('button', { name: zh ? '修改目标描述' : 'Edit goal description', exact: true }).click();
    const description = page.locator('#work-item-description');
    await description.fill('Keep this draft');
    const save = page.locator('[data-work-items-review] button[type=submit]');
    assert.equal(await save.isEnabled(), true);
    const readNotice = zh ? '未能读取全部内容。显示的进度可能不完整。' : 'Could not read everything. The progress shown may be incomplete.';
    await push({ workItems, workItemsInbox: { loaded: true, readNotice, goals: [{ ...goal, unknown: true, readOnly: true }], requests: [] } });
    assert.equal(await save.isDisabled(), true, 'readFailureKeepsGoalDraftReadOnly: an unreadable goal cannot submit an open editor');
    assert.equal(await description.inputValue(), 'Keep this draft');
    assert.equal(await page.locator('[data-work-items-review]').getByText(readNotice, { exact: true }).count(), 1);
  }),
  fixture(async function missingDestinationWithoutChoices(page, push, language) {
    const zh = language === 'zh';
    const goal = { goal: 'goal', title: 'Goal without a destination', requirements: [], tasks: [], targetChoices: [] };
    const workItems = { context: '1', items: [{ id: 'goal', kind: 'goal', locations: [] }], error: null, detail: null };
    const workItemsInbox = { loaded: true, goals: [goal], requests: [{ kind: 'setTarget', goal: 'goal', item: 'goal', answerable: false }] };
    await push({ workItems, workItemsInbox });
    const card = page.locator('[data-goal-card]');
    assert.equal(await card.getByRole('button', { name: zh ? '选择交付去向' : 'Choose where to deliver' }).count(), 0,
      'missingDestinationWithoutChoices: no picker action when no destination exists');
    const words = zh ? '当前没有可选的交付去向，请打开项目的主设计后再查看。'
      : 'No delivery destination is available; open the project’s main design and check again.';
    assert.equal(await card.getByText(words, { exact: true }).count(), 1);
    await push({ workItems: { ...workItems, detail: { id: 'goal', definition: { kind: 'goal', title: goal.title },
      locations: [], events: [] } }, workItemsInbox });
    assert.equal(await page.locator('#work-item-missing-destination').count(), 0);
  }),
]);
for (const result of reviewFollowup) if (result.status === 'rejected') console.error(result.reason);
assert.ok(reviewFollowup.every(result => result.status === 'fulfilled'));

await fixture(async function acceptAndDeliverOnce(page, push, language, strings) {
  await page.setViewportSize({ width: 1024, height: 720 });
  const goal = { goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', requirements: [], tasks: [],
    outcome: { kind: 'closed' }, target: { name: 'private-destination', tip: 'target-tip' }, designPath: 'Bracket.sc' };
  const pin = { reference: 'refs/heads/task/bracket', tip: goal.seen };
  const workItems = { context: '1', items: [], detail: { id: goal.goal, definition: { kind: 'goal', title: goal.title },
    locations: [pin], editTarget: pin, events: [] } };
  const inbox = { loaded: true, generation: 9, goals: [goal], requests: [] };
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page' });
  const entry = page.getByRole('button', { name: language === 'zh' ? '去验收' : 'Review delivery', exact: true });
  assert.equal(await entry.count(), 1, 'acceptAndDeliverOnce: a ready goal has one delivery review entry');
  await entry.click();
  const sent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_goal_accept_review').at(-1));
  const shell = page.locator('[data-work-items-review]');
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page',
    workItemsGoal: { ...sent, status: 'failed', error: { refusal: 'choose_each_file', situation: 'foreign_changes' } } });
  assert.equal(await shell.getByText(strings.workItemsAcceptDestinationChanged, { exact: true }).count(), 1);
  assert.equal(await shell.getByText(strings.workItemsAcceptStopped, { exact: true }).count(), 0,
    'acceptAndDeliverOnce: a page that could not open a review never claims a reason was recorded');
  assert.equal(await shell.getByRole('button', { name: strings.workItemsManualHandBack }).count(), 0,
    'acceptAndDeliverOnce: with no bound assistant session there is no hand-back action');
  const doItMyself = shell.getByRole('button', { name: strings.workItemsManualUpdate });
  assert.equal(await doItMyself.count(), 1,
    'acceptAndDeliverOnce: the conflict still offers the manual step that brings the destination in');
  await doItMyself.click();
  const manualUpdate = page.locator('[data-work-items-review]');
  assert.equal(await manualUpdate.getByText(strings.workItemsManualUpdate, { exact: true }).count(), 1,
    'acceptAndDeliverOnce: the manual entry opens its own review');
  assert.equal(await page.evaluate(() => window.messages.some(message => message.type === 'ticket_work_items_resume_goal')), false);
  await manualUpdate.getByRole('button', { name: strings.workItemsManualBack }).click();
  await entry.click();
  const reopened = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_goal_accept_review').at(-1));
  const review = { id: 'frozen', item: goal.goal, tip: goal.seen, title: goal.title, mainDestination: true, destinationTip: 'target-tip',
    canAccept: true, rows: [{ id: 'measured', title: 'Maximum width', verdict: 'pass', manual: false },
      { id: 'manual', title: 'Inspect finish', verdict: 'uncovered', manual: true }] };
  const shown = { workItems, workItemsInbox: inbox, workItemsGoalPage: 'page',
    workItemsGoal: { ...reopened, operation: 'accept_review', status: 'acceptance_ready', review } };
  await push(shown);
  const submit = shell.getByRole('button', { name: strings.workItemsAcceptDeliver, exact: true });
  assert.equal(await submit.isDisabled(), true);
  await shell.getByRole('checkbox', { name: 'Inspect finish', exact: true }).check();
  assert.equal(await shell.getByText(strings.workItemsAcceptAppChecks, { exact: true }).count(), 1);
  assert.equal(await shell.getByText(strings.workItemsAcceptManualChecks, { exact: true }).count(), 1);
  assert.match(await shell.innerText(), new RegExp(strings.workItemsAcceptMain));
  assert.doesNotMatch(await shell.innerText(), /private-destination|target-tip|goal-tip/);
  await push({ ...shown, workItemsInbox: { ...inbox, refreshing: true } });
  assert.equal(await shell.getByRole('checkbox', { name: 'Inspect finish' }).isChecked(), true);
  await push({ ...shown, workItemsInbox: { ...inbox, goals: [{ ...goal, target: { ...goal.target, tip: 'new-target' } }] } });
  assert.equal(await submit.isDisabled(), true);
  assert.equal(await shell.getByRole('checkbox', { name: 'Inspect finish' }).isChecked(), false);
  await push({ ...shown, workItemsGoal: { ...shown.workItemsGoal, review: { ...review, id: 'renewed', mainDestination: false, designName: 'Variant B' } } });
  assert.match(await shell.innerText(), /Variant B/);
  await shell.getByRole('checkbox', { name: 'Inspect finish', exact: true }).check();
  assert.equal(await submit.isDisabled(), false);
  await submit.click();
  const action = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_accept_deliver'));
  assert.deepEqual(action.checked, ['manual']);
  assert.equal(action.review, 'renewed');
  assert.equal(await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_accept_deliver').length), 1);
});

await fixture(async function deliveryWhyAndUndo(page, push, language, words) {
  const zh = language === 'zh';
  const goal = { goal: 'delivered-goal', title: 'Ship the bracket', target: { name: 'main' }, requirements: [], tasks: [],
    outcome: { kind: 'delivered', actor: 'Alice', at: '2026-12-13T00:00:00Z', delivery: {
      commit: 'private-commit', path: 'private/receipt', target: 'refs/heads/main', tip: 'private-tip',
      designName: 'Bracket', designPath: 'private/Bracket.sc', evidence: { reviewer: 'Alice', rows: [
        { title: 'Keep it light', kind: 'measured', measured: 42 },
        { title: 'Mounting face', kind: 'waived' },
        { title: 'Paint colour', kind: 'unchecked' },
      ] },
    } }};
  const workItems = { context: '1', items: [], detail: {
    id: goal.goal, definition: { id: goal.goal, title: goal.title, kind: 'goal' }, locations: [], events: [],
  } };
  const input = { workItems, workItemsGoalPage: 'page', workItemsInbox: { loaded: true, goals: [goal], requests: [] } };
  await push(input);
  const delivery = page.locator('[data-goal-step="delivery"]');
  assert.match(await delivery.innerText(), /42 mm³/, 'deliveryWhyAndUndo: display the recorded measurement beside the result');
  assert.equal(await delivery.getByText(words.workItemsDeliveryWaiverUnavailable, { exact: false }).count(), 1);
  assert.match(await delivery.innerText(), zh ? /未检查/ : /Not checked/);
  assert.doesNotMatch(await delivery.innerText(), /private-|refs\/heads/);
  assert.equal(await delivery.getByRole('button', { name: zh ? '查看交付的模型' : 'View delivered model' }).count(), 1);
  assert.equal(await delivery.getByRole('button', { name: zh ? '撤销这次交付' : 'Undo this delivery' }).count(), 1);
  const pinned = goal.outcome.delivery;
  await delivery.getByRole('button', { name: words.workItemsDeliveryUndoThis }).click();
  const message = async type => {
    await page.waitForFunction(type => window.messages.some(message => message.type === type), type);
    return page.evaluate(type => window.messages.find(message => message.type === type), type);
  };
  const targets = await message('ticket_work_items_history_targets');
  const listed = { ...workItems, detail: { ...workItems.detail,
    historyTargets: { status: 'ready', branches: [{ reference: pinned.target, tip: pinned.tip }] } } };
  await push({ ...input, workItems: listed, answered: [{ ask: targets.ask, n: 1, ok: true }] });
  const read = await message('ticket_work_items_history_read');
  assert.equal(read.target, pinned.target);
  assert.equal(read.tip, pinned.tip);
  const history = { ...read, status: 'receipts', generation: 'native-history', receipts: [
    { commit: 'another-delivery', path: 'private/another' },
    { commit: pinned.commit, path: pinned.path, target: 'private-parent', actor: 'Alice', present: true, undone: false },
  ] };
  const ready = { ...input, workItems: { ...listed, history }, answered: [{ ask: read.ask, n: 2, ok: true }] };
  await push(ready);
  const undo = await message('ticket_work_items_delivery_change_preview');
  assert.equal(undo.generation, history.generation);
  assert.equal(undo.commit, pinned.commit);
  assert.equal(undo.receiptPath, pinned.path);
  const key = { page: undo.page, context: undo.context, item: undo.item, tip: undo.tip };
  await push({ ...ready, workItemsDeliveryChange: { ...key, operation: 'delivery_preview', request: undo.request,
    status: 'delivery_ready', review: { ...key, id: 'native-review', generation: history.generation, operation: 'undo',
      target: pinned.target, commit: pinned.commit, receiptPath: pinned.path,
      parents: [{ number: 1, commit: 'private-parent' }, { number: 2, commit: 'private-second' }], paths: [] } } });
  const dialog = page.locator('[data-work-items-review]');
  assert.doesNotMatch(await dialog.innerText(), /private-|refs\/heads/);
  assert.equal((await dialog.innerText()).includes('restore-sentinel-7719'), false,
    'deliveryWhyAndUndo: the restore path stays inside the details');
  // Two earlier versions default to the version before delivery, and the whole undo is done from
  // the page with Tab and Enter only.
  await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  const reach = async locator => {
    for (let index = 0; index < 120; index += 1) {
      await page.keyboard.press('Tab');
      if (await locator.evaluate(node => node === document.activeElement)) return true;
    }
    return false;
  };
  const parentChoice = dialog.locator('input[name="undo-parent"]');
  assert.equal(await reach(parentChoice), true, 'deliveryWhyAndUndo: Tab reaches the previous-version choice');
  assert.equal(await parentChoice.isChecked(), true,
    'deliveryWhyAndUndo: two earlier versions default to the version before delivery');
  await page.keyboard.press('Enter');
  assert.equal(await parentChoice.isChecked(), true, 'deliveryWhyAndUndo: Enter keeps the version choice');
  const undoBox = dialog.getByRole('checkbox');
  assert.equal(await reach(undoBox), true, 'deliveryWhyAndUndo: Tab reaches the exclusive checkbox');
  await page.keyboard.press('Enter');
  assert.equal(await undoBox.isChecked(), true,
    'deliveryWhyAndUndo: Enter ticks the undo checkbox');
  const undoConfirm = dialog.getByRole('button', { name: words.workItemsChangeConfirmUndo });
  assert.equal(await reach(undoConfirm), true, 'deliveryWhyAndUndo: Tab reaches Confirm undo');
  await page.keyboard.press('Enter');
  const confirm = await message('ticket_work_items_delivery_change_confirm');
  await push({ ...ready, workItemsDeliveryChange: { ...key, operation: 'delivery_confirm', request: confirm.request,
    status: 'delivery_result', result: { status: 'recorded', target: pinned.target, commit: 'private-undo' } } });
  assert.match(await dialog.innerText(), zh ? /已撤销交付/ : /Delivery undone/);
  assert.match(await dialog.innerText(), zh ? /已停止|已停下/ : /Stopped/);
  assert.equal(await dialog.getByRole('button', { name: words.workItemsDeliveryContinue }).count(), 0);
  await dialog.getByRole('button', { name: words.workItemsChangeClose }).click();
  await push({ ...input, workItemsCanComment: false });
  assert.match(await delivery.innerText(), /42 mm³/);
  assert.equal(await delivery.getByRole('button', { name: zh ? '撤销这次交付' : 'Undo this delivery' }).count(), 0);
  await page.evaluate(() => { window.messages = []; });
  await delivery.getByRole('button', { name: words.workItemsDeliveryViewModel, exact: true }).click();
  const snapshotTargets = await message('ticket_work_items_history_targets');
  const signedOut = { ...input, workItemsCanComment: false };
  await push({ ...signedOut, workItems: listed, answered: [{ ask: snapshotTargets.ask, n: 3, ok: true }] });
  const snapshotRead = await message('ticket_work_items_history_read');
  const snapshotHistory = { ...ready, workItemsCanComment: false, answered: [{ ask: snapshotRead.ask, n: 4, ok: true }] };
  await push(snapshotHistory);
  const open = await message('ticket_work_items_snapshot_open');
  assert.equal(open.commit, pinned.commit);
  assert.equal(open.receiptPath, pinned.path);
  const snapshotPin = { id: 'model-inventory', context: open.context, generation: open.generation,
    item: goal.goal, commit: open.commit, receiptPath: open.receiptPath };
  const deliveredModel = { path: 'private/Bracket.sc', mode: '100644', object: 'private-object' };
  const inventory = { page: open.page, request: open.request, status: 'ready',
    view: { request: snapshotPin, models: [{ ...deliveredModel, path: 'unrelated/Bracket.sc' }, deliveredModel,
      { ...deliveredModel, path: 'snapshot-sentinel-7719/Part.sc' }], activity: [],
      notices: [{ path: 'notice-sentinel-7719/Part.sc', reason: 'json_blob_size' }] } };
  await push({ ...snapshotHistory, workItemsSnapshot: inventory });
  const selectedExactModel = await page.waitForFunction(() => window.messages.some(
    message => message.type === 'ticket_work_items_snapshot_model' && message.path === 'private/Bracket.sc'),
  null, { timeout: 1500 }).catch(() => null);
  assert.ok(selectedExactModel, 'deliveryWhyAndUndo: choose the delivered design by its exact project path');
  const model = await message('ticket_work_items_snapshot_model');
  assert.equal(model.snapshot, snapshotPin.id);
  await push({ ...snapshotHistory, workItemsSnapshot: { ...inventory, model: { status: 'ready',
    request: model.request, pin: { id: 'native-model', snapshot: snapshotPin, model: deliveredModel }, png: 'iVBORw0KGgo' } } });
  await page.getByRole('region', { name: words.workItemsDecisionCamera }).press('ArrowRight');
  const turn = await message('ticket_work_items_snapshot_camera');
  assert.equal(turn.snapshot, snapshotPin.id);
  assert.equal(turn.model, model.request);
  assert.deepEqual(turn.motion, { mode: 'orbit', dx: 24, dy: 0 });
  assert.doesNotMatch(await page.locator('body').innerText(), /private-|private\//);
});

await fixture(manualActionsRemainAvailable);

await fixture(async function actorIdsStayInTechnicalDetails(page, push, language, strings) {
  const self = { human: 'hostile-account-7719', agent: 'agent helper for hostile-account-7719' };
  const events = [
    { type: 'comment', actor: 'hostile-account-7719', text: 'mine' },
    { type: 'comment', actor: 'agent helper for hostile-account-7719', text: 'assistant' },
    { type: 'comment', actor: 'other-account-9002', text: 'other' },
    { type: 'comment', actor: 'legacy-person@example.invalid', text: 'legacy' },
  ];
  const detail = { id: 't01', definition: { kind: 'ticket', title: 'Bracket' }, locations: [], events, error: null };
  const workItems = { context: '1', items: [{ id: 't01', kind: 'ticket', title: 'Bracket', locations: [] }], detail, error: null };
  const shell = () => page.locator('body');
  await push({ workItems, workItemsSelfActor: self, workItemsCanComment: false });
  const visible = await shell().innerText();
  for (const id of ['hostile-account-7719', 'other-account-9002', 'legacy-person@example.invalid']) {
    assert.equal(visible.includes(id), false, `actorIdsStayInTechnicalDetails: ${id} stays in the details`);
  }
  const actorWords = language === 'zh'
    ? { you: '你', assistant: '助手（代你）', another: '另一个账号', account: '某个账号', notRecorded: '未记录' }
    : { you: 'You', assistant: 'The assistant, for you', another: 'Another account', account: 'An account', notRecorded: 'Not recorded' };
  const activityLines = async () => (await shell().innerText()).split('\n').map(line => line.trim());
  for (const word of [actorWords.you, actorWords.assistant, actorWords.another]) {
    assert.equal((await activityLines()).some(line => line.startsWith(`${word} · `)), true,
      `actorIdsStayInTechnicalDetails: ${word} names the actor`);
  }
  const details = page.getByRole('button', { name: strings.workItemsTechnicalDetails }).first();
  await details.click();
  assert.equal((await shell().innerText()).includes('hostile-account-7719'), true,
    'actorIdsStayInTechnicalDetails: the raw account id is copyable in the details');
  await push({ workItems, workItemsSelfActor: null, workItemsCanComment: false });
  assert.equal((await activityLines()).some(line => line.startsWith(`${actorWords.account} · `)), true,
    'actorIdsStayInTechnicalDetails: signed out names an account, never an id');
});

await fixture(async function aDeliveredGoalKeepsNewWorkAvailable(page, push, language, strings) {
  const goal = { goal: 'goal', seen: 'goal-tip', title: 'Delivered goal', requirements: [], tasks: [],
    outcome: { kind: 'delivered', actor: 'someone', at: 0 } };
  await push({ workItems: { context: '1', items: [], detail: null, error: null,
      createBase: { reference: 'refs/heads/main', tip: 'main-tip' } },
    workItemsInbox: { loaded: true, generation: 2, goals: [goal], requests: [] },
    workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }], workItemsCanComment: true });
  const create = page.getByRole('button', { name: strings.workItemsGoalNew, exact: true });
  assert.equal(await create.count(), 1,
    'aDeliveredGoalKeepsNewWorkAvailable: a destination that already holds a delivered goal still offers New goal');
  assert.equal(await create.isEnabled(), true,
    'aDeliveredGoalKeepsNewWorkAvailable: New goal stays usable after the first delivery');
});

await fixture(async function noTechnicalTextOutsideDisclosure(page, push, language, strings) {
  const hostile = ['refs/heads/hostile-branch-7719', 'deadbeefcafe7719', '/private/hostile/path-7719'];
  const comparison = { id: 'cmp', item: 'bracket', sourceRef: hostile[0], sourceTip: hostile[1],
    targetRef: 'refs/heads/hostile-target-7719', targetTip: hostile[1], base: hostile[1],
    conflicts: [], choicesLocked: false, candidate: null, published: false, formalDelivery: false, deliveryBlocked: false };
  const detail = { id: 'bracket', definition: { kind: 'ticket', title: 'Bracket' }, locations: [],
    events: [{ type: 'comment', actor: 'hostile-account-7719', text: 'a note' }], error: null };
  await push({ workItems: { context: '1', items: [{ id: 'bracket', kind: 'ticket', title: 'Bracket', locations: [] }],
      detail, comparison, error: null },
    workItemsSelfActor: { human: 'me', agent: null } });
  const body = async () => page.locator('body').innerText();
  for (const value of [...hostile, 'hostile-target-7719', 'hostile-account-7719']) {
    assert.equal((await body()).includes(value), false,
      `noTechnicalTextOutsideDisclosure: ${value} stays inside the technical details`);
  }
  const details = page.getByRole('button', { name: strings.workItemsTechnicalDetails });
  assert.equal(await details.count() > 0, true, 'noTechnicalTextOutsideDisclosure: technical details are present');
  for (let index = 0; index < await details.count(); index += 1) await details.nth(index).click();
  const copy = page.getByRole('button', { name: strings.workItemsTechnicalCopy });
  assert.equal(await copy.count() > 0, true, 'noTechnicalTextOutsideDisclosure: the open details offer Copy');
  for (let index = 0; index < await copy.count(); index += 1) await copy.nth(index).click();
  const copied = await page.evaluate(() => window.messages.filter(message => message.type === 'copy'));
  assert.equal(copied.some(message => message.text.includes(hostile[0])), true,
    'noTechnicalTextOutsideDisclosure: Copy carries the technical value');
});

async function openAcceptance(page, push, strings, review) {
  const goal = { goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', requirements: [], tasks: [],
    outcome: { kind: 'closed' }, target: { name: 'main', tip: 'target-tip' }, designPath: 'Bracket.sc' };
  const pin = { reference: 'refs/heads/task/bracket', tip: 'goal-tip' };
  const workItems = { context: '1', items: [], error: null, detail: { id: 'bracket',
    definition: { kind: 'goal', title: 'Finish the bracket' }, locations: [pin], editTarget: pin, events: [] } };
  const inbox = { loaded: true, generation: 9, goals: [goal], requests: [] };
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page' });
  await page.getByRole('button', { name: strings.workItemsAcceptReview, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_goal_accept_review').at(-1));
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'page',
    workItemsGoal: { ...sent, operation: 'accept_review', status: 'acceptance_ready', review } });
  return page.locator('[data-work-items-review]');
}

await fixture(async function oneVisiblePrimaryAt1024x720(page, push, language, strings) {
  await page.setViewportSize({ width: 1024, height: 720 });
  const rows = Array.from({ length: 24 }, (_, index) => ({
    id: `row-${index}`, title: `Inspect detail ${index}`, verdict: 'uncovered', manual: true,
  }));
  const review = { id: 'frozen', item: 'bracket', tip: 'goal-tip', title: 'Finish the bracket',
    mainDestination: true, destinationTip: 'target-tip', canAccept: true, rows };
  const shell = await openAcceptance(page, push, strings, review);
  const primary = shell.locator('button[type=submit]');
  assert.equal(await primary.count(), 1, 'oneVisiblePrimaryAt1024x720: exactly one primary action');
  await page.mouse.move(512, 420);
  await page.mouse.wheel(0, 6000);
  const box = await primary.boundingBox();
  assert.equal(!!box && box.y + box.height > 720 * 0.6, true,
    'oneVisiblePrimaryAt1024x720: the primary stays in view at the bottom');
  assert.equal(!!box && box.x + box.width > 1024 * 0.45, true,
    'oneVisiblePrimaryAt1024x720: the primary stays at the bottom-right');
  assert.equal(!!box && box.x >= 0 && box.y >= 0 && box.x + box.width <= 1024 && box.y + box.height <= 720, true,
    'oneVisiblePrimaryAt1024x720: the whole primary stays inside the viewport');
});

await fixture(async function goalJourneyByWheelTabEnter(page, push, language, strings) {
  await page.setViewportSize({ width: 1024, height: 720 });
  const rows = Array.from({ length: 24 }, (_, index) => ({
    id: `row-${index}`, title: `Inspect detail ${index}`, verdict: 'pass', manual: false,
  }));
  const manual = { id: 'finish', title: 'Inspect finish', verdict: 'uncovered', manual: true };
  const review = { id: 'frozen', item: 'bracket', tip: 'goal-tip', title: 'Finish the bracket',
    mainDestination: true, destinationTip: 'target-tip', canAccept: true, rows: [...rows, manual] };
  let shell = await openAcceptance(page, push, strings, review);
  // Backing out before submitting writes nothing.
  await page.keyboard.press('Escape');
  assert.equal(await page.evaluate(() => window.messages.some(message =>
    message.type === 'ticket_work_items_accept_deliver' || message.type === 'ticket_work_items_accept_later')),
    false, 'goalJourneyByWheelTabEnter: Escape before submitting writes nothing');
  shell = await openAcceptance(page, push, strings, review);
  await page.mouse.move(512, 360);
  await page.mouse.wheel(0, 4000);
  const manualRow = shell.getByRole('checkbox', { name: 'Inspect finish', exact: true });
  await manualRow.focus();
  await page.keyboard.press('Enter');
  assert.equal(await manualRow.isChecked(), true, 'goalJourneyByWheelTabEnter: Enter ticks the manual row');
  const primary = shell.locator('button[type=submit]');
  let reached = false;
  for (let step = 0; step < 40 && !reached; step += 1) {
    await page.keyboard.press('Tab');
    reached = await page.evaluate(() => document.activeElement?.getAttribute('type') === 'submit'
      && document.activeElement?.closest('[data-work-items-review]') !== null);
  }
  assert.equal(reached, true, 'goalJourneyByWheelTabEnter: Tab reaches the one primary action');
  await page.keyboard.press('Enter');
  const submitted = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_accept_deliver'));
  assert.equal(!!submitted, true, 'goalJourneyByWheelTabEnter: Enter submits the reviewed action');
  await page.keyboard.press('Escape');
  const focused = await page.evaluate(() => document.activeElement?.textContent ?? '');
  assert.equal(focused.includes(strings.workItemsAcceptReview), true,
    'goalJourneyByWheelTabEnter: Back returns focus to the review entry');
});

await fixture(async function readFailureShowsOnlyTheReadFailure(page, push, language, strings) {
  const error = { situation: 'slow', action: 'retry_read', summary: 'Reading the project took too long.',
    next: 'Try again.', details: 'the history read reached its budget' };
  const goal = { goal: 'bracket', seen: 'goal-tip', title: 'Finish the bracket', requirements: [], tasks: [] };
  await push({ workItems: { context: '1', items: [], error: null, detail: null }, workItemsCanComment: true,
    workItemsInbox: { loaded: true, generation: 2, goals: [goal], requests: [] },
    workItemsUnrecorded: { paths: [], manual: [], inspect: null, error, recovered: null } });
  const body = page.locator('body');
  assert.equal(await body.getByText(strings.workItemsRecordUnrecordedTitle, { exact: true }).count(), 0,
    'readFailureShowsOnlyTheReadFailure: a failed read does not claim saved changes are unrecorded');
  assert.equal(await body.getByText(error.summary, { exact: true }).count(), 1,
    'readFailureShowsOnlyTheReadFailure: the read failure itself is shown');
});

await fixture(async function anUnappliedChangeIsSettledWithOneNotice(page, push, language) {
  const notice = language === 'zh'
    ? '一次被中断的更改没有应用。没有更改任何内容，你可以重新执行。'
    : 'A change that was interrupted was not applied. Nothing was changed; you can do it again.';
  await push({ workItems: { context: '1', items: [], detail: null, error: null }, workItemsCanComment: true,
    workItemsUnrecorded: { paths: [], manual: [], inspect: null, error: null,
      recovered: { completed: false, undone: false, notApplied: true } } });
  assert.equal(await page.locator('body').getByText(notice, { exact: true }).count(), 1,
    'anUnappliedChangeIsSettledWithOneNotice: a settled publication that never wrote says so once');
});

await fixture(async function stalledChoiceOffersContinue(page, push, language, strings) {
  const goal = { goal: 'bracket', title: 'Bracket', session: 1, assistantAvailable: true,
    requirements: [], tasks: [], satisfied: true };
  const inbox = { loaded: true, generation: 3, humanControlsReady: true, continuationStalled: true,
    goals: [goal], requests: [] };
  const workItems = { context: '1', items: [{ id: 'bracket', title: 'Bracket', kind: 'goal', locations: [] }],
    detail: { id: 'bracket', definition: { title: 'Bracket', kind: 'goal' }, locations: [], events: [] } };
  await push({ workItems, workItemsInbox: inbox, workItemsGoalPage: 'stalled-page' });
  const text = await page.locator('[data-goal-flow]').innerText();
  assert.ok(text.includes(strings.workItemsGoalStopped),
    'stalledChoiceOffersContinue: the goal shows Stopped');
  assert.ok(text.includes(strings.workItemsGoalContinueMissed),
    'stalledChoiceOffersContinue: the page says the assistant did not pick the choice up');
  await page.getByRole('button', { name: strings.workItemsGoalContinue, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.filter(message =>
    message.type === 'ticket_work_items_continue_goal').at(-1));
  assert.equal(sent.goal, 'bracket', 'stalledChoiceOffersContinue: the action starts one continuation');
});
