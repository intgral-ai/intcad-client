import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

function inboxFixture(strings) {
  const row = { goal: 'goal', item: 'requirement', seen: 'shown', kind: 'confirm', answerable: true,
    title: 'Limit volume', description: 'Include the mounting feet in the measurement.',
    constraint: { kind: 'volume', design: 'internal/Box.sc', max_mm3: 90 } };
  const goal = { goal: row.goal, title: 'Bracket', session: 1, currentTicket: 'ticket',
    requirements: [{ ...row, confirmed: true, verdict: 'pass' }],
    tasks: [{ item: 'ticket', title: 'Make the bracket', integrated: true }] };
  const words = {
    confirm: strings.workItemsInboxConfirm, edit: strings.workItemsRequirementEdit, changed: strings.workItemsInboxChanged,
    title: strings.workItemsRequirementTitle, description: strings.workItemsDescription,
    type: strings.workItemsInboxCheckType, save: strings.workItemsSave,
    cancel: strings.workItemsCancel, design: strings.workItemsHandoffDesign, volume: strings.workItemsInboxVolume,
    units: strings.workItemsInboxUnits, partial: strings.workItemsRequirementCarryNeeded,
    refused: strings.workItemsInboxRefused, carry: strings.workItemsInboxCarry,
  };
  return { row, goal, words, loaded: true, generation: 2, humanControlsReady: true,
    goals: [goal], requests: [row], designs: [{ path: 'internal/Box.sc', name: 'Mounting bracket' }] };
}

const findings = await Promise.allSettled([
  fixture(async function confirmationDisclosesDesignAndDescription(page, push, _language, strings) {
    const inbox = inboxFixture(strings);
    await push({ workItems: { context: '1', items: [], detail: null }, workItemsInbox: inbox });
    const card = page.locator('[data-work-items-request]');
    assert.equal(await card.getByText(inbox.row.description, { exact: true }).count(), 1,
      'confirmationDisclosesDesignAndDescription: the exact requirement description is shown');
    assert.match(await card.innerText(), /Mounting bracket/);
    assert.doesNotMatch(await card.innerText(), /internal\/Box\.sc/);
  }),
  fixture(async function scanningKeepsRequestAndProgressInPlace(page, push, _language, strings) {
    const inbox = inboxFixture(strings);
    const workItems = { context: '1', items: [], detail: null };
    await push({ workItems, workItemsInbox: inbox });
    const card = page.locator('[data-work-items-request]');
    const button = card.getByRole('button', { name: inbox.words.confirm, exact: true });
    await button.focus();
    const y = (await button.boundingBox()).y;
    await push({ workItems, workItemsInbox: { ...inbox, loaded: false, refreshing: true,
      goals: [{ ...inbox.goal, unknown: true, scanLayout: { allTasksIntegrated: true } }] } });
    assert.equal(await page.getByText('Make the bracket', { exact: true }).count(), 1,
      'scanningKeepsRequestAndProgressInPlace: the task row stays during refresh');
    assert.equal((await button.boundingBox()).y, y);
    assert.equal(await button.evaluate(node => node === document.activeElement), true);
  }),
  fixture(async function anotherEditorsReceiptKeepsThisDraft(page, push, _language, strings) {
    const inbox = inboxFixture(strings);
    const workItems = { context: '1', items: [], detail: null };
    await push({ workItems, workItemsInbox: inbox });
    const card = page.locator('[data-work-items-request]');
    await card.getByRole('button', { name: inbox.words.edit, exact: true }).click();
    await card.getByRole('textbox').fill('Unsaved sidebar draft');
    await push({ workItems, workItemsInbox: { ...inbox, generation: 3,
      requests: [{ ...inbox.row, seen: 'elsewhere' }],
      lastResponse: { item: inbox.row.item, goal: inbox.goal.goal, operation: 'edit', submission: 'other-editor' } } });
    const draft = card.getByRole('textbox');
    assert.equal(await draft.count(), 1, 'anotherEditorsReceiptKeepsThisDraft: a save elsewhere retains this editor');
    assert.equal(await draft.inputValue(), 'Unsaved sidebar draft');
    assert.equal(await card.getByRole('button', { name: inbox.words.save, exact: true }).isDisabled(), true);
  }),
  fixture(async function scanningKeepsTheGoalDetailChecks(page, push, _language, strings) {
    const inbox = inboxFixture(strings);
    const goal = { ...inbox.goal, requirements: [{ ...inbox.goal.requirements[0], measured: 42 }] };
    const decision = { ...inbox.row, item: 'decision', kind: 'choose', title: 'Review the bracket' };
    const workItems = { context: '1', items: [], detail: {
      id: goal.goal, definition: { id: goal.goal, kind: 'goal', title: goal.title }, locations: [], events: [],
    } };
    await push({ workItems, workItemsInbox: { ...inbox, goals: [goal], requests: [decision] } });
    const checks = page.locator('[data-goal-step="checks"]');
    assert.match(await checks.innerText(), /42 mm³/);
    const before = await checks.innerText();
    await push({ workItems, workItemsInbox: { ...inbox, loaded: false, refreshing: true, requests: [decision],
      goals: [{ ...goal, unknown: true, scanLayout: { allTasksIntegrated: true, passed: 1 } }] } });
    assert.equal(await checks.innerText(), before,
      'scanningKeepsTheGoalDetailChecks: a routine scan preserves the visible check summary and measurement');
  }),
  fixture(async function requirementEditShowsRefusalAndCarryRetry(page, push, _language, strings) {
    const inbox = inboxFixture(strings);
    const pin = { reference: 'refs/heads/task/requirement', tip: inbox.row.seen };
    const workItems = { context: '1', items: [], detail: { id: inbox.row.item, locations: [pin], editTarget: pin, events: [],
      definition: { id: inbox.row.item, kind: 'requirement', title: inbox.row.title } } };
    await push({ workItems, workItemsInbox: inbox });
    await page.getByText(strings.workItemsGoalManual, { exact: true }).click();
    await page.getByRole('button', { name: inbox.words.edit, exact: true }).click();
    const card = page.locator('[data-work-items-request]');
    await card.getByRole('textbox').fill('New limit wording');
    const save = card.getByRole('button', { name: inbox.words.save, exact: true });
    const submit = async () => {
      await save.click();
      return page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_request_respond').at(-1));
    };
    let sent = await submit();
    const receipt = { item: inbox.row.item, goal: inbox.goal.goal, operation: 'edit' };
    await push({ workItems, workItemsInbox: { ...inbox,
      lastResponse: { ...receipt, submission: sent.submission, error: 'refused' } } });
    assert.equal(await card.getByText(inbox.words.refused, { exact: true }).count(), 1,
      'requirementEditShowsRefusalAndCarryRetry: the in-force editor shows a refused save');
    sent = await submit();
    const count = await page.evaluate(() => window.messages.length);
    await save.evaluate(button => button.form.requestSubmit(button));
    assert.equal(await page.evaluate(() => window.messages.length), count,
      'requirementEditShowsRefusalAndCarryRetry: a second submit must not replace the pending submission');
    const carried = { ...inbox.row, seen: 'edited', kind: 'carry' };
    const goal = { ...inbox.goal, requirements: [{ ...inbox.goal.requirements[0], seen: carried.seen }] };
    await push({ workItems, workItemsInbox: { ...inbox, generation: 4, goals: [goal], requests: [carried],
      lastResponse: { ...receipt, submission: sent.submission, skippedGoals: [goal.goal] } } });
    assert.equal(await page.getByText(inbox.words.partial, { exact: true }).count(), 1);
    await page.getByRole('button', { name: inbox.words.carry, exact: true }).click();
    const retry = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_request_respond').at(-1));
    assert.equal(retry.response.kind, 'carry');
    assert.equal(retry.seen, carried.seen);
  }),
]);
const failures = findings.filter(result => result.status === 'rejected');
if (failures.length) throw new AggregateError(failures.map(result => result.reason), 'Shared inbox review findings');
