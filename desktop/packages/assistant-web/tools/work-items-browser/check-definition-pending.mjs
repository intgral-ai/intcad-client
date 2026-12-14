import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

await fixture(async function delegatedDraftSurvivesCancel(page, push, language, words) {
  const workItems = { context: '1', items: [], detail: null,
    createBase: { reference: 'refs/heads/main', tip: 'base' } };
  const inbox = { loaded: true, generation: 2, requests: [], goals: [] };
  await push({ workItems, workItemsInbox: inbox });
  const button = name => page.getByRole('button', { name, exact: true });
  const subject = 'Keep the mounting holes';
  await button(words.workItemsGoalNew).click();
  await page.locator('#work-item-title').fill(subject);
  await button(words.workItemsHandoffSubmit).click();
  const submitted = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  const receipt = { operation: 'create', request: submitted.request, status: 'unverified',
    error: { message: 'Could not confirm', details: 'Test failure' } };
  const pending = { workItems: { ...workItems, definitionReceipt: receipt },
    workItemsDelegatedDefinitionPending: { request: submitted.request, partial: false, ...submitted.draft }, workItemsInbox: inbox };
  await push({ ...pending,
    answered: [{ n: 1, ask: submitted.ask, ok: true }] });
  await button(words.workItemsCancel).click();
  assert.equal(await button(words.workItemsDefRetainedDraft).count(), 1,
    'delegatedDraftSurvivesCancel: Cancel parks a draft whose creation is unverified');
  await push({ ...pending, ticketActivation: '2' });
  await button(words.workItemsDefRetainedDraft).click();
  assert.equal(await page.locator('#work-item-title').inputValue(), subject);
  assert.equal(await button(words.workItemsHandoffSubmit).isDisabled(), true);
  await button(words.workItemsHandoffRecheck).click();
  const requests = await page.evaluate(() => window.messages.filter(message => message.type.includes('delegate_goal')));
  assert.equal(requests.filter(message => message.type === 'ticket_work_items_delegate_goal').length, 1);
  assert.equal(requests.at(-1).type, 'ticket_work_items_delegate_goal_check');
  assert.equal(requests.at(-1).request, submitted.request);
});

// A write that stopped partway keeps its request, so submitting again finishes the same records
// instead of creating a second set.
await fixture(async function partialDelegationKeepsItsRequest(page, push, language, words) {
  const workItems = { context: '1', items: [], detail: null,
    createBase: { reference: 'refs/heads/main', tip: 'base' } };
  const inbox = { loaded: true, generation: 2, requests: [], goals: [] };
  await push({ workItems, workItemsInbox: inbox });
  const button = name => page.getByRole('button', { name, exact: true });
  const subject = 'Keep the mounting holes';
  await button(words.workItemsGoalNew).click();
  await page.locator('#work-item-title').fill(subject);
  await page.locator('#work-item-goal-requirements').fill('Keep the holes\nStay light');
  await button(words.workItemsHandoffSubmit).click();
  const submitted = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  const receipt = { operation: 'create', request: submitted.request, status: 'partial', recorded: ['Keep the holes'] };
  const pendingHandoff = { request: submitted.request, partial: true, ...submitted.draft };
  await push({ workItems: { ...workItems, definitionReceipt: receipt },
    workItemsDelegatedDefinitionPending: pendingHandoff, workItemsInbox: inbox,
    answered: [{ n: 1, ask: submitted.ask, ok: true }] });
  assert.equal(await page.locator('#work-item-title').inputValue(), subject,
    'partialDelegationKeepsItsRequest: the request and what was typed stay');
  assert.equal(await button(words.workItemsHandoffSubmit).isDisabled(), false,
    'partialDelegationKeepsItsRequest: the same request can be submitted again');
  const named = page.getByRole('status').filter({ hasText: words.workItemsHandoffPartial });
  assert.equal(await named.getByText('Keep the holes', { exact: true }).count(), 1,
    'partialDelegationKeepsItsRequest: the recorded requirement is named');
  await button(words.workItemsHandoffSubmit).click();
  const resent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(resent.length, 2, 'partialDelegationKeepsItsRequest: the form submitted again');
  assert.equal(resent.at(-1).request, submitted.request,
    'partialDelegationKeepsItsRequest: the resubmit reuses the request and its ids');
});

// A partial handoff is never a dead end: Cancel still leaves a way to finish the same request,
// and a request that cannot be found any more stops blocking a new goal.
await fixture(async function partialHandoffCanBeFinishedAfterCancel(page, push, language, words) {
  const workItems = { context: '1', items: [], detail: null,
    createBase: { reference: 'refs/heads/main', tip: 'base' } };
  const inbox = { loaded: true, generation: 2, requests: [], goals: [] };
  await push({ workItems, workItemsInbox: inbox });
  const button = name => page.getByRole('button', { name, exact: true });
  const subject = 'Keep the mounting holes';
  await button(words.workItemsGoalNew).click();
  await page.locator('#work-item-title').fill(subject);
  await page.locator('#work-item-goal-requirements').fill('Keep the holes\nStay light');
  await button(words.workItemsHandoffSubmit).click();
  const submitted = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  const receipt = { operation: 'create', request: submitted.request, status: 'partial', recorded: ['Keep the holes'] };
  const handoff = { request: submitted.request, partial: true, ...submitted.draft };
  const base = { workItems: { ...workItems, definitionReceipt: receipt }, workItemsInbox: inbox };
  await push({ ...base, workItemsDelegatedDefinitionPending: handoff,
    answered: [{ n: 1, ask: submitted.ask, ok: true }] });
  await button(words.workItemsCancel).click();
  assert.equal(await button(words.workItemsHandoffFinish).count(), 1,
    'partialHandoffCanBeFinishedAfterCancel: Cancel keeps a way to finish the goal');
  const named = page.getByRole('status').filter({ hasText: words.workItemsHandoffPartial });
  assert.equal(await named.getByText('Keep the holes', { exact: true }).count(), 1,
    'partialHandoffCanBeFinishedAfterCancel: the recorded requirement stays visible');
  // A request the app can no longer find must not block a new goal forever.
  await push({ ...base, workItemsDelegatedDefinitionPending: null });
  assert.equal(await button(words.workItemsGoalNew).isDisabled(), false,
    'partialHandoffCanBeFinishedAfterCancel: without the request a new goal is available again');
  assert.equal(await page.getByRole('status').filter({ hasText: words.workItemsHandoffPartial })
    .getByText('Keep the holes', { exact: true }).count(), 1,
    'partialHandoffCanBeFinishedAfterCancel: the recorded requirement stays visible');
  // With the request still pending, finish it through the same filled form.
  await push({ ...base, workItemsDelegatedDefinitionPending: handoff });
  await button(words.workItemsHandoffFinish).click();
  assert.equal(await page.locator('#work-item-title').inputValue(), subject,
    'partialHandoffCanBeFinishedAfterCancel: the form reopens with the request text');
  assert.equal(await page.locator('#work-item-goal-requirements').inputValue(), 'Keep the holes\nStay light',
    'partialHandoffCanBeFinishedAfterCancel: the form reopens with the requirements');
  await button(words.workItemsHandoffSubmit).click();
  const resent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_delegate_goal'));
  assert.equal(resent.length, 2, 'partialHandoffCanBeFinishedAfterCancel: the filled form submitted');
  assert.equal(resent.at(-1).request, submitted.request,
    'partialHandoffCanBeFinishedAfterCancel: finishing reuses the request and its ids');
  assert.equal(resent.at(-1).draft.requirements.join('\n'), 'Keep the holes\nStay light',
    'partialHandoffCanBeFinishedAfterCancel: finishing keeps every requirement');
});

// Reopening Tickets does not lose a partial handoff: the panel offers finishing it again.
await fixture(async function partialHandoffSurvivesReopeningTickets(page, push, language, words) {
  const workItems = { context: '1', items: [], detail: null,
    createBase: { reference: 'refs/heads/main', tip: 'base' } };
  const inbox = { loaded: true, generation: 2, requests: [], goals: [] };
  await push({ workItems, workItemsInbox: inbox });
  const button = name => page.getByRole('button', { name, exact: true });
  const subject = 'Keep the mounting holes';
  await button(words.workItemsGoalNew).click();
  await page.locator('#work-item-title').fill(subject);
  await button(words.workItemsHandoffSubmit).click();
  const submitted = await page.evaluate(() => window.messages.find(message => message.type === 'ticket_work_items_delegate_goal'));
  const state = { workItems: { ...workItems, definitionReceipt: {
    operation: 'create', request: submitted.request, status: 'partial', recorded: ['Keep the holes'] } },
    workItemsDelegatedDefinitionPending: { request: submitted.request, partial: true, ...submitted.draft },
    workItemsInbox: inbox, ticketActivation: '2' };
  await page.reload();
  await page.waitForFunction(() => !!window.__assistantHost);
  await push(state);
  assert.equal(await button(words.workItemsHandoffFinish).count(), 1,
    'partialHandoffSurvivesReopeningTickets: reopening keeps the action');
  await button(words.workItemsHandoffFinish).click();
  assert.equal(await page.locator('#work-item-title').inputValue(), subject,
    'partialHandoffSurvivesReopeningTickets: the reopened form is filled from the request');
});
