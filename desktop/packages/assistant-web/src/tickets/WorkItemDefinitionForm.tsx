import { RefreshCw } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { Notice } from '@/ds/components/Notice';
import { Textarea } from '@/ds/components/Textarea';
import { ask, lastTickets, post, ticketWriteRefusal } from '../host';
import type { TicketsState, WorkItemDefinitionKind, WorkItemDefinitionPin, WorkItemDefinitionReceipt, WorkItemsDesignChoice, WorkItemsGoalProgress, WorkItemsInbox, WorkItemsPendingHandoff, WorkItemsSnapshot } from '../host';
import { DefinitionNotice } from './WorkItemDefinitionMessages';
import { GitIdentity } from './GitIdentity';
import { TechnicalDetails } from './ErrorNotice';
import { limitDraft, limitOf, RequirementLimitFields } from './RequirementLimit';
import type { LimitDraft } from './RequirementLimit';
import { workItemRequestId } from './shared';
import { WorkItemsReview } from './WorkItemsReview';

type Recorded = Extract<WorkItemDefinitionReceipt, { status: 'recorded' }>;
export type DefinitionEditor = { pin: WorkItemDefinitionPin } & (
  | { operation: 'create'; goalOnly?: boolean; title?: string; description?: string; resume?: WorkItemsPendingHandoff }
  | { operation: 'edit'; item: string; title: string; description: string; goal?: boolean }
);

const requirementLines = (text: string) => text.split(/\r?\n/).map(line => line.trim()).filter(Boolean);

/** Where each requirement line's own words sit in the field's text, in the order of the lines. */
function requirementRanges(text: string): { from: number; to: number }[] {
  const ranges: { from: number; to: number }[] = [];
  let at = 0;
  for (const raw of text.split('\n')) {
    const line = raw.replace(/\r$/, '');
    const own = line.trim();
    if (own) {
      const from = at + line.indexOf(own);
      ranges.push({ from, to: from + own.length });
    }
    at += raw.length + 1;
  }
  return ranges;
}

/**
 * Whether a changed line is still the same requirement being edited. The test is that part of
 * the old line survives in place: it still begins or still ends as it did, so what changed is
 * what the person typed, corrected or pasted inside it. A line that shares neither its first
 * nor its last character with the old one has nothing left of it; it is a new requirement.
 */
function editedWithin(before: string, after: string) {
  return before[0] === after[0] || before[before.length - 1] === after[after.length - 1];
}

/**
 * Keep each requirement's limit with its own words while the person edits the list. Lines
 * that did not change keep theirs. A limit stays with a changed line only when exactly one
 * line became exactly one line, by an edit within that line (`editedWithin`), and the edit did
 * not replace the whole line at once (`replacedWhole`: the selection that was typed or pasted
 * over covered all of its words). Every other change (lines added, removed, split, joined,
 * several replaced at once, or one replaced by another) resets the changed lines to plain
 * text: a limit is never moved onto different words. `cleared` says a limit the person had
 * set was dropped that way; `changed` names the lines of the new list the edit touched, or where removed lines were.
 */
function realignLimits(before: string[], after: string[], limits: LimitDraft[], replacedWhole: (line: number) => boolean):
{ limits: LimitDraft[]; cleared: boolean; changed: number[] } {
  const plain = () => limitDraft(null, '');
  const at = (index: number) => limits[index] ?? plain();
  let head = 0;
  while (head < before.length && head < after.length && before[head] === after[head]) head++;
  let tail = 0;
  while (tail < before.length - head && tail < after.length - head
    && before[before.length - 1 - tail] === after[after.length - 1 - tail]) tail++;
  const changedBefore = before.length - head - tail;
  const changedAfter = after.length - head - tail;
  const typing = changedBefore === 1 && changedAfter === 1
    && editedWithin(before[head], after[head]) && !replacedWhole(head);
  return {
    limits: [
      ...Array.from({ length: head }, (_, index) => at(index)),
      ...Array.from({ length: changedAfter }, () => typing ? at(head) : plain()),
      ...Array.from({ length: tail }, (_, index) => at(before.length - tail + index)),
    ],
    cleared: !typing && Array.from({ length: changedBefore }, (_, index) => at(head + index)).some(limit => limit.kind !== 'manual'),
    changed: changedAfter ? Array.from({ length: changedAfter }, (_, index) => head + index) : changedBefore ? [head] : [],
  };
}

export function GoalHandoffForm({ editor, context, designs, receipt, pending, inbox, words, canWrite, visible, onClose, onPark, onLocked, openAssistant }: {
  editor: Extract<DefinitionEditor, { operation: 'create' }>; context: string; designs: WorkItemsDesignChoice[];
  receipt?: WorkItemDefinitionReceipt | null; inbox?: WorkItemsInbox; words: TicketsState['strings'];
  pending?: string | null;
  openAssistant: (goal: WorkItemsGoalProgress, autoOpen?: boolean) => void;
  canWrite: boolean; visible: boolean; onClose: (receipt?: Recorded) => void; onPark: () => void; onLocked: (locked: boolean) => void;
}) {
  const [description, setDescription] = useState(editor.resume ? editor.resume.description : [editor.title, editor.description].filter(Boolean).join('\n\n'));
  const [design, setDesign] = useState(editor.resume ? editor.resume.design : designs[0]?.path ?? '');
  const resumed = editor.resume?.requirements ?? [];
  const [requirements, setRequirements] = useState(resumed.map(row => typeof row === 'string' ? row : row.text).join('\n'));
  // How each requirement line is checked, in the order of the lines.
  const [limits, setLimits] = useState<LimitDraft[]>(() => resumed.map(row => limitDraft(typeof row === 'string' ? null : row.constraint, '')));
  // An edit to the list dropped a limit the person had set: the lines it was dropped from.
  // Said while they finish those lines, until they set a limit or edit another line.
  const [clearedLines, setClearedLines] = useState<number[] | null>(null);
  const limitsCleared = clearedLines !== null;
  const requirementsField = useRef<HTMLTextAreaElement>(null);
  // The selection the next input replaces, read before the field changes.
  const replacing = useRef<{ from: number; to: number } | null>(null);
  useEffect(() => {
    const field = requirementsField.current;
    if (!field) return;
    const note = () => { replacing.current = { from: field.selectionStart, to: field.selectionEnd }; };
    field.addEventListener('beforeinput', note);
    return () => field.removeEventListener('beforeinput', note);
  }, []);
  const [extract, setExtract] = useState(editor.resume ? editor.resume.extract : false);
  const [request, setRequest] = useState<string | null>(editor.resume ? editor.resume.request : null);
  const [sending, setSending] = useState(false);
  const [noAnswer, setNoAnswer] = useState(false);
  const [checking, setChecking] = useState(false);
  const submittedActivation = useRef<string>();
  const intent = useRef<HTMLTextAreaElement>(null);
  const current = receipt?.request === request ? receipt : null;
  // A partial record is finished by submitting this same request again, not by starting another.
  // A resumed partial keeps its request; a lost receipt is not a reason to wait forever.
  const partial = current?.status === 'partial' && !noAnswer ? current : null;
  const resuming = editor.resume !== undefined;
  const verificationNeeded = !partial && !resuming && (!!pending || current?.status === 'unverified' || noAnswer);
  const busy = sending || (request !== null && !noAnswer && !current && !resuming);
  const saved = current?.status === 'recorded';
  const acted = useRef(false);
  const lines = requirementLines(requirements);
  // A limit typed here applies to the design this goal is for, so it follows that choice.
  const checks = lines.map((_, at) => limitOf({ ...(limits[at] ?? limitDraft(null, '')), design }, designs));
  const limitWords = inbox?.words;
  const problems = {
    design: null, volume: words.workItemsHandoffVolumeInvalid, envelope: words.workItemsHandoffEnvelopeInvalid,
    tooLarge: words.workItemsHandoffLimitTooLarge,
  };
  const ready = description.trim() && designs.some(choice => choice.path === design) && lines.length <= 64
    && lines.every(line => new TextEncoder().encode(line).length <= 800) && checks.every(check => 'bound' in check);
  useEffect(() => { if (visible) intent.current?.focus(); }, [visible]);
  useLayoutEffect(() => { onLocked(busy || verificationNeeded); }, [busy, verificationNeeded, onLocked]);
  useEffect(() => {
    if (current?.status !== 'absent') return;
    setRequest(null);
    setNoAnswer(false);
  }, [current]);
  useEffect(() => {
    if (!saved || acted.current) return;
    const autoOpen = submittedActivation.current !== undefined && submittedActivation.current === lastTickets()?.ticketActivation;
    const goal = inbox?.loaded ? inbox.goals.find(goal => goal.goal === current.item) : undefined;
    if (autoOpen && canWrite && !goal) return;
    acted.current = true;
    if (autoOpen && canWrite && goal) openAssistant(goal, true);
    onClose(current);
  }, [saved, current, inbox, canWrite, openAssistant, onClose]);

  return <form hidden={!visible} className="space-y-3 rounded-lg border border-border bg-card p-3" onSubmit={event => {
    event.preventDefault();
    if (!canWrite || busy || verificationNeeded || !ready || saved) return;
    const id = request ?? workItemRequestId();
    submittedActivation.current = lastTickets()?.ticketActivation;
    setRequest(id);
    setNoAnswer(false);
    setSending(true);
    const answer = (ok: boolean) => { setSending(false); setNoAnswer(!ok); };
    // A plain requirement is sent as its text, as before; one with a limit carries it.
    const typed = lines.map((text, at) => {
      const check = checks[at];
      return 'bound' in check && check.bound.kind !== 'manual' ? { text, constraint: check.bound } : text;
    });
    ask({ type: 'ticket_work_items_delegate_goal', context, request: id, draft: { description, design, requirements: typed, extract } }, answer);
  }}>
    <h2 className="text-sm font-semibold">{words.workItemsGoalNew}</h2>
    <fieldset disabled={request !== null || !canWrite} className="space-y-2">
      <label className="block text-sm font-medium" htmlFor="work-item-title">{words.workItemsHandoffIntent}</label>
      <Textarea ref={intent} id="work-item-title" value={description} maxLength={2000} rows={3} required onChange={event => setDescription(event.target.value)} />
      <label className="block text-sm font-medium" htmlFor="work-item-goal-design">{words.workItemsHandoffDesign}</label>
      <select id="work-item-goal-design" value={design} onChange={event => setDesign(event.target.value)}
        required className="w-full rounded border border-border bg-background px-2 py-1 text-sm">
        {!designs.length && <option value="">—</option>}
        {designs.map(choice => <option key={choice.path} value={choice.path}>{choice.name}</option>)}
      </select>
      <label className="block text-sm font-medium" htmlFor="work-item-goal-requirements">{words.workItemsHandoffRequirements}</label>
      <Textarea ref={requirementsField} id="work-item-goal-requirements" value={requirements} rows={3} maxLength={8000} onChange={event => {
        const replaced = replacing.current;
        replacing.current = null;
        const ranges = requirementRanges(requirements);
        // Typed or pasted over a selection that covered all of that line's words.
        const replacedWhole = (line: number) => !!replaced && replaced.to > replaced.from && !!ranges[line]
          && replaced.from <= ranges[line].from && replaced.to >= ranges[line].to;
        const realigned = realignLimits(lines, requirementLines(event.target.value), limits, replacedWhole);
        setLimits(realigned.limits);
        if (realigned.cleared) setClearedLines(realigned.changed);
        // Finishing a line whose limit was cleared keeps the notice; any other edit answers it.
        else if (realigned.changed.length && !(realigned.changed.length === 1 && clearedLines?.includes(realigned.changed[0]))) setClearedLines(null);
        setRequirements(event.target.value);
      }} />
      {limitWords && lines.length > 0 && <div data-work-items-handoff-checks className="space-y-2">
        <p className="text-sm font-medium">{words.workItemsHandoffChecks}</p>
        <p className="text-xs text-muted-foreground">{words.workItemsHandoffChecksHint}</p>
        {limitsCleared && <p role="status" className="text-sm">{words.workItemsHandoffLimitsCleared}</p>}
        {lines.map((line, at) => {
          const check = checks[at];
          const problem = 'problem' in check ? problems[check.problem] : null;
          return <fieldset key={at} data-work-items-handoff-requirement className="min-w-0 space-y-1 rounded border border-border p-2 text-sm">
            <legend className="break-words px-1"><bdi>{line}</bdi></legend>
            <RequirementLimitFields draft={{ ...(limits[at] ?? limitDraft(null, '')), design }} words={limitWords} designs={designs}
              editing fixedDesign onChange={next => {
                setLimits(lines.map((_, index) => index === at ? next : limits[index] ?? limitDraft(null, '')));
                setClearedLines(null);
              }} />
            {problem && <p role="alert">{problem}</p>}
          </fieldset>;
        })}
      </div>}
      <label className="flex items-start gap-2 text-sm">
        <input type="checkbox" checked={extract} onChange={event => setExtract(event.target.checked)} className="mt-1" />
        {words.workItemsHandoffExtract}
      </label>
    </fieldset>
    {busy && <p role="status" className="text-sm">{words.workItemsHandoffRecording}</p>}
    {partial && <div role="status" className="space-y-1 text-sm">
      <p>{words.workItemsHandoffPartial}</p>
      <ul className="list-disc pl-5">{partial.recorded.map((title, at) => <li key={at}>{title}</li>)}</ul>
    </div>}
    {current?.status === 'recorded' && <p role="status" className="text-sm">{words.workItemsHandoffRecorded}</p>}
    {verificationNeeded && <p role="alert" className="text-sm">{words.workItemsHandoffUnlinked}</p>}
    {current?.status === 'unverified' && <TechnicalDetails words={words} text={current.error.details} />}
    <div className="flex flex-wrap gap-2">
      {!saved && <Button type="submit" size="sm" disabled={!canWrite || busy || verificationNeeded || !ready}>{words.workItemsHandoffSubmit}</Button>}
      {pending && <Button type="button" size="sm" disabled={checking} onClick={() => {
        submittedActivation.current = undefined;
        setChecking(true);
        ask({ type: 'ticket_work_items_delegate_goal_check', context, request: pending }, () => setChecking(false));
      }}>{words.workItemsHandoffRecheck}</Button>}
      <Button type="button" size="sm" variant="ghost" onClick={() => {
        if (busy || verificationNeeded) onPark();
        else onClose();
      }}>{words.workItemsCancel}</Button>
    </div>
  </form>;
}

type Version = {
  pin: WorkItemDefinitionPin;
  definition?: { item: string; title: string; description: string };
};

function currentVersion(view: WorkItemsSnapshot, editor: DefinitionEditor): Version | null {
  if (editor.operation === 'create') return view.createBase ? { pin: view.createBase } : null;
  const detail = view.detail;
  if (detail?.id !== editor.item || !detail.editTarget || detail.definition?.id !== editor.item) return null;
  return { pin: detail.editTarget, definition: {
    item: detail.id, title: detail.definition.title, description: detail.definition.description ?? '',
  } };
}

function samePin(a: WorkItemDefinitionPin, b?: WorkItemDefinitionPin | null) {
  return a.reference === b?.reference && a.tip === b?.tip;
}

function sameVersion(a: Version, b: Version | null) {
  return samePin(a.pin, b?.pin) && a.definition?.item === b?.definition?.item
    && a.definition?.title === b?.definition?.title && a.definition?.description === b?.definition?.description;
}

function Pin({ pin, label }: { pin: WorkItemDefinitionPin; label: string }) {
  return <dl className="space-y-1 rounded-md border border-border p-2">
    <dt className="text-xs font-medium">{label}</dt>
    <dd className="break-all font-mono text-xs">{pin.reference}</dd>
    <dd className="break-all font-mono text-xs text-muted-foreground">{pin.tip}</dd>
  </dl>;
}

export function WorkItemDefinitionForm({ editor, view, words, visible, canWrite, onClose, writeRefusals, onLocked, readNotice, descriptionOnly }: {
  editor: DefinitionEditor; view: WorkItemsSnapshot; words: TicketsState['strings']; canWrite: boolean;
  visible: boolean;
  readNotice?: string;
  descriptionOnly?: boolean;
  onClose: (receipt?: Recorded) => void;
  writeRefusals?: TicketsState['ticketWriteRefusals'];
  /** Whether the form holds a write whose outcome is unknown; the page keeps its draft then. */
  onLocked: (locked: boolean) => void;
}) {
  const { context } = view;
  const { operation } = editor;
  const [pin, setPin] = useState(editor.pin);
  const [title, setTitle] = useState(editor.title ?? '');
  const [description, setDescription] = useState(editor.description ?? '');
  const [kind, setKind] = useState<WorkItemDefinitionKind>('ticket');
  const [reviewRequired, requireReview] = useState(false);
  const [reviewed, setReviewed] = useState<Version | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [request, setRequest] = useState<string | null>(null);
  const submittedRead = useRef<number | undefined>(undefined);
  const [timedOut, setTimedOut] = useState(false);
  const [lastReply, setLastReply] = useState<WorkItemDefinitionReceipt | null>(null);
  const titleInput = useRef<HTMLInputElement>(null);
  const live = currentVersion(view, editor);
  const received = view.definitionReceipt;
  const matched = received?.request === request && received.operation === operation ? received : null;
  const denied = ticketWriteRefusal(writeRefusals, operation === 'create' ? 'ticket_work_items_create' : 'ticket_work_items_edit', context, request, words);
  const reply = matched ?? (denied && request
    ? { request, operation, status: 'refused' as const, error: denied, identity: false } : lastReply);
  const waiting = request !== null && !reply && !timedOut;
  const missingReceipt = request !== null && !reply && timedOut;
  const uncertain = reply?.status === 'uncertain' || missingReceipt;
  const locked = waiting || uncertain;
  const reread = submittedRead.current !== undefined && view.readVersion !== undefined
    && view.readVersion > submittedRead.current;
  const pinMoved = !samePin(pin, live?.pin);
  const livePinMoved = live !== null && pinMoved;
  const stale = reviewRequired || pinMoved || reply?.status === 'stale';
  const writable = canWrite && !view.definitionAdmissionError && !view.comparison;
  const baseline = live?.definition;
  const submittedTitle = descriptionOnly ? baseline?.title ?? title : title;
  const changed = operation === 'create' || !baseline || submittedTitle.trim() !== baseline.title || description !== baseline.description;
  const ready = writable && !locked && !refreshing && !stale && changed && !!submittedTitle.trim();
  const reviewOutdated = reviewed !== null && !sameVersion(reviewed, live);
  const candidate = stale && !reviewOutdated ? reviewed : null;

  useEffect(() => { if (visible) titleInput.current?.focus(); }, [visible]);
  useLayoutEffect(() => {
    onLocked(locked);
  }, [onLocked, locked]);
  useEffect(() => {
    if (matched) setLastReply(matched);
  }, [matched]);
  useEffect(() => {
    if (reply?.status === 'recorded') onClose(reply);
  }, [reply, onClose]);
  useEffect(() => {
    if (!request || !reread || !(waiting || uncertain)) return;
    setRequest(null);
    setTimedOut(false);
    setLastReply(null);
  }, [request, reread, waiting, uncertain]);
  useEffect(() => {
    if (livePinMoved || reply?.status === 'stale') requireReview(true);
    if (reviewOutdated) setReviewed(null);
  }, [livePinMoved, reply?.status, reviewOutdated]);
  useEffect(() => {
    if (!request) return;
    const timer = window.setTimeout(() => setTimedOut(true), 10_000);
    return () => window.clearTimeout(timer);
  }, [request]);

  const refresh = () => {
    setRefreshing(true);
    setReviewed(null);
    ask({ type: 'ticket_work_items_refresh', context }, ok => {
      setRefreshing(false);
      const refreshed = lastTickets()?.workItems;
      if (ok && refreshed?.context === context && !refreshed.comparison) {
        setReviewed(currentVersion(refreshed, editor));
      }
    });
  };
  const useUpdated = () => {
    if (!candidate || locked || refreshing || !writable) return;
    setPin(candidate.pin);
    setReviewed(null);
    requireReview(false);
    setRequest(null);
    setLastReply(null);
    titleInput.current?.focus();
  };
  const submit = () => {
    if (!ready) return;
    const next = `definition-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    submittedRead.current = view.readVersion;
    setReviewed(null);
    setRequest(next);
    setLastReply(null);
    setTimedOut(false);
    const text = { title: submittedTitle, description };
    if (editor.operation === 'create') {
      post({ type: 'ticket_work_items_create', context, request: next, draft: { base: pin, kind, ...text } });
    } else {
      post({ type: 'ticket_work_items_edit', context, request: next, draft: { item: editor.item, target: pin, ...text } });
    }
  };
  const kinds = {
    goal: words.workItemsKindGoal, ticket: words.workItemsKindTicket,
    requirement: words.workItemsKindRequirement, decision: words.workItemsKindDecision,
  };
  const fields = <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        {!descriptionOnly && <h2 id="work-item-definition-heading" className="text-sm font-semibold">{operation === 'create' ? words.workItemsNew : words.workItemsEdit}</h2>}
        <Button type="button" size="sm" variant="ghost" icon={<RefreshCw />} disabled={waiting || refreshing || !!view.comparison} onClick={refresh}>{words.workItemsRefresh}</Button>
      </div>
      <Notice variant="warning"><Notice.Message>{words.workItemsDefExclusive}</Notice.Message></Notice>
      {readNotice && <p role="status" className="text-sm">{readNotice}</p>}
      {editor.operation === 'edit' && editor.goal ? <TechnicalDetails text={`${editor.item}\n${pin.reference}\n${pin.tip}`} words={words} /> : <>
        {editor.operation === 'edit' && <p className="break-all font-mono text-xs">{editor.item}</p>}
        <Pin pin={pin} label={operation === 'create' ? words.workItemsBase : words.workItemsEditTarget} />
      </>}
      {stale && !locked && <p role="alert" className="text-sm">{words.workItemsDefStale}</p>}
      {!locked && candidate && <section aria-label={words.workItemsUpdatedPin} className="space-y-2">
        {editor.operation === 'edit' && editor.goal ? <TechnicalDetails text={`${candidate.pin.reference}\n${candidate.pin.tip}`} words={words} />
          : <Pin pin={candidate.pin} label={words.workItemsUpdatedPin} />}
        {candidate.definition && <dl className="space-y-1 rounded-md border border-border p-2 text-sm">
          <dt className="font-medium">{words.workItemsFieldTitle}</dt>
          <dd className="whitespace-pre-wrap break-words">{candidate.definition.title}</dd>
          <dt className="font-medium">{words.workItemsDescription}</dt>
          <dd className="whitespace-pre-wrap break-words">{candidate.definition.description || '—'}</dd>
        </dl>}
      </section>}
      {waiting && <p role="status" className="text-sm">{words.workItemsDefRecording}</p>}
      {missingReceipt && <DefinitionNotice words={words} summary="workItemsDefMissingReceipt" />}
      {reply?.status === 'uncertain' && <DefinitionNotice words={words} context={view.context} summary="workItemsDefUncertain" detail={reply.error} />}
      {reply?.status === 'refused' && <div className="space-y-2">
        <DefinitionNotice words={words} context={view.context} summary="workItemsDefRefused" detail={reply.error} />
        {reply.identity && <GitIdentity context={view.context} words={words} />}
      </div>}
      {operation === 'create' && <div className="space-y-1">
        <label htmlFor="work-item-kind" className="block text-sm font-medium">{words.workItemsKind}</label>
        <select id="work-item-kind" value={kind} disabled={locked}
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
          onChange={event => { const value = event.target.value as WorkItemDefinitionKind; if (Object.hasOwn(kinds, value)) setKind(value); }}>
          {Object.entries(kinds).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
        </select>
      </div>}
      <fieldset className="min-w-0 space-y-2">
        <legend className="text-sm font-semibold">{words.workItemsDefRetainedDraft}</legend>
        {!descriptionOnly && <div className="space-y-1">
          <label htmlFor="work-item-title" className="block text-sm font-medium">{words.workItemsFieldTitle}</label>
          <input ref={titleInput} id="work-item-title" value={title} readOnly={locked} maxLength={200} required
            className="w-full rounded border border-border bg-background px-2 py-1 text-sm focus-visible:outline-2 focus-visible:outline-border-focus"
            onChange={event => setTitle(event.target.value)} />
        </div>}
        <div className="space-y-1">
          <label htmlFor="work-item-description" className="block text-sm font-medium">{words.workItemsDescription}</label>
          <Textarea id="work-item-description" value={description} readOnly={locked} rows={4} maxLength={8000}
            onChange={event => setDescription(event.target.value)} />
        </div>
      </fieldset>
      <div className="flex flex-wrap gap-2">
        {uncertain && <Button type="button" size="sm" variant="ghost" onClick={() => post({ type: 'copy', text: `${title}\n\n${description}` })}>
          {words.workItemsCopyDraft}
        </Button>}
        {!locked && candidate && <Button type="button" size="sm" variant="ghost" disabled={!writable || refreshing} onClick={useUpdated}>
          {words.workItemsUseUpdated}
        </Button>}
        {!descriptionOnly && <>
          <Button type="submit" size="sm" variant="primary" disabled={!ready}>{operation === 'create' ? words.workItemsCreate : words.workItemsSave}</Button>
          <Button type="button" size="sm" variant="ghost" disabled={locked} onClick={() => onClose()}>{words.workItemsCancel}</Button>
        </>}
      </div>
  </div>;
  if (descriptionOnly) return <WorkItemsReview title={words.workItemsManualDescription}
    primary={{ label: words.workItemsSave, run: submit, disabled: !ready }}
    back={{ label: words.workItemsManualBack, run: () => onClose(), disabled: locked }}>{fields}</WorkItemsReview>;
  return (
    <form className="rounded-lg border border-border bg-card p-3" aria-labelledby="work-item-definition-heading"
      onSubmit={event => { event.preventDefault(); submit(); }}>
      {fields}
    </form>
  );
}
