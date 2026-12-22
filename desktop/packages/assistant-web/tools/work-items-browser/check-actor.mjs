import assert from 'node:assert/strict';
import { fixture } from './fixture.mjs';

const actorWords = language => language === 'zh'
  ? { you: '你', assistant: '助手（代你）', another: '另一个账号' }
  : { you: 'You', assistant: 'The assistant, for you', another: 'Another account' };

// The saved-design result line names who recorded it through the page's actor words, never the
// raw account id or the agent label the host writes into the commit trailers.
await fixture(async function recordLineNamesTheActor(page, push, language, strings) {
  const words = actorWords(language);
  const human = 'acct-7719';
  const agent = `agent fixture-agent for ${human}`;
  const other = 'other-account-9002';
  const initial = {
    workItems: { context: '1', items: [], detail: null, error: null },
    workItemsSelfActor: { human, agent },
  };
  await push(initial);
  const status = page.locator('[data-work-items-record]');
  for (const [actor, word, label] of [
    [agent, words.assistant, 'the assistant for the signed-in account'],
    // The bound Assistant records under the name pinned at hand-off, not the window's agent name.
    [`agent Mastra Code 1.19.1 for ${human}`, words.assistant, 'the bound assistant under its pinned name'],
    [human, words.you, 'the signed-in account'],
    [other, words.another, 'another account'],
    [`agent Mastra Code 1.19.1 for ${other}`, words.another, 'an agent acting for another account'],
  ]) {
    await push({ ...initial, workItemsRecord: {
      status: 'recorded', path: 'Box.sc', commit: 'deadbeefcafe7719', shortCommit: 'deadbee',
      fileSummary: strings.workItemsRecordFileSaved, versionSummary: strings.workItemsRecordRecorded,
      actor,
    } });
    await status.getByText(word, { exact: true }).waitFor();
    assert.equal(await status.getByText(strings.workItemsRecordFileSaved, { exact: true }).count(), 1,
      `recordLineNamesTheActor (${language}): the recorded file result stays shown for ${label}`);
    const visible = await page.locator('body').innerText();
    assert.equal(visible.includes(human), false, `recordLineNamesTheActor (${language}): the account id is not plain text`);
    assert.equal(visible.includes(agent), false, `recordLineNamesTheActor (${language}): the agent label is not plain text`);
  }
  // A record result with no actor keeps its result line and adds no actor line.
  await push({ ...initial, workItemsRecord: {
    status: 'recorded', path: 'Box.sc', commit: 'deadbeefcafe7719', shortCommit: 'deadbee',
    fileSummary: strings.workItemsRecordFileSaved, versionSummary: strings.workItemsRecordRecorded,
  } });
  await status.getByText(words.assistant, { exact: true }).waitFor({ state: 'detached' });
  assert.equal(await status.getByText(words.you, { exact: true }).count(), 0,
    `recordLineNamesTheActor (${language}): no actor line when the host named none`);
  assert.equal(await status.getByText(words.another, { exact: true }).count(), 0,
    `recordLineNamesTheActor (${language}): no actor line is guessed`);
  assert.equal(await status.getByText(strings.workItemsRecordFileSaved, { exact: true }).count(), 1,
    `recordLineNamesTheActor (${language}): the result line stays without an actor`);
});

// The definition receipt line names who recorded the created Work Item, including an agent
// acting for the signed-in account.
await fixture(async function definitionRecordedLineNamesTheActor(page, push, language, strings) {
  const words = actorWords(language);
  const human = 'acct-7719';
  const agent = `agent fixture-agent for ${human}`;
  const workItems = { context: '1', items: [], detail: null, error: null,
    createBase: { reference: 'refs/heads/main', tip: 'private-base-tip' } };
  await push({ workItems, workItemsSelfActor: { human, agent } });
  for (const [actor, word, label] of [
    [agent, words.assistant, 'the assistant for the signed-in account'],
    [human, words.you, 'the signed-in account'],
  ]) {
    await page.getByRole('button', { name: strings.workItemsNew, exact: true }).click();
    await page.locator('#work-item-title').fill(`Actor check ${label}`);
    await page.getByRole('button', { name: strings.workItemsCreate, exact: true }).click();
    const sent = await page.evaluate(() => window.messages.filter(message => message.type === 'ticket_work_items_create').at(-1));
    assert.ok(sent?.request, `definitionRecordedLineNamesTheActor (${language}): the form posted its create`);
    await push({ workItems: { ...workItems, definitionReceipt: {
      operation: 'create', request: sent.request, status: 'recorded',
      item: 'ticket-1', reference: 'refs/heads/task/ticket-1', commit: 'deadbeefcafe7719', actor,
    } }, workItemsSelfActor: { human, agent } });
    const recorded = page.getByRole('status').filter({ hasText: strings.workItemsDefRecorded });
    await recorded.getByText(word, { exact: true }).waitFor();
    assert.equal(await recorded.getByText(strings.workItemsDefRecorded, { exact: true }).count(), 1,
      `definitionRecordedLineNamesTheActor (${language}): the recorded definition result is shown for ${label}`);
    const visible = await page.locator('body').innerText();
    assert.equal(visible.includes(human), false,
      `definitionRecordedLineNamesTheActor (${language}): the account id is not plain text`);
    assert.equal(visible.includes(agent), false,
      `definitionRecordedLineNamesTheActor (${language}): the agent label is not plain text`);
    // Close the receipt so the next pass starts from the New Work Item form again.
    await push({ workItems, workItemsSelfActor: { human, agent } });
  }
});
