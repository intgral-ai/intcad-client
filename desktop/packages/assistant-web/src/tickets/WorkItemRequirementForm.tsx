import { useEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { Notice } from '@/ds/components/Notice';
import { ErrorNotice } from './ErrorNotice';
import { post, ticketWriteRefusal } from '../host';
import { GitIdentity } from './GitIdentity';
import type { TicketsState, WorkItemDefinitionPin, WorkItemRequirementReceipt, WorkItemsSnapshot } from '../host';

/** The most a goal's typed whole-design volume may be, in mm³; the native write refuses more. */
const MAX_VOLUME_MM3 = 1e12;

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
  const [timedOut, setTimedOut] = useState(false);
  const titleInput = useRef<HTMLInputElement>(null);
  const received = view.requirementReceipt;
  const denied = ticketWriteRefusal(writeRefusals, 'ticket_work_items_requirement_add', context, request, words);
  const reply: WorkItemRequirementReceipt | null = request && received?.request === request ? received
    : denied && request ? { request, status: 'refused', error: denied, identity: false } : null;
  const waiting = request !== null && !reply && !timedOut;
  const missingReceipt = request !== null && !reply && timedOut;
  // A missed receipt keeps the submission locked. A later read of the same goal version shows
  // nothing was written, so the draft can be sent again; a moved version may already hold it.
  const timedOutView = useRef<WorkItemsSnapshot | null>(null);
  const timedOutPin = useRef<string | null>(null);
  useEffect(() => {
    if (!missingReceipt) {
      timedOutView.current = null;
      timedOutPin.current = null;
      return;
    }
    if (timedOutView.current === null) {
      timedOutView.current = view;
      timedOutPin.current = pin.tip;
    }
  }, [missingReceipt, view, pin.tip]);
  useEffect(() => {
    if (!missingReceipt || timedOutView.current === null || view === timedOutView.current) return;
    if (pin.tip === timedOutPin.current) {
      setRequest(null);
      setTimedOut(false);
    }
  }, [missingReceipt, view, pin.tip]);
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
        <Button type="button" size="sm" variant="ghost" disabled={waiting} onClick={onClose}>{words.workItemsRequirementCancel}</Button>
      </div>
    </form>
  );
}
