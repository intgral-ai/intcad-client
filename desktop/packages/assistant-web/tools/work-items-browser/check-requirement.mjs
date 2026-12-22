import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function newGoalHasNoKindPicker(page, push, language) {
  const zh = language === 'zh';
  const initial = {
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [] },
    workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }],
  };
  await push(initial);
  await page.evaluate(() => Object.defineProperty(crypto, 'randomUUID', { value: undefined }));
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  assert.equal(await page.locator('#work-item-kind').count(), 0);
  const handoff = page.getByRole('button', { name: zh ? '交给助手' : 'Hand to the assistant', exact: true });
  assert.equal(await handoff.count(), 1, `newGoalHasNoKindPicker (${language}): the goal form hands off to the Assistant`);
  await page.locator('#work-item-title').fill('Improve the bracket');
  await page.locator('#work-item-goal-requirements').fill('Keep the mounting holes\nCheck the finish');
  await handoff.click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(sent.draft.design, 'Box.sc');
  assert.deepEqual(sent.draft.requirements, ['Keep the mounting holes', 'Check the finish']);
  const goal = { goal: 'goal', seen: 'confirmed', designPath: 'Box.sc', title: 'Improve the bracket', requirements: [], tasks: [] };
  const inbox = { ...initial.workItemsInbox, generation: 2, goals: [goal] };
  await push({ ...initial, workItemsInbox: inbox,
    workItems: { ...initial.workItems, definitionReceipt: { request: sent.request, operation: 'create', status: 'recorded', item: 'goal' } } });
  const resumed = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_resume_goal'));
  assert.equal(resumed.generation, 2);
  assert.equal(resumed.seen, 'confirmed');
  assert.equal(resumed.goal, 'goal');
  assert.equal(await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_delegate_goal').length), 1);
  await push({ ...initial, workItemsInbox: { ...inbox, generation: 3, goals: [{ ...goal, seen: 'edited' }] } });
  await page.getByRole('button', { name: zh ? '打开助手' : 'Open Assistant', exact: true }).click();
  assert.equal(await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_resume_goal').at(-1).seen), 'edited');
  console.log(`newGoalHasNoKindPicker (${language}): passed`);
});

await fixture(async function newGoalRequirementsCarryTheirLimits(page, push, language, strings) {
  const zh = language === 'zh';
  const name = `newGoalRequirementsCarryTheirLimits (${language})`;
  const words = { type: strings.workItemsInboxCheckType, manual: strings.workItemsInboxManual, volume: strings.workItemsInboxVolume,
    envelope: strings.workItemsInboxEnvelope, units: strings.workItemsInboxUnits, design: strings.workItemsHandoffDesign,
    axisX: strings.workItemsInboxAxisX, axisY: strings.workItemsInboxAxisY, axisZ: strings.workItemsInboxAxisZ };
  const designs = [{ path: 'Box.sc', name: 'Box' }, { path: 'Other.sc', name: 'Other' }];
  await push({
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [], designs, words },
    workItemsDelegationDesigns: designs,
  });
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  // The GOAL still has no kind to pick; only each requirement says how it is checked.
  assert.equal(await page.locator('#work-item-kind').count(), 0, `${name}: the goal has no kind picker`);
  const handoff = page.getByRole('button', { name: zh ? '交给助手' : 'Hand to the assistant', exact: true });
  await page.locator('#work-item-title').fill('Make the box fit the pocket');
  const rows = page.locator('[data-work-items-handoff-requirement]');
  assert.equal(await rows.count(), 0, `${name}: no requirement, no row`);
  const list = page.locator('#work-item-goal-requirements');
  await list.fill('Volume at most 20,000 cubic millimeters\nFits in 20 x 30 x 35 mm\nKeep the corners sharp');
  assert.equal(await rows.count(), 3, `${name}: one row for each requirement`);
  for (const at of [0, 1, 2]) {
    const type = rows.nth(at).getByLabel(words.type, { exact: true });
    assert.equal(await type.inputValue(), 'manual', `${name}: a requirement starts as plain text the person checks`);
    assert.deepEqual(await type.locator('option').evaluateAll(options => options.map(option => option.value)),
      ['manual', 'volume', 'envelope'], `${name}: each requirement offers the three kinds`);
    assert.deepEqual(await type.locator('option').allInnerTexts(), [words.manual, words.volume, words.envelope]);
  }
  assert.equal(await handoff.isDisabled(), false, `${name}: plain requirements can be handed over as they are`);

  // A maximum volume: refused plainly until it is a positive number.
  const volume = rows.nth(0);
  const volumeWrong = zh ? '请输入大于 0 的最大体积。' : 'Enter a maximum volume greater than zero.';
  await volume.getByLabel(words.type, { exact: true }).selectOption('volume');
  assert.equal(await volume.getByLabel(words.design, { exact: true }).count(), 0,
    `${name}: the limit applies to the goal's design, so the row asks for none`);
  for (const wrong of ['', '0', '-5']) {
    await volume.getByLabel(words.volume, { exact: true }).fill(wrong);
    assert.equal(await volume.getByRole('alert').innerText(), volumeWrong, `${name}: "${wrong}" is refused in plain words`);
    assert.equal(await handoff.isDisabled(), true, `${name}: "${wrong}" cannot be handed over`);
  }
  const tooLarge = zh ? '这个上限超出了 Intcad 能检查的范围，请输入更小的值。' : 'That limit is larger than Intcad can check. Enter a smaller one.';
  await volume.getByLabel(words.volume, { exact: true }).fill('1e13');
  assert.equal(await volume.getByRole('alert').innerText(), tooLarge);
  await volume.getByLabel(words.units, { exact: true }).selectOption('cm');
  await volume.getByLabel(words.volume, { exact: true }).fill('20');
  assert.equal(await volume.getByRole('alert').count(), 0);

  // Maximum dimensions: all three, each positive.
  const envelope = rows.nth(1);
  const envelopeWrong = zh ? '请输入三个方向的最大尺寸，每个都必须大于 0。' : 'Enter all three maximum dimensions, each greater than zero.';
  await envelope.getByLabel(words.type, { exact: true }).selectOption('envelope');
  await envelope.getByLabel(words.axisX, { exact: true }).fill('20');
  await envelope.getByLabel(words.axisY, { exact: true }).fill('30');
  assert.equal(await envelope.getByRole('alert').innerText(), envelopeWrong, `${name}: a missing dimension is refused in plain words`);
  assert.equal(await handoff.isDisabled(), true);
  await envelope.getByLabel(words.axisZ, { exact: true }).fill('0');
  assert.equal(await envelope.getByRole('alert').innerText(), envelopeWrong, `${name}: a zero dimension is refused in plain words`);
  await envelope.getByLabel(words.axisZ, { exact: true }).fill('35');
  assert.equal(await envelope.getByRole('alert').count(), 0);
  assert.equal(await handoff.isDisabled(), false);

  // Editing the list keeps each limit with its own words.
  await list.fill('Use aluminium\nVolume at most 20,000 cubic millimeters\nFits in 20 x 30 x 35 mm\nKeep the corners sharp');
  assert.deepEqual(await rows.evaluateAll(nodes => nodes.map(node => node.querySelector('select').value)),
    ['manual', 'volume', 'envelope', 'manual'], `${name}: a new line does not take another requirement's limit`);
  await list.fill('Volume at most 20,000 cubic millimeters\nFits in 20 x 30 x 35 mm\nKeep the corners sharp');
  assert.deepEqual(await rows.evaluateAll(nodes => nodes.map(node => node.querySelector('select').value)),
    ['volume', 'envelope', 'manual']);

  await page.locator('#work-item-goal-design').selectOption('Other.sc');
  await page.locator('#work-item-goal-design').selectOption('Box.sc');
  await handoff.click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(sent.draft.design, 'Box.sc');
  assert.deepEqual(sent.draft.requirements, [
    { text: 'Volume at most 20,000 cubic millimeters', constraint: { kind: 'volume', design: 'Box.sc', max_mm3: 20000 } },
    { text: 'Fits in 20 x 30 x 35 mm', constraint: { kind: 'envelope', design: 'Box.sc', max_mm: [20, 30, 35] } },
    'Keep the corners sharp',
  ], `${name}: the hand-off carries each limit beside the person's own words`);
  console.log(`${name}: passed`);
});

await fixture(async function editedRequirementListNeverMovesALimit(page, push, language, strings) {
  const zh = language === 'zh';
  const name = `editedRequirementListNeverMovesALimit (${language})`;
  const words = { type: strings.workItemsInboxCheckType, manual: strings.workItemsInboxManual, volume: strings.workItemsInboxVolume,
    envelope: strings.workItemsInboxEnvelope, units: strings.workItemsInboxUnits, design: strings.workItemsHandoffDesign,
    axisX: strings.workItemsInboxAxisX, axisY: strings.workItemsInboxAxisY, axisZ: strings.workItemsInboxAxisZ };
  const designs = [{ path: 'Box.sc', name: 'Box' }];
  await push({
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [], designs, words },
    workItemsDelegationDesigns: designs,
  });
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  const handoff = page.getByRole('button', { name: strings.workItemsHandoffSubmit, exact: true });
  await page.locator('#work-item-title').fill('Make the box fit the pocket');
  const list = page.locator('#work-item-goal-requirements');
  const rows = page.locator('[data-work-items-handoff-requirement]');
  const kinds = () => rows.evaluateAll(nodes => nodes.map(node => node.querySelector('select').value));
  const cleared = page.getByText(zh ? '已清除你改动过的要求的上限，请重新设置。'
    : 'The limits of the requirements you changed were cleared. Set them again.', { exact: true });
  const setVolume = async (at, value) => {
    await rows.nth(at).getByLabel(words.type, { exact: true }).selectOption('volume');
    await rows.nth(at).getByLabel(words.volume, { exact: true }).fill(value);
  };

  // Ordinary typing inside one line keeps that line's limit.
  await list.fill('Volume under 20000\nKeep the corners sharp');
  await setVolume(0, '20000');
  await list.evaluate(node => { node.focus(); node.setSelectionRange('Volume '.length, 'Volume under'.length); });
  await page.keyboard.type('at most');
  assert.equal(await list.inputValue(), 'Volume at most 20000\nKeep the corners sharp');
  assert.deepEqual(await kinds(), ['volume', 'manual'], `${name}: an edit inside one line keeps its limit`);
  assert.equal(await rows.nth(0).getByLabel(words.volume, { exact: true }).inputValue(), '20000');
  assert.equal(await cleared.count(), 0, `${name}: nothing was cleared, so nothing is said`);

  // Select all and paste the two lines the other way round: the limit must not follow position.
  await list.fill('Keep the corners sharp\nVolume at most 20,000 cubic millimeters');
  assert.deepEqual(await kinds(), ['manual', 'manual'], `${name}: a limit never moves onto other words`);
  assert.equal(await cleared.count(), 1, `${name}: the person is told the limits were cleared`);
  assert.equal(await handoff.isDisabled(), false);
  // Setting a limit again answers the notice.
  await setVolume(1, '20000');
  assert.equal(await cleared.count(), 0, `${name}: setting a limit removes the notice`);

  // A revised list of the same length replaces every changed line's limit.
  await rows.nth(0).getByLabel(words.type, { exact: true }).selectOption('envelope');
  for (const [axis, value] of [[words.axisX, '1'], [words.axisY, '2'], [words.axisZ, '3']]) {
    await rows.nth(0).getByLabel(axis, { exact: true }).fill(value);
  }
  await list.fill('Keep the corners sharp\nVolume at most 20,000 cubic millimeters\nStays put');
  await list.fill('Weighs little\nLooks good\nStays put');
  assert.deepEqual(await kinds(), ['manual', 'manual', 'manual'], `${name}: a same-length replacement clears the changed lines`);
  assert.equal(await cleared.count(), 1);
  // Going on typing in a line whose limit was cleared keeps the notice in view.
  await list.fill('Weighs very little\nLooks good\nStays put');
  assert.equal(await cleared.count(), 1, `${name}: the notice stays while the person finishes the changed line`);
  // Editing another line without clearing anything removes it.
  await list.fill('Weighs very little\nLooks good\nStays put here');
  assert.equal(await cleared.count(), 0, `${name}: an edit elsewhere that clears nothing removes the notice`);
  await list.fill('Weighs very little\nLooks good');

  // Splitting a line clears it; so does joining two.
  await setVolume(0, '7');
  await list.fill('Weighs very\nlittle\nLooks good');
  assert.deepEqual(await kinds(), ['manual', 'manual', 'manual'], `${name}: a split line starts again as plain text`);
  assert.equal(await cleared.count(), 1);
  await setVolume(1, '9');
  assert.equal(await cleared.count(), 0);
  await list.fill('Weighs very little\nLooks good');
  assert.deepEqual(await kinds(), ['manual', 'manual'], `${name}: joined lines start again as plain text`);
  assert.equal(await cleared.count(), 1);
  // An unchanged line keeps its limit through all of it.
  await setVolume(1, '11');
  await list.fill('First\nWeighs very little\nLooks good');
  assert.deepEqual(await kinds(), ['manual', 'manual', 'volume']);
  assert.equal(await cleared.count(), 0);

  // Larger units are converted exactly: 0.57 cm is 5.7 mm, not 5.699999999999999.
  await list.fill('Fits the pocket\nIs small');
  await rows.nth(0).getByLabel(words.type, { exact: true }).selectOption('envelope');
  await rows.nth(0).getByLabel(words.units, { exact: true }).selectOption('cm');
  for (const [axis, value] of [[words.axisX, '0.57'], [words.axisY, '1.1'], [words.axisZ, '2.3']]) {
    await rows.nth(0).getByLabel(axis, { exact: true }).fill(value);
  }
  await rows.nth(1).getByLabel(words.type, { exact: true }).selectOption('volume');
  await rows.nth(1).getByLabel(words.units, { exact: true }).selectOption('cm');
  await rows.nth(1).getByLabel(words.volume, { exact: true }).fill('4.35');
  await handoff.click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.deepEqual(sent.draft.requirements, [
    { text: 'Fits the pocket', constraint: { kind: 'envelope', design: 'Box.sc', max_mm: [5.7, 11, 23] } },
    { text: 'Is small', constraint: { kind: 'volume', design: 'Box.sc', max_mm3: 4350 } },
  ], `${name}: converted limits are stored as the person meant them`);
  console.log(`${name}: passed`);
});

await fixture(async function replacedRequirementLineLosesItsLimit(page, push, language, strings) {
  const zh = language === 'zh';
  const name = `replacedRequirementLineLosesItsLimit (${language})`;
  const words = { type: strings.workItemsInboxCheckType, manual: strings.workItemsInboxManual, volume: strings.workItemsInboxVolume,
    envelope: strings.workItemsInboxEnvelope, units: strings.workItemsInboxUnits, design: strings.workItemsHandoffDesign,
    axisX: strings.workItemsInboxAxisX, axisY: strings.workItemsInboxAxisY, axisZ: strings.workItemsInboxAxisZ };
  const designs = [{ path: 'Box.sc', name: 'Box' }];
  await push({
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [], designs, words },
    workItemsDelegationDesigns: designs,
  });
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  await page.locator('#work-item-title').fill('Make the box fit the pocket');
  const list = page.locator('#work-item-goal-requirements');
  const rows = page.locator('[data-work-items-handoff-requirement]');
  const kinds = () => rows.evaluateAll(nodes => nodes.map(node => node.querySelector('select').value));
  const cleared = page.getByText(strings.workItemsHandoffLimitsCleared, { exact: true });
  const second = 'Keep the corners sharp';
  // Start each case from the reviewer's line with its 20000 mm3 limit.
  const start = async () => {
    await list.fill('placeholder');
    await list.fill(`Volume at most 20000\n${second}`);
    await rows.nth(0).getByLabel(words.type, { exact: true }).selectOption('volume');
    await rows.nth(0).getByLabel(words.volume, { exact: true }).fill('20000');
    assert.deepEqual(await kinds(), ['volume', 'manual']);
    assert.equal(await cleared.count(), 0);
  };
  const select = (from, to) => list.evaluate((node, [from, to]) => { node.focus(); node.setSelectionRange(from, to); }, [from, to]);
  // What a paste does to the field: the selected range is replaced in one input of type insertFromPaste.
  const paste = (from, to, text) => list.evaluate((node, [from, to, text]) => {
    node.focus();
    node.setSelectionRange(from, to);
    node.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertFromPaste', data: text, bubbles: true, cancelable: true }));
    const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
    set.call(node, node.value.slice(0, from) + text + node.value.slice(to));
    node.setSelectionRange(from + text.length, from + text.length);
    node.dispatchEvent(new InputEvent('input', { inputType: 'insertFromPaste', data: text, bubbles: true }));
  }, [from, to, text]);
  const line = 'Volume at most 20000'.length;
  const volumeStays = async why => {
    assert.deepEqual(await kinds(), ['volume', 'manual'], `${name}: ${why}`);
    assert.equal(await rows.nth(0).getByLabel(words.volume, { exact: true }).inputValue(), '20000', `${name}: ${why}`);
    assert.equal(await cleared.count(), 0, `${name}: ${why}`);
  };
  const volumeGone = async why => {
    assert.deepEqual(await kinds(), ['manual', 'manual'], `${name}: ${why}`);
    assert.equal(await cleared.count(), 1, `${name}: ${why} (the notice shows)`);
  };

  // The whole requirement replaced by a different one, by paste.
  await start();
  await paste(0, line, 'Fits in 10 x 10 x 10 mm');
  assert.equal(await list.inputValue(), `Fits in 10 x 10 x 10 mm\n${second}`);
  await volumeGone('a pasted replacement does not inherit the old limit');
  // The same when the pasted line happens to begin like the old one.
  await start();
  await paste(0, line, 'Volume of the pocket is free');
  await volumeGone('a whole line replaced by paste is a new requirement even if it starts alike');
  // Select the line and type the new requirement over it.
  await start();
  await select(0, line);
  await page.keyboard.type('Fits in 10 x 10 x 10 mm');
  assert.equal(await list.inputValue(), `Fits in 10 x 10 x 10 mm\n${second}`);
  await volumeGone('typing over the selected line does not inherit the old limit');
  await start();
  await select(0, line);
  await page.keyboard.type('Very smooth finish');
  await volumeGone('typing over the selected line resets even when the first letter is the same');
  // Nothing of the old line survives, however the change arrived.
  await start();
  await list.fill(`Fits in 10 x 10 x 10 mm\n${second}`);
  await volumeGone('a line with nothing left of the old words is a new requirement');
  // Clear the line, then type new words.
  await start();
  await select(0, line);
  await page.keyboard.press('Backspace');
  await page.keyboard.type('Looks good');
  assert.equal(await list.inputValue(), `Looks good\n${second}`);
  await volumeGone('a cleared and retyped line starts again as plain text');

  // Edits inside the line keep its limit.
  await start();
  await select('Volume at most '.length, line);
  await page.keyboard.type('25000');
  assert.equal(await list.inputValue(), `Volume at most 25000\n${second}`);
  await volumeStays('correcting the number in the line keeps its limit');
  await start();
  await select(line, line);
  await page.keyboard.type(' in total');
  assert.equal(await list.inputValue(), `Volume at most 20000 in total\n${second}`);
  await volumeStays('appending words keeps the limit');
  await start();
  await select(line, line);
  await page.keyboard.press('Backspace');
  await page.keyboard.press('Backspace');
  await volumeStays('backspacing in the line keeps the limit');
  await start();
  await paste('Volume'.length, 'Volume'.length, ' of the part');
  assert.equal(await list.inputValue(), `Volume of the part at most 20000\n${second}`);
  await volumeStays('a paste into the middle of a line keeps the limit');
  console.log(`${name}: passed`);
});

await fixture(async function stoppedHandoffKeepsItsLimits(page, push, language, strings) {
  const words = { type: strings.workItemsInboxCheckType, manual: strings.workItemsInboxManual, volume: strings.workItemsInboxVolume,
    envelope: strings.workItemsInboxEnvelope, units: strings.workItemsInboxUnits, design: strings.workItemsHandoffDesign,
    axisX: strings.workItemsInboxAxisX, axisY: strings.workItemsInboxAxisY, axisZ: strings.workItemsInboxAxisZ };
  const designs = [{ path: 'Box.sc', name: 'Box' }, { path: 'Other.sc', name: 'Other' }];
  const requirements = [
    { text: 'Volume at most 20,000 cubic millimeters', constraint: { kind: 'volume', design: 'Other.sc', max_mm3: 20000 } },
    'Keep the corners sharp',
    { text: 'Fits in 20 x 30 x 35 mm', constraint: { kind: 'envelope', design: 'Other.sc', max_mm: [20, 30, 35] } },
  ];
  await push({
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' },
      definitionReceipt: { request: 'stopped', operation: 'create', status: 'partial', recorded: ['Volume at most 20,000 cubic millimeters'] } },
    workItemsInbox: { loaded: true, goals: [], requests: [], designs, words },
    workItemsDelegationDesigns: designs,
    workItemsDelegatedDefinitionPending: { request: 'stopped', partial: true, description: 'Make the box fit the pocket',
      design: 'Other.sc', requirements, extract: false },
  });
  await page.getByRole('button', { name: strings.workItemsHandoffFinish, exact: true }).click();
  await page.getByRole('button', { name: strings.workItemsHandoffSubmit, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(sent.request, 'stopped');
  assert.deepEqual(sent.draft.requirements, requirements,
    `stoppedHandoffKeepsItsLimits (${language}): finishing a stopped hand-off sends the same limits again`);
  console.log(`stoppedHandoffKeepsItsLimits (${language}): passed`);
});

await fixture(async function delegatedGoalEditorFoldsTechnicalDetails(page, push, language) {
  const zh = language === 'zh';
  const goal = { goal: 'private-goal', designPath: 'Box.sc', title: 'Delegated bracket', requirements: [], tasks: [] };
  const pin = { reference: 'refs/heads/task/private-goal', tip: 'private-hash' };
  await push({
    workItemsInbox: { loaded: true, goals: [goal], requests: [] },
    workItems: { context: '1', items: [], error: null,
      detail: { id: goal.goal, definition: { id: goal.goal, title: goal.title, kind: 'goal' }, editTarget: pin, locations: [pin], events: [] } },
  });
  await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
  await page.getByRole('button', { name: zh ? '修改目标描述' : 'Edit goal description', exact: true }).click();
  const form = page.locator('[data-work-items-review]');
  assert.equal(await form.locator('#work-item-description').count(), 1);
  assert.equal(await form.getByText('private-hash', { exact: true }).filter({ visible: true }).count(), 0,
    'delegatedGoalEditorFoldsTechnicalDetails: the saved revision is not shown as ordinary text');
});

await fixture(async function standaloneRequirement(page, push, language) {
  const zh = language === 'zh';
  const goal = { goal: 'goal', title: 'Goal with typed requirements', description: '', requirements: [], tasks: [] };
  const editTarget = { reference: 'refs/heads/task/goal', tip: 'goal-tip' };
  const state = {
    workItemsInbox: { loaded: true, goals: [goal], requests: [] },
    workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }],
    workItems: { context: '1', items: [], error: null,
      detail: { id: 'goal', definition: { kind: 'goal', title: goal.title }, editTarget, locations: [editTarget], events: [] } },
  };
  await push(state);
  await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
  const add = zh ? '添加一条要求' : 'Add a requirement';
  await page.getByRole('button', { name: add, exact: true }).click();
  const form = page.locator('[data-work-items-standalone-requirement]');
  await form.locator('#standalone-requirement-title').fill('Limit volume');
  await form.getByRole('checkbox').check();
  await form.locator('#standalone-requirement-max').fill('100');
  await page.locator('[data-work-items-review]').getByRole('button', { name: add, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_requirement_write'));
  assert.deepEqual(sent.draft, {
    operation: 'create', goal: 'goal', seen: 'goal-tip', title: 'Limit volume',
    constraint: { kind: 'volume', path: 'Box.sc', max_mm3: 100 },
  });
  assert.equal(await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_requirement_add').length), 0);
  console.log(`standaloneRequirement (${language}): passed`);
});

await fixture(async function partialConfirmationUpdatesBothSurfaces(page, push, language, strings) {
  const zh = language === 'zh';
  const goal = { goal: 'goal', title: 'Bracket', requirements: [], tasks: [], session: 12 };
  const request = (item, title) => ({
    item, title, goal: goal.goal, seen: `${item}-first`, kind: 'confirm', answerable: true,
    source: { kind: 'person', quote: title }, constraint: { kind: 'manual' },
  });
  const holes = request('holes', 'Keep the mounting holes');
  const finish = request('finish', 'Inspect the finish');
  const words = { confirm: strings.workItemsInboxConfirm, edit: strings.workItemsRequirementEdit, manual: strings.workItemsInboxManual,
    title: strings.workItemsRequirementTitle, type: strings.workItemsInboxCheckType, save: strings.workItemsSave,
    cancel: strings.workItemsCancel, open: strings.workItemsInboxOpen, volume: strings.workItemsInboxVolume,
    design: strings.workItemsHandoffDesign, units: strings.workItemsInboxUnits, edited: strings.workItemsInboxEdited,
    recorded: strings.workItemsInboxRecorded, partial: strings.workItemsRequirementCarryNeeded };
  const designs = [{ path: 'Box.sc', name: 'Box' }, { path: 'Other.sc', name: 'Other' }];
  const inbox = { loaded: true, humanControlsReady: true, generation: 2, goals: [goal], requests: [holes, finish], designs, words };
  const sidebar = { workItems: { context: '1', items: [], error: null, detail: null }, workItemsInbox: inbox };
  await push(sidebar);
  const cards = page.locator('[data-work-items-request]');
  assert.equal(await cards.count(), 2, 'partialConfirmationUpdatesBothSurfaces: the sidebar exposes each exact pending request');
  const confirm = zh ? '确认这条要求' : 'Confirm requirement';
  await cards.filter({ hasText: holes.title }).getByRole('button', { name: confirm, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_request_respond'));
  assert.equal(sent.seen, holes.seen);
  assert.equal(sent.response.kind, 'confirm');
  const next = { ...inbox, generation: 3, requests: [finish],
    lastResponse: { item: holes.item, goal: goal.goal, operation: 'confirm', skippedGoals: ['another-copy'] } };
  await push({ ...sidebar, workItemsInbox: next });
  assert.equal(await cards.count(), 1);
  const chat = {
    view: 'assistant', workItemsInbox: next, state: 'ready', items: [], pending: [], notes: [],
    attachments: [], loading: [], picked: { groups: [], omitted: null }, selection: { groups: [], omitted: null },
    agents: [], modes: [], models: [], missing: [], skills: [], commands: [], running: true,
    dfm: { display: 'off', selected: null }, permissions: 'ask', radius: 0,
    strings: { ...strings, turnLabel: 'Message {n}' },
  };
  await push(chat);
  assert.equal(await cards.count(), 1);
  assert.equal(await cards.getByRole('button', { name: confirm, exact: true }).count(), 1);
  await cards.getByRole('button', { name: zh ? '编辑要求' : 'Edit requirement', exact: true }).click();
  const title = cards.getByRole('textbox');
  await title.fill('Draft revision');
  await push({ ...chat, workItemsInbox: { ...next, loaded: false, refreshing: true } });
  assert.equal(await title.inputValue(), 'Draft revision');
  assert.equal(await title.evaluate(node => node === document.activeElement), true);
  await push(chat);
  await cards.getByLabel(words.type, { exact: true }).selectOption('volume');
  await cards.getByLabel(words.design, { exact: true }).selectOption('Other.sc');
  await cards.getByLabel(words.units, { exact: true }).selectOption('cm');
  await cards.getByLabel(words.volume, { exact: true }).fill('0.5');
  await cards.getByRole('button', { name: words.save, exact: true }).click();
  const edit = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_request_respond').at(-1));
  assert.deepEqual(edit.response, { kind: 'edit', title: 'Draft revision', constraint: { kind: 'volume', design: 'Other.sc', max_mm3: 500 } });
  assert.equal(edit.seen, finish.seen);
  const edited = { ...finish, seen: 'finish-edited', title: 'Draft revision', edited: true };
  await push({ ...chat, workItemsInbox: { ...next, generation: 4, requests: [edited],
    lastResponse: { item: finish.item, goal: goal.goal, operation: 'edit', submission: edit.submission } } });
  assert.equal(await cards.getByText(words.edited, { exact: true }).count(), 1);
  await cards.getByRole('button', { name: confirm, exact: true }).click();
  const confirmation = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_request_respond').at(-1));
  assert.deepEqual(confirmation.response, { kind: 'confirm' });
  assert.equal(confirmation.seen, edited.seen);
  assert.equal(await page.evaluate(() => window.messages.some(message => message.type === 'send')), false);
  await push({ ...chat, items: [{ kind: 'text', index: 0, thought: false, objects: [], text: 'Confirm requirement: Inspect the finish' }],
    workItemsInbox: { ...next, requests: [] } });
  assert.equal(await cards.count(), 0);
  console.log(`partialConfirmationUpdatesBothSurfaces (${language}): passed`);
});

await fixture(async function aPersonRemovesARequirementFromTheGoal(page, push, language, strings) {
  const zh = language === 'zh';
  const name = `aPersonRemovesARequirementFromTheGoal (${language})`;
  const row = (item, title) => ({ item, seen: `${item}-tip`, title, verdict: 'pending', constraint: { kind: 'manual' } });
  const goal = { goal: 'goal', seen: 'goal-tip', title: 'Bracket', description: '', tasks: [],
    requirements: [row('holes', 'Keep the mounting holes'), row('finish', 'Inspect the finish')] };
  const editTarget = { reference: 'refs/heads/task/goal', tip: 'goal-tip' };
  const words = { edit: strings.workItemsRequirementEdit, unlink: strings.workItemsRequirementUnlink,
    unlinkConfirm: strings.workItemsRequirementUnlinkConfirm, manual: strings.workItemsInboxManual,
    title: strings.workItemsRequirementTitle, type: strings.workItemsInboxCheckType, save: strings.workItemsSave,
    cancel: strings.workItemsCancel, recorded: strings.workItemsInboxRecorded, changed: 'changed' };
  const inbox = { loaded: true, humanControlsReady: true, generation: 2, goals: [goal], requests: [],
    designs: [{ path: 'Box.sc', name: 'Box' }], words };
  const state = { workItemsInbox: inbox, workItems: { context: '1', items: [], error: null,
    detail: { id: 'goal', definition: { kind: 'goal', title: goal.title }, editTarget, locations: [editTarget], events: [] } } };
  await push(state);
  await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
  await page.getByRole('button', { name: `${words.edit}: ${goal.requirements[0].title}`, exact: true }).click();
  const responses = () => page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_request_respond'));
  const remove = page.getByRole('button', { name: words.unlink, exact: true });
  await remove.click();
  assert.equal((await responses()).length, 0, `${name}: the first press only asks`);
  assert.equal(await page.getByText(words.unlinkConfirm, { exact: true }).count(), 1, `${name}: the question says what is kept`);
  await page.getByRole('group', { name: words.unlink }).getByRole('button', { name: words.cancel, exact: true }).click();
  assert.equal(await page.getByText(words.unlinkConfirm, { exact: true }).count(), 0, `${name}: Cancel withdraws the question`);
  await remove.click();
  await page.getByRole('group', { name: words.unlink }).getByRole('button', { name: words.unlink, exact: true }).click();
  const sent = await responses();
  assert.equal(sent.length, 1, `${name}: one removal is sent`);
  assert.deepEqual(sent[0].response, { kind: 'unlink', goalSeen: 'goal-tip' });
  assert.equal(sent[0].item, 'holes');
  assert.equal(sent[0].seen, 'holes-tip');
  const pending = page.getByRole('group', { name: words.unlink }).getByRole('button', { name: words.unlink, exact: true });
  assert.equal(await pending.getAttribute('aria-disabled'), 'true', `${name}: the button is held while it records`);
  await pending.click({ force: true });
  assert.equal((await responses()).length, 1, `${name}: a second press while it is recording sends nothing`);
  const after = { ...goal, seen: 'goal-next', requirements: [goal.requirements[1]] };
  await push({ ...state, workItemsInbox: { ...inbox, generation: 3, goals: [after],
    lastResponse: { item: 'holes', goal: 'goal', operation: 'unlink', submission: sent[0].submission } } });
  await page.getByText(zh ? '自己动手' : 'Do it myself', { exact: true }).click();
  assert.equal(await page.getByRole('button', { name: `${words.edit}: ${goal.requirements[0].title}`, exact: true }).count(), 0,
    `${name}: the removed requirement is no longer offered`);
  assert.equal(await page.getByRole('button', { name: `${words.edit}: ${goal.requirements[1].title}`, exact: true }).count(), 1,
    `${name}: the other requirement stays`);
  console.log(`${name}: passed`);
});
