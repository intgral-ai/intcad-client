import { useEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { Notice } from '@/ds/components/Notice';
import { ErrorNotice, TechnicalDetails } from './ErrorNotice';
import { ask, post, ticketWriteRefusal } from '../host';
import { GitIdentity } from './GitIdentity';
import { workItemRequestId } from './shared';
import { WorkItemsReview } from './WorkItemsReview';
import type { TicketsState, WorkItemDefinitionPin, WorkItemRequirementReceipt, WorkItemsRequirementWriteReceipt, WorkItemsDesignChoice, WorkItemsRequirementChange, WorkItemsSnapshot } from '../host';

/** The most a goal's typed whole-design volume may be, in mm³; the native write refuses more. */
const MAX_VOLUME_MM3 = 1e12;

export type RequirementEditor = { seen: string } & (
  | { operation: 'create'; goal: string }
  | { operation: 'edit'; item: string; title: string; volume?: { path: string; max_mm3: number } }
);

export function StandaloneRequirementForm({ editor, context, designs, receipt, words, canWrite, onClose, manual }: {
  editor: RequirementEditor; context: string; designs: WorkItemsDesignChoice[]; receipt?: WorkItemsRequirementWriteReceipt | null;
  words: TicketsState['strings']; canWrite: boolean; onClose: () => void;
  manual?: boolean;
}) {
  const editing = editor.operation === 'edit';
  const [title, setTitle] = useState(editing ? editor.title : '');
  const [volume, setVolume] = useState(editing && !!editor.volume);
  const [path, setPath] = useState((editing && editor.volume?.path) || designs[0]?.path || '');
  const [maximum, setMaximum] = useState(editing && editor.volume ? String(editor.volume.max_mm3) : '');
  const [request, setRequest] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [noAnswer, setNoAnswer] = useState(false);
  const reply = receipt?.request === request ? receipt : null;
  const busy = sending && !reply || !canWrite && request !== null && !reply;
  const uncertain = noAnswer || reply?.status === 'uncertain';
  const saved = reply?.status === 'saved' || reply?.status === 'carryNeeded';
  const max = Number(maximum);
  const ready = title.trim() && (!volume || (
    designs.some(choice => choice.path === path) && Number.isFinite(max) && max > 0 && max <= MAX_VOLUME_MM3
  ));
  const label = editing ? words.workItemsRequirementEdit : words.workItemsStandaloneRequirement;
  const submit = () => {
      if (!canWrite || busy || saved || !ready) return;
      const id = request ?? workItemRequestId();
      const constraint = volume ? { kind: 'volume' as const, path, max_mm3: max } : { kind: 'manual' as const };
      let draft: WorkItemsRequirementChange;
      if (editing) draft = { operation: 'edit', item: editor.item, seen: editor.seen, title, constraint: editor.volume ? constraint : undefined };
      else draft = { ...editor, title, constraint };
      setRequest(id);
      setNoAnswer(false);
      setSending(true);
      ask({ type: 'ticket_work_items_requirement_write', context, request: id, draft }, ok => {
        setSending(false);
        setNoAnswer(!ok);
      });
  };
  const body = <div data-work-items-standalone-requirement className="space-y-2">
    {!manual && <h2 className="text-sm font-semibold">{label}</h2>}
    <fieldset className="space-y-2" disabled={request !== null || !canWrite}>
      <label className="block text-sm" htmlFor="standalone-requirement-title">{words.workItemsRequirementTitle}</label>
      <input id="standalone-requirement-title" value={title} maxLength={200} required
        className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
        onChange={event => setTitle(event.target.value)} />
      {!editing && <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked={volume} onChange={event => setVolume(event.target.checked)} />
        {words.workItemsRequirementVolume}
      </label>}
      {volume && <>
        <label htmlFor="standalone-requirement-design" className="block text-sm">{words.workItemsHandoffDesign}</label>
        <select id="standalone-requirement-design" value={path} onChange={event => setPath(event.target.value)} required
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm">
          {designs.map(choice => <option key={choice.path} value={choice.path}>{choice.name}</option>)}
        </select>
        <label htmlFor="standalone-requirement-max" className="block text-sm">{words.workItemsRequirementMaximum}</label>
        <input id="standalone-requirement-max" type="number" step="any" value={maximum} required
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
          onChange={event => setMaximum(event.target.value)} />
      </>}
    </fieldset>
    {busy && <p role="status" className="text-sm">{words.workItemsHandoffRecording}</p>}
    {uncertain && <p role="alert" className="text-sm">{words.workItemsHandoffUnverified}</p>}
    {reply?.details && <TechnicalDetails words={words} text={reply.details} />}
    {saved && <p role="status" className="text-sm">
      {reply?.status === 'carryNeeded' ? words.workItemsRequirementCarryNeeded : words.workItemsRequirementSaved}
    </p>}
    {!manual && <div className="flex flex-wrap gap-2">
      {!saved && <Button type="submit" size="sm" disabled={!canWrite || busy || !ready}>
        {uncertain ? words.workItemsHandoffRecheck : label}
      </Button>}
      <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={onClose}>{words.workItemsCancel}</Button>
    </div>}
  </div>;
  return manual ? <WorkItemsReview title={label}
    back={{ label: words.workItemsManualBack, run: onClose, disabled: busy }}
    primary={saved ? undefined : { label: uncertain ? words.workItemsHandoffRecheck : label, run: submit, disabled: !canWrite || busy || !ready }}>
    {body}
  </WorkItemsReview> : <form aria-label={label} className="rounded-lg border border-border bg-card p-3"
    onSubmit={event => { event.preventDefault(); submit(); }}>{body}</form>;
}

/** Decision 6's one typed goal requirement: title, a manifest design, and a volume bound. */
export function WorkItemRequirementForm({ view, pin, words, canWrite, onClose, writeRefusals }: {
  view: WorkItemsSnapshot; pin: WorkItemDefinitionPin; words: TicketsState['strings'];
  canWrite: boolean; onClose: () => void;
  writeRefusals?: TicketsState['ticketWriteRefusals'];
}) {
  const { context } = view;
  const models = view.detail?.requirementModels ?? [];
  const [title, setTitle] = useState('');
  const [path, setPath] = useState(models[0] ?? '');
  const [maximum, setMaximum] = useState('');
  const [request, setRequest] = useState<string | null>(null);
  const submittedRead = useRef<number | undefined>(undefined);
  const [timedOut, setTimedOut] = useState(false);
  const titleInput = useRef<HTMLInputElement>(null);
  const received = view.requirementReceipt;
  const denied = ticketWriteRefusal(writeRefusals, 'ticket_work_items_requirement_add', context, request, words);
  const reply: WorkItemRequirementReceipt | null = request && received?.request === request ? received
    : denied && request ? { request, status: 'refused', error: denied, identity: false } : null;
  const waiting = request !== null && !reply && !timedOut;
  const missingReceipt = request !== null && !reply && timedOut;
  const locked = waiting || missingReceipt || reply?.status === 'uncertain';
  const reread = submittedRead.current !== undefined && view.readVersion !== undefined
    && view.readVersion > submittedRead.current;
  useEffect(() => {
    if (!request || !reread || !locked) return;
    setRequest(null);
    setTimedOut(false);
  }, [request, reread, locked]);
  const max = Number(maximum);
  const validMax = Number.isFinite(max) && max > 0 && max <= MAX_VOLUME_MM3;
  const retryable = reply?.status === 'refused' || reply?.status === 'stale';
  const ready = canWrite && !waiting && !missingReceipt && (!reply || retryable) && !!title.trim() && !!path && validMax;
  useEffect(() => { titleInput.current?.focus(); }, []);
  useEffect(() => {
    if (!request) return;
    const timer = window.setTimeout(() => setTimedOut(true), 10_000);
    return () => window.clearTimeout(timer);
  }, [request]);
  const submit = () => {
    if (!ready || !view.detail) return;
    const next = `requirement-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    submittedRead.current = view.readVersion;
    setRequest(next);
    setTimedOut(false);
    post({
      type: 'ticket_work_items_requirement_add', context, request: next,
      draft: { item: view.detail.id, target: pin, title: title.trim(), path, max_mm3: max },
    });
  };
  return (
    <form aria-label={words.workItemsRequirementHeading} data-work-items-requirement-form
      className="space-y-2 rounded-lg border border-border bg-card p-3"
      onSubmit={event => { event.preventDefault(); submit(); }}>
      <h2 className="text-sm font-semibold">{words.workItemsRequirementHeading}</h2>
      <div className="space-y-1">
        <label htmlFor="work-item-requirement-title" className="block text-sm font-medium">{words.workItemsRequirementTitle}</label>
        <input ref={titleInput} id="work-item-requirement-title" value={title} readOnly={waiting} maxLength={200} required
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
          onChange={event => setTitle(event.target.value)} />
      </div>
      <div className="space-y-1">
        <label htmlFor="work-item-requirement-path" className="block text-sm font-medium">{words.workItemsRequirementPath}</label>
        <select id="work-item-requirement-path" value={path} disabled={waiting} required
          aria-describedby="work-item-requirement-path-hint"
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
          onChange={event => setPath(event.target.value)}>
          {!models.length && <option value="">—</option>}
          {models.map(model => <option key={model} value={model}>{model}</option>)}
        </select>
        <p id="work-item-requirement-path-hint" className="text-xs text-muted-foreground">{words.workItemsRequirementPathHint}</p>
      </div>
      <div className="space-y-1">
        <label htmlFor="work-item-requirement-maximum" className="block text-sm font-medium">{words.workItemsRequirementMaximum}</label>
        <input id="work-item-requirement-maximum" type="number" inputMode="decimal" step="any" min="0" value={maximum}
          readOnly={waiting} required aria-describedby="work-item-requirement-maximum-hint"
          className="w-full rounded border border-border bg-background px-2 py-1 text-sm"
          onChange={event => setMaximum(event.target.value)} />
        <p id="work-item-requirement-maximum-hint" className="text-xs text-muted-foreground">{words.workItemsRequirementMaximumHint}</p>
      </div>
      {waiting && <p role="status" className="text-sm">{words.workItemsRequirementRecording}</p>}
      {reply?.status === 'recorded' && <p role="status" className="text-sm">{words.workItemsRequirementRecorded}</p>}
      {reply?.status === 'stale' && <p role="alert" className="text-sm">{words.workItemsRequirementStale}</p>}
      {reply?.status === 'uncertain' && <div className="space-y-1"><p className="text-sm">{words.workItemsRequirementUncertain}</p><ErrorNotice error={reply.error} words={words} context={view.context} /></div>}
      {missingReceipt && <Notice variant="destructive"><Notice.Message>{words.workItemsRequirementUncertain}</Notice.Message></Notice>}
      {reply?.status === 'refused' && <div className="space-y-1"><p className="text-sm">{words.workItemsRequirementRefused}</p><ErrorNotice error={reply.error} words={words} context={view.context} /></div>}
      {reply?.status === 'refused' && reply.identity && (
        <GitIdentity context={context} words={words} />
      )}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" variant="primary" disabled={!ready}>{words.workItemsRequirementCreate}</Button>
        <Button type="button" size="sm" variant="ghost" disabled={locked} onClick={onClose}>{words.workItemsRequirementCancel}</Button>
      </div>
    </form>
  );
}
