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
    workItemsDelegatedDefinitionPending: submitted.request, workItemsInbox: inbox };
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
  await push({ workItems: { ...workItems, definitionReceipt: receipt },
    workItemsDelegatedDefinitionPending: submitted.request, workItemsInbox: inbox,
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
