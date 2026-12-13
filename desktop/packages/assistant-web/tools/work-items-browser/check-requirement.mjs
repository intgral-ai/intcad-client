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
  await page.getByRole('button', { name: zh ? '编辑定义' : 'Edit definition', exact: true }).click();
  const form = page.locator('form').filter({ has: page.locator('#work-item-title') });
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
  await form.getByRole('button', { name: add, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_requirement_write'));
  assert.deepEqual(sent.draft, {
    operation: 'create', goal: 'goal', seen: 'goal-tip', title: 'Limit volume',
    constraint: { kind: 'volume', path: 'Box.sc', max_mm3: 100 },
  });
  assert.equal(await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_requirement_add').length), 0);
  console.log(`standaloneRequirement (${language}): passed`);
});

await fixture(async function partialConfirmationUpdatesBothSurfaces(page, push, language) {
  const zh = language === 'zh';
  const goal = { goal: 'goal', title: 'Bracket', requirements: [], tasks: [], session: 12 };
  const request = (item, title) => ({
    item, title, goal: goal.goal, seen: `${item}-first`, kind: 'confirm', answerable: true,
    source: { kind: 'person', quote: title }, constraint: { kind: 'manual' },
  });
  const holes = request('holes', 'Keep the mounting holes');
  const finish = request('finish', 'Inspect the finish');
  const inbox = { loaded: true, humanControlsReady: true, generation: 2, goals: [goal], requests: [holes, finish] };
  const sidebar = { workItems: { context: '1', items: [], error: null, detail: null }, workItemsInbox: inbox };
  await push(sidebar);
  const cards = page.locator('[data-work-items-request]');
  assert.equal(await cards.count(), 2, 'partialConfirmationUpdatesBothSurfaces: the sidebar exposes each exact pending request');
  const confirm = zh ? '确认这条要求' : 'Confirm requirement';
  await cards.filter({ hasText: holes.title }).getByRole('button', { name: confirm, exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_request_respond'));
  assert.equal(sent.seen, holes.seen);
  assert.equal(sent.response.kind, 'confirm');
  const next = { ...inbox, generation: 3, requests: [finish] };
  await push({ ...sidebar, workItemsInbox: next });
  assert.equal(await cards.count(), 1);
  const chat = {
    view: 'assistant', workItemsInbox: next, state: 'ready', items: [], pending: [], notes: [],
    attachments: [], loading: [], picked: { groups: [], count: 0 }, selection: { groups: [], count: 0 },
    agents: [], modes: [], models: [], missing: [], skills: [], commands: [], running: true,
    dfm: { display: 'off', selected: null }, permissions: 'ask', radius: 0,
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
  await push({ ...chat, workItemsInbox: { ...next, requests: [] } });
  assert.equal(await cards.count(), 0);
  console.log(`partialConfirmationUpdatesBothSurfaces (${language}): passed`);
});
