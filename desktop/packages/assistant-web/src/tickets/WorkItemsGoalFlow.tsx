import type { ReactNode } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type { TicketsState, WorkItemsGoalProgress, WorkItemsInbox } from '../host';
import { fill } from './shared';
import { WorkItemsRequestCards } from './WorkItemsRequestCard';
import { TechnicalDetails, useActorName } from './ErrorNotice';

type Words = TicketsState['strings'];
type Goal = WorkItemsGoalProgress;
type Request = WorkItemsInbox['requests'][number];
type Turn = WorkItemsInbox['assistantTurn'];

function counts(goal: Goal) {
  const confirmed = goal.requirements.filter(row => row.confirmed === true);
  return {
    total: confirmed.length,
    passed: goal.scanLayout?.passed ?? confirmed.filter(row => row.verdict === 'pass').length,
    waived: goal.scanLayout?.waived ?? confirmed.filter(row => row.verdict === 'waived').length,
    integrated: goal.scanLayout?.integrated ?? goal.tasks.filter(task => task.integrated).length,
  };
}

type GoalAction = 'new' | 'retry' | 'result' | 'confirm' | 'choose' | 'setTarget' | 'noTarget' | 'review' | 'progress' | 'openAssistant' | 'carry' | 'continue';
type Group = 'pending' | 'active' | 'completed';
type NextStep = { kind: GoalAction; group: Group; state: string; action: string; step: number; secondary?: boolean; verifying?: boolean; second?: { kind: GoalAction; action: string } };

/// The gate decides whether a person can open acceptance; child-task progress cannot.
export function canOpenAcceptance(goal: Goal) {
  const outcome = goal.outcome?.kind ?? goal.scanLayout?.outcome;
  return outcome === 'closed' || (goal.scanLayout?.acceptanceReady ?? goal.acceptanceReady) === true;
}

/// The secondary Review delivery action, decided once for the goal card and the goal page: a
/// goal the gate would let a person review, or one already closed — never one already delivered,
/// whose result is what a person opens then.
export function goalReviewSecond(goal: Goal, words: Words) {
  return (goal.outcome?.kind ?? goal.scanLayout?.outcome) !== 'delivered' && canOpenAcceptance(goal)
    ? { kind: 'review' as const, action: words.workItemsGoalReviewWork } : undefined;
}

/// The goal's own record shows work to review: a requirement the app measured as met or a
/// person waived, or every task included. A hand-off whose turn never started has neither.
function workToReview(goal: Goal) {
  const { passed, waived } = counts(goal);
  const included = goal.scanLayout?.allTasksIntegrated ?? goal.tasks.every(task => task.integrated);
  return passed + waived > 0 || (goal.tasks.length > 0 && included);
}

export function goalNextStep(goal: Goal, request: Request | undefined, words: Words, stalled?: boolean, turn?: Turn): NextStep {
  const next = describeGoal(goal, request, words, stalled, turn);
  // A stopped hand-off keeps the gate's review beside it as the one secondary action.
  const second = next.kind === 'openAssistant' ? goalReviewSecond(goal, words) : next.second;
  return { ...next, ...(second ? { second } : {}), ...(goal.scanLayout ? { verifying: true } : {}) };
}

function describeGoal(goal: Goal, request: Request | undefined, words: Words, stalled?: boolean, turn?: Turn): NextStep {
  if (goal.legacy) return { kind: 'new', group: 'active', state: words.workItemsGoalLegacy, action: words.workItemsGoalNew, step: 0 };
  if (request?.kind === 'setTarget' && !goal.readOnly) {
    if (!goal.targetChoices?.length) {
      return { kind: 'noTarget', group: 'pending', state: words.workItemsGoalNoAvailableDestination, action: '', step: 3 };
    }
    return { kind: 'setTarget', group: 'pending', state: words.workItemsGoalDestinationMissing, action: words.workItemsGoalChooseDestination, step: 3 };
  }
  if (request?.kind === 'carry') return { kind: 'carry', group: 'pending', state: request.title, action: words.workItemsRequirementCarry, step: 0 };
  if (goal.unknown && !goal.scanLayout) return {
    kind: 'retry', group: 'active',
    state: words.workItemsGoalProblem, action: words.workItemsRetryRead, step: 2,
  };
  const outcome = goal.outcome?.kind ?? goal.scanLayout?.outcome;
  const integrated = goal.scanLayout?.allTasksIntegrated ?? goal.tasks.every(task => task.integrated);
  if (outcome === 'delivered') return { kind: 'result', group: 'completed', state: words.workItemsGoalDelivered, action: words.workItemsGoalViewResult, step: 3, secondary: true };
  if (request?.kind === 'confirm') return { kind: 'confirm', group: 'pending', state: request.title, action: words.workItemsGoalConfirmRequirements, step: 0 };
  if (request?.kind === 'choose') return { kind: 'choose', group: 'pending', state: request.title, action: words.workItemsGoalDecide, step: 2 };
  // A recorded choice whose continuation did not start: say so, and offer to continue.
  if (stalled) return { kind: 'continue', group: 'active', state: words.workItemsGoalStopped, action: words.workItemsGoalContinue, step: 3 };
  // Task 11 switches the stopped/undone label and action together when continuation is enabled.
  const stopped = goal.designPath
    ? { kind: 'openAssistant', group: 'active', action: words.workItemsHandoffOpen } as const
    : { kind: 'progress', group: 'active', action: words.workItemsGoalProgress } as const;
  if (outcome === 'undone') return { ...stopped,
    state: goal.session && goal.assistantAvailable ? words.workItemsGoalUndone : words.workItemsGoalStopped, step: 3 };
  if (outcome === 'returned') return { ...stopped,
    state: goal.session && goal.assistantAvailable ? words.workItemsAcceptFeedbackRecorded : words.workItemsAcceptStopped, step: 3 };
  // No conversation in this window is bound to the goal (the turn never started, the window
  // changed tabs, or the app restarted). Readiness comes from the goal's record, not from the
  // binding: with work to review and the gate open, the review is first and the Assistant stays
  // beside it. A recorded hand-off whose turn never started has no such work: offer the
  // hand-off again first and keep the gate's review as the secondary action.
  if (!goal.session && goal.designPath && !goal.readOnly && outcome !== 'closed') {
    if (canOpenAcceptance(goal) && workToReview(goal)) {
      return { kind: 'review', group: 'active', state: words.workItemsGoalReviewReady, action: words.workItemsGoalReviewWork, step: 3,
        second: { kind: 'openAssistant', action: words.workItemsHandoffOpen } };
    }
    return { kind: 'openAssistant', group: 'active', state: words.workItemsGoalStopped, action: words.workItemsHandoffOpen, step: 3 };
  }
  const step = !integrated ? 1 : goal.requirements.length ? 2 : 0;
  // The inbox carries the chat's own turn, the one its header shows, and `session` is set only
  // when this goal is bound to this window's conversation: together they are the goal's turn. A
  // running turn is working and never ready for review, even when earlier work or a waiver would
  // open the gate; an approval prompt waits for the person, so it is not work either. The gate's
  // review stays the one secondary action, and a bound conversation at rest with nothing to
  // review says it stopped.
  if (goal.session && (turn === 'running' || turn === 'waitingForPerson')) {
    const review = goalReviewSecond(goal, words);
    const state = turn === 'waitingForPerson' ? words.workItemsGoalWaiting
      : goal.assistantAvailable === false ? words.workItemsHandoffBound : words.workItemsGoalWorking;
    return { kind: 'progress', group: 'active', state,
      action: words.workItemsGoalProgress, step, secondary: true, ...(review ? { second: review } : {}) };
  }
  if (canOpenAcceptance(goal)) {
    return { kind: 'review', group: 'active', state: words.workItemsGoalReviewReady, action: words.workItemsGoalReviewWork, step: 3 };
  }
  // Nothing to review and no running turn: the bound goal says it stopped and keeps the existing
  // progress action, rather than offering the hand-off again or claiming to be working.
  if (goal.session) {
    return { kind: 'progress', group: 'active', state: words.workItemsGoalStopped, action: words.workItemsGoalProgress, step };
  }
  return { ...stopped, state: words.workItemsGoalStopped, step };
}

export function goalRequest(inbox: WorkItemsInbox, goal: Goal) {
  const requests = inbox.requests.filter(request => request.goal === goal.goal);
  return requests.find(request => request.kind === 'setTarget')
    ?? requests.find(request => request.kind === 'confirm') ?? requests[0];
}

function progressText(goal: Goal, words: Words) {
  const { total, passed, waived, integrated } = counts(goal);
  return [
    fill(words.workItemsGoalRequirementsMet, { passed: String(passed), total: String(total) }),
    ...(waived ? [fill(words.workItemsGoalWaiverCount, { count: String(waived) })] : []),
    fill(words.workItemsGoalTaskCount, { done: String(integrated), total: String(goal.tasks.length) }),
  ];
}

export function GoalHome({ inbox, otherGoals, words, canCreate, canWrite, open, openResult, openAssistant, create, retry, context }: {
  inbox: WorkItemsInbox; words: Words; canCreate: boolean; canWrite: boolean;
  otherGoals: { id: string; title: string | null; fetched: boolean }[];
  context: string;
  open: (id: string) => void; openResult: (id: string) => void; openAssistant: (goal: Goal, autoOpen?: boolean) => void; create: (goal?: Goal) => void; retry: () => void;
}) {
  const cards = inbox.goals.map(goal => {
    const stalled = !!inbox.continuationStalled && goal.session != null;
    return { goal, stalled, next: goalNextStep(goal, goalRequest(inbox, goal), words, stalled, inbox.assistantTurn) };
  });
  const active = cards.filter(({ next }) => next.group !== 'completed')
    .sort((a, b) => Number(b.next.group === 'pending') - Number(a.next.group === 'pending'));
  const finished = cards.filter(({ next }) => next.group === 'completed');
  const card = ({ goal, next, stalled }: typeof cards[number]) => {
    const task = goal.tasks.find(task => task.item === goal.currentTicket);
    const shared = inbox.humanControlsReady && inbox.words && inbox.requests.some(request => request.goal === goal.goal &&
      (request.kind !== 'setTarget' || goal.targetChoices?.length));
    const shown = (kind: GoalAction) => !['new', 'setTarget', 'openAssistant', 'continue'].includes(kind) || canWrite;
    const run = (kind: GoalAction) => {
      if (next.verifying && (kind === 'result' || kind === 'openAssistant')) return;
      switch (kind) {
        case 'new': return create(goal);
        case 'retry': return retry();
        case 'result': return openResult(goal.goal);
        case 'openAssistant': return openAssistant(goal);
        case 'continue': return post({ type: 'ticket_work_items_continue_goal', context, goal: goal.goal });
        default: return open(goal.goal);
      }
    };
    return <article key={goal.goal} data-goal-card="" className="space-y-2 rounded-md border border-border bg-card p-3">
      <h2 className="break-words text-sm font-semibold">
        <button type="button" className="text-start underline-offset-2 hover:underline" onClick={() => open(goal.goal)}>{goal.title}</button>
      </h2>
      {goal.editingHere && <p className="text-xs font-medium">{words.workItemsGoalHere}</p>}
      {goal.designName && <p className="break-words text-xs"><bdi>{goal.designName}</bdi></p>}
      <p className={`break-words text-sm ${next.verifying ? 'text-muted-foreground' : ''}`} aria-busy={next.verifying}>
        {next.state}{next.verifying && <span className="sr-only"> {words.workItemsGoalProblem}</span>}
      </p>
      {stalled && <p className="break-words text-sm">{goal.assistantAvailable === false ? words.workItemsGoalContinueUnavailable : words.workItemsGoalContinueMissed}</p>}
      {task && <p className="break-words text-xs">{task.title}</p>}
      <p aria-busy={next.verifying} className="text-xs text-muted-foreground">{progressText(goal, words).join(' · ')}</p>
      <WorkItemsRequestCards inbox={inbox} goal={goal} context={context} />
      {!shared && <div className="flex flex-wrap gap-2">
        {next.action && shown(next.kind) && <Button size="sm" variant={next.secondary ? 'ghost' : 'primary'}
          disabled={next.kind === 'new' && !canCreate}
          aria-disabled={next.verifying && next.kind === 'result' ? true : undefined}
          onClick={() => run(next.kind)}>{next.action}</Button>}
        {next.second && shown(next.second.kind) && <Button size="sm" variant="ghost"
          onClick={() => run(next.second!.kind)}>{next.second.action}</Button>}
      </div>}
    </article>;
  };
  return <div className="space-y-3" aria-busy={!inbox.loaded}>
    {inbox.readNotice && <p role="status" className="text-sm">{inbox.readNotice}</p>}
    {active.map(card)}
    {otherGoals.map(goal => <article key={goal.id} data-goal-card="" className="space-y-2 rounded-md border border-border bg-card p-3">
      <h2 className="break-words text-sm font-semibold">
        <button type="button" className="text-start underline-offset-2 hover:underline" onClick={() => open(goal.id)}>{goal.title ?? words.workItemsRepair}</button>
      </h2>
      <p className="text-sm">{goal.fetched ? words.workItemsGoalFetched : words.workItemsGoalProblem}</p>
    </article>)}
    {finished.length > 0 && <details className="space-y-2">
      <summary className="cursor-pointer text-sm font-medium">{words.workItemsGoalCompleted}</summary>
      {finished.map(card)}
    </details>}
    {!cards.length && !otherGoals.length && !inbox.readNotice && <p role="status" className="text-sm text-muted-foreground">
      {inbox.loaded ? words.workItemsGoalHomeEmpty : words.workItemsGoalHomeLoading}
    </p>}
    {canWrite && <Button size="sm" disabled={!canCreate} onClick={() => create()}>{words.workItemsGoalNew}</Button>}
  </div>;
}

export function WorkItemsGoalFlow({ goal, request, words, language, nextAction, stalled, turn }: {
  goal: Goal; request?: Request; words: Words; language: string; nextAction?: ReactNode; stalled?: boolean; turn?: Turn;
}) {
  const actorName = useActorName();
  const next = goalNextStep(goal, request, words, stalled, turn);
  const verdict = {
    pending: words.workItemsGoalCheckPending, pass: words.workItemsGoalCheckPass, miss: words.workItemsGoalCheckMiss,
    waived: words.workItemsGoalCheckWaived, uncovered: words.workItemsGoalCheckUncovered, unknown: words.workItemsGoalCheckUnknown,
  };
  const number = new Intl.NumberFormat(language === 'zh' ? 'zh' : 'en', { maximumFractionDigits: 2 });
  const outcome = goal.unknown ? null : goal.outcome;
  const evidence = outcome?.delivery?.evidence;
  const fact = outcome ? {
    closed: words.workItemsGoalRecordedClosure, delivered: words.workItemsGoalDelivered, undone: words.workItemsGoalUndone,
    returned: words.workItemsAcceptFeedbackRecorded,
  }[outcome.kind] : null;
  const when = outcome?.at ? new Date(outcome.at) : null;
  const at = when && Number.isFinite(when.valueOf())
    ? new Intl.DateTimeFormat(language === 'zh' ? 'zh' : 'en', { dateStyle: 'medium', timeStyle: 'short' }).format(when) : null;
  const rechecking = !!goal.scanLayout;
  const showChecks = rechecking || !goal.unknown;
  const ready = goal.scanLayout?.assistantClosureReady ?? (!goal.unknown && goal.assistantClosureReady);
  const steps = [
    { id: 'requirements', title: words.workItemsGoalRequirementsStep, later: words.workItemsGoalRequirementsLater, content:
      <ul className="space-y-2">{goal.requirements.map(row => <li key={row.item}>
        <p className="break-words font-medium">{row.title || words.workItemsGoalCheckUnknown}</p>
        {row.description && <p className="whitespace-pre-wrap break-words">{row.description}</p>}
        {row.source?.quote && <blockquote className="break-words border-s-2 border-border ps-2">{row.source.quote}</blockquote>}
        {row.constraint?.kind === 'volume' && <p>≤ {number.format(row.constraint.max_mm3)} mm³</p>}
        {row.constraint?.kind === 'envelope' && <p>≤ {row.constraint.max_mm.map(value => number.format(value)).join(' × ')} mm</p>}
        {row.verdict === 'pending' && <p>{verdict.pending}</p>}
      </li>)}</ul> },
    { id: 'tasks', title: words.workItemsGoalTasksStep, later: words.workItemsGoalTasksLater, content:
      <><p>{progressText(goal, words).at(-1)}</p><ul className="space-y-1">
        {goal.tasks.map(task => <li key={task.item} className="break-words">{task.title}</li>)}
      </ul></> },
    { id: 'checks', title: words.workItemsGoalChecksStep, later: words.workItemsGoalChecksLater, content:
      <div className={rechecking ? 'text-muted-foreground' : undefined} aria-busy={rechecking}>
        <p>{showChecks ? progressText(goal, words).slice(0, -1).join(' · ') : words.workItemsGoalProblem}</p>
        {ready && <p>{words.workItemsGoalReadyToClose}</p>}
        <ul className="space-y-1">{goal.requirements.map(row => <li key={row.item} className="break-words">
          {row.title ? `${row.title}: ` : ''}{verdict[row.verdict]}
          {row.measured != null && ` · ${number.format(row.measured)} mm³`}
          {row.extentsMm?.length && ` · ${row.extentsMm.map(value => number.format(value)).join(' × ')} mm`}
        </li>)}</ul></div> },
    { id: 'delivery', title: words.workItemsGoalDeliveryStep, later: words.workItemsGoalDeliveryLater, content:
      <>{fact && <p>{[outcome?.actor ? actorName(outcome.actor, words) : null, at, fact].filter(Boolean).join(' · ')}</p>}
        {outcome?.actor && <TechnicalDetails text={outcome.actor} words={words} />}
        {(outcome?.kind === 'delivered' || outcome?.kind === 'undone') && <>
          {outcome.delivery?.designName && <p><bdi>{outcome.delivery.designName}</bdi></p>}
          {evidence ? <ul className="space-y-1">
            {evidence.rows.map((row, index) => <li key={index} className="break-words">
              <bdi>{row.title}</bdi> · {row.kind === 'measured' ? words.workItemsGoalCheckPass
                : row.kind === 'accepted' ? fill(words.workItemsDeliveryAccepted, { person: actorName(evidence.reviewer, words) })
                : row.kind === 'unchecked' ? words.workItemsDeliveryUnchecked
                : row.kind === 'waived' ? (row.actor && row.reason
                  ? fill(words.workItemsDeliveryWaivedBy, { person: actorName(row.actor, words) }) : words.workItemsDeliveryWaiverUnavailable)
                : words.workItemsDeliveryEvidenceUnavailable}
              {row.measured != null && ` · ${number.format(row.measured)} mm³`}
              {row.extents?.length ? ` · ${row.extents.map(value => number.format(value)).join(' × ')} mm` : null}
              {row.reason && <p className="whitespace-pre-wrap">{row.reason}</p>}
            </li>)}
          </ul> : <p>{words.workItemsDeliveryEvidenceUnavailable}</p>}
        </>}
        {!fact && !goal.target && next.kind !== 'setTarget' && next.kind !== 'noTarget' && <p>{words.workItemsGoalNoDestination}</p>}</> },
  ];
  return <section data-goal-flow className="space-y-2">
    <p className="break-words text-sm" role="status">{next.state}</p>
    {stalled && <p className="break-words text-sm">{goal.assistantAvailable === false ? words.workItemsGoalContinueUnavailable : words.workItemsGoalContinueMissed}</p>}
    {goal.designName && <p className="break-words text-sm"><bdi>{goal.designName}</bdi></p>}
    {steps.map((step, index) => {
      const body = <div className="space-y-2 pt-2 text-sm">{step.content}</div>;
      const classes = 'rounded-md border border-border p-3';
      if (index < next.step) return <details key={step.id} data-goal-step={step.id} className={classes}>
        <summary className="cursor-pointer text-sm font-semibold">{step.title}</summary>{body}
      </details>;
      const show = index === next.step || (goal.legacy && step.id === 'delivery');
      return <section key={step.id} data-goal-step={step.id} className={classes} aria-current={index === next.step ? 'step' : undefined}>
        <h3 className="text-sm font-semibold">{step.title}</h3>
        {show ? body : <p className="text-xs text-muted-foreground">{step.later}</p>}
        {index === next.step && nextAction}
      </section>;
    })}
  </section>;
}
