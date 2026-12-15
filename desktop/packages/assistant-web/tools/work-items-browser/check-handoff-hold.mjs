import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

// The Assistant's composer state, as the host sends it. `handoffUnderWay` is the one hold over
// the composer while a goal hand-off prepares the conversation.
const chat = (strings, extra = {}) => ({
  view: 'assistant',
  state: 'ready', items: [], waiting: 0, stopped: false, pending: [], attachments: [], loading: [],
  picked: { groups: [], omitted: null }, dragging: false, attachView: false, attachSelection: false,
  images: true, selected: 0, selection: { groups: [], omitted: null }, radius: 0,
  permissions: 'ask', skill: '', skills: [], turn: null, agents: [], agent: null, detecting: false,
  running: false, modes: [], mode: '', models: [], model: '', customModels: false, config: null,
  configPending: false, commands: [], notes: [], auth: null, missing: [], confirmNew: false,
  left: false, dark: false, dfm: { display: 'off', selected: null },
  // The host sends these two under their page names; the fixture names them from the locale.
  strings: { ...strings, messageBox: strings.webMessage, composer: strings.webComposer },
  handoffUnderWay: true, ...extra,
});

await fixture(async function composerHoldsWhileTheHandoffPrepares(page, push, language, strings) {
  const box = () => page.getByRole('textbox', { name: strings.messageBox });
  const send = () => page.getByRole('button', { name: strings.send, exact: true });
  const sent = () => page.evaluate(() => window.messages.filter(message => message.type === 'send'));
  const draft = 'Also rename the bracket';

  await push(chat(strings));
  await box().fill(draft);
  assert.equal(await send().isDisabled(), true,
    'composerHoldsWhileTheHandoffPrepares: Send is disabled while the hand-off is under way');
  assert.equal(await page.getByText(strings.workItemsHandoffRecording, { exact: true }).count(), 1,
    'composerHoldsWhileTheHandoffPrepares: the existing preparing notice is shown by the box');
  await box().press('Enter');
  await box().press('Control+Enter');
  assert.equal((await sent()).length, 0,
    'composerHoldsWhileTheHandoffPrepares: Enter and Ctrl+Enter send nothing during the hold');
  assert.equal(await box().inputValue(), draft,
    'composerHoldsWhileTheHandoffPrepares: the composer keeps the text it was given');

  // The first turn started (or the hand-off ended): Send works again on the same text.
  await push(chat(strings, { handoffUnderWay: false }));
  assert.equal(await box().inputValue(), draft,
    'composerHoldsWhileTheHandoffPrepares: the draft survives the hold ending');
  assert.equal(await send().isDisabled(), false,
    'composerHoldsWhileTheHandoffPrepares: Send is enabled once the hold ends');
  await send().click();
  await page.waitForFunction(() => window.messages.some(message => message.type === 'send'));
  assert.equal((await sent()).at(-1).text, draft,
    'composerHoldsWhileTheHandoffPrepares: Send posts the text the box kept');

  // Enter sends the same way once the hold clears.
  await push(chat(strings));
  await box().fill('Thanks');
  await box().press('Enter');
  assert.equal((await sent()).length, 1,
    'composerHoldsWhileTheHandoffPrepares: Enter sends nothing while the hold is set again');
  await push(chat(strings, { handoffUnderWay: false }));
  await box().press('Enter');
  await page.waitForFunction(() => window.messages.filter(message => message.type === 'send').length > 1);
  assert.equal((await sent()).at(-1).text, 'Thanks',
    'composerHoldsWhileTheHandoffPrepares: Enter posts once the hold ends');
});

// The page names its attempt only on the auto-open that follows its own recording receipt; a
// person's Open Assistant press carries no attempt id, so a live hand-off can refuse it.
await fixture(async function pageSendsTheAttemptOnlyWithItsAutoOpen(page, push, language, strings) {
  const zh = language === 'zh';
  const initial = {
    workItems: { context: '1', items: [], detail: null, error: null, createBase: { reference: 'refs/heads/main', tip: 'private' } },
    workItemsInbox: { loaded: true, goals: [], requests: [] },
    workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }],
    workItemsHandoffAttempt: 'attempt-1',
  };
  await push(initial);
  await page.evaluate(() => Object.defineProperty(crypto, 'randomUUID', { value: undefined }));
  await page.getByRole('button', { name: zh ? '新目标' : 'New goal', exact: true }).click();
  await page.locator('#work-item-title').fill('Improve the bracket');
  await page.getByRole('button', { name: zh ? '交给助手' : 'Hand to the assistant', exact: true }).click();
  const sent = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  const goal = { goal: 'goal', seen: 'confirmed', designPath: 'Box.sc', title: 'Improve the bracket', requirements: [], tasks: [] };
  const inbox = { ...initial.workItemsInbox, generation: 2, goals: [goal] };
  await push({ ...initial, workItemsInbox: inbox,
    workItems: { ...initial.workItems, definitionReceipt: { request: sent.request, operation: 'create', status: 'recorded', item: 'goal' } } });
  const resumes = () => page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_resume_goal'));
  const auto = (await resumes()).at(-1);
  assert.equal(auto.autoOpen, true, 'pageSendsTheAttemptOnlyWithItsAutoOpen: the receipt auto-open is named');
  assert.equal(auto.attempt, 'attempt-1', 'pageSendsTheAttemptOnlyWithItsAutoOpen: it echoes the live attempt');
  await page.getByRole('button', { name: zh ? '打开助手' : 'Open Assistant', exact: true }).click();
  const manual = (await resumes()).at(-1);
  assert.equal(manual.autoOpen, undefined, 'pageSendsTheAttemptOnlyWithItsAutoOpen: a person’s press is not an auto-open');
  assert.equal(manual.attempt, undefined, 'pageSendsTheAttemptOnlyWithItsAutoOpen: a person’s press carries no attempt id');
});
