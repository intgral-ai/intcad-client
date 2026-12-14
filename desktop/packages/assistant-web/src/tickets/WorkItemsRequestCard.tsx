import { useEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { post } from '../host';
import type { RequestConstraint, WorkItemsGoalProgress, WorkItemsHumanAnswer, WorkItemsHumanRequest, WorkItemsInbox } from '../host';
import { destinationChoices, workItemRequestId } from './shared';
import { WorkItemsReview } from './WorkItemsReview';

type Props = { inbox: WorkItemsInbox; goal: WorkItemsGoalProgress; context?: string; activation?: string };
type Draft = {
  seen: string; title: string; kind: RequestConstraint['kind']; design: string;
  values: [string, string, string]; largerUnits: boolean;
};

export function RequirementText({ description, quote, descriptionLabel }: {
  description?: string | null; quote?: string | null; descriptionLabel: string;
}) {
  return <>
    {description && <dl>
      <dt className="text-xs font-medium">{descriptionLabel}</dt>
      <dd className="whitespace-pre-wrap break-words">{description}</dd>
    </dl>}
    {quote && <blockquote className="whitespace-pre-wrap break-words border-s-2 border-border ps-2">{quote}</blockquote>}
  </>;
}

/** The shared request list is a projection, including what remains after an answer. */
export function WorkItemsRequestCards({ inbox, goal, context, activation }: Props) {
  const words = inbox.words;
  if (!words || !inbox.humanControlsReady) return null;
  const rows = inbox.requests.filter(row => row.goal === goal.goal && (row.kind !== 'setTarget' || goal.targetChoices?.length));
  return <>
    {rows.map(row => <WorkItemsRequestCard key={`${row.kind}/${row.item}`} inbox={inbox} goal={goal} row={row} context={context} activation={activation} />)}
    <WorkItemsResponse inbox={inbox} goal={goal.goal} />
  </>;
}

function WorkItemsResponse({ inbox, goal, item }: { inbox: WorkItemsInbox; goal: string; item?: string }) {
  const { lastResponse: response, words } = inbox;
  if (!response || !words || (item ? response.item !== item : response.goal !== goal)) return null;
  return <p role="status" className="text-sm">
    {response.error ? words[response.error] : response.skippedGoals?.length ? words.partial : words.recorded}
  </p>;
}

/** Same controls and revision pin in the goal panel and in the bound conversation. */
export function WorkItemsRequestCard({ inbox, goal, row, context, activation, editOnly = false, onClose, review }: Props & {
  row: WorkItemsHumanRequest; editOnly?: boolean; onClose?: () => void; review?: { title: string; back: string };
}) {
  const words = inbox.words!;
  const designs = inbox.designs ?? [];
  const constraint = row.constraint;
  const designPath = constraint && 'design' in constraint ? constraint.design : undefined;
  const designName = designs.find(design => design.path === designPath)?.name
    ?? designPath?.split('/').at(-1)?.replace(/\.[^.]+$/, '');
  const submission = useRef<string>();
  const [submitting, setSubmitting] = useState(false);
  const initialDraft = (): Draft => ({
    seen: row.seen ?? '', title: row.title, kind: constraint?.kind ?? 'manual',
    design: constraint && 'design' in constraint ? constraint.design : designs[0]?.path ?? '',
    values: constraint?.kind === 'envelope' ? constraint.max_mm.map(String) as Draft['values']
      : [constraint?.kind === 'volume' ? String(constraint.max_mm3) : '', '', ''],
    largerUnits: false,
  });
  const [draft, setDraft] = useState<Draft | null>(() => editOnly ? initialDraft() : null);
  const [choice, setChoice] = useState<{ seen?: string; value: string }>();
  const selected = choice?.seen === row.seen ? choice?.value ?? '' : '';
  const enabled = !inbox.readOnly && inbox.loaded && row.answerable !== false && !goal.legacy && !goal.readOnly;
  const send = (response?: WorkItemsHumanAnswer) => {
    if (inbox.generation == null || !row.seen) return;
    const target = { context, activation, generation: inbox.generation, goal: row.goal, item: row.item, seen: row.seen };
    if (!response) post({ type: 'ticket_work_items_request_open', ...target });
    else if (enabled) {
      const id = workItemRequestId();
      if (response.kind === 'edit') {
        if (submission.current) return;
        submission.current = id;
        setSubmitting(true);
      }
      post({ type: 'ticket_work_items_request_respond', ...target, response, submission: id });
    }
  };
  const stale = !!draft && draft.seen !== row.seen;
  const editing = enabled && !stale && !submitting;
  const response = inbox.lastResponse;
  useEffect(() => {
    if (submission.current && response?.submission === submission.current && response.operation === 'edit') {
      submission.current = undefined;
      setSubmitting(false);
      if (!response.error) setDraft(null);
    }
  }, [response]);
  const validModel = designs.some(design => design.path === draft?.design);
  const values = draft?.values.map(Number) ?? [];
  let bound: RequestConstraint | null = null;
  if (draft) {
    if (draft.kind === 'manual') bound = { kind: 'manual' };
    if (draft.kind === 'volume' && validModel && values[0] > 0) {
      const max = values[0] * (draft.largerUnits ? 1000 : 1);
      if (max <= 1e12) bound = { kind: 'volume', design: draft.design, max_mm3: max };
    }
    if (draft.kind === 'envelope' && validModel) {
      const dimensions = values.map(value => value * (draft.largerUnits ? 10 : 1));
      if (dimensions.every(value => value > 0 && value <= 1e9)) {
        bound = { kind: 'envelope', design: draft.design, max_mm: [dimensions[0], dimensions[1], dimensions[2]] };
      }
    }
  }
  const targets = destinationChoices(words, goal.targetChoices ?? []);
  const selector = row.kind === 'setTarget';
  const action = {
    confirm: words.confirm, carry: words.carry, choose: words.review, setTarget: words.target,
  }[row.kind];
  const submit = () => {
    if (!draft || !editing || !bound || !draft.title.trim()) return;
    send({ kind: 'edit', title: draft.title.trim(), constraint: bound });
  };
  const Editor = review ? 'div' : 'form';
  const card = <section data-work-items-request className="min-w-0 space-y-2 rounded-md border border-border bg-card p-3 text-sm">
    <h3 className="break-words font-semibold"><bdi>{row.title}</bdi></h3>
    <RequirementText description={row.description} quote={row.source?.quote} descriptionLabel={words.description} />
    {row.edited && <p>{words.edited}</p>}
    {row.source?.path && <p className="break-words text-xs"><bdi>{row.source.path.split('/').at(-1)}</bdi></p>}
    {constraint && <p>{constraint.kind === 'manual' ? words.manual : words.automatic}</p>}
    {designName && <p className="break-words">{words.design}: <bdi>{designName}</bdi></p>}
    {constraint?.kind === 'volume' && <p>≤ {constraint.max_mm3} mm³</p>}
    {constraint?.kind === 'envelope' && <p>≤ {constraint.max_mm.join(' × ')} mm</p>}
    {editOnly && <WorkItemsResponse inbox={inbox} goal={row.goal} item={row.item} />}
    {draft ? <Editor className="space-y-2" onSubmit={review ? undefined : event => {
      event.preventDefault();
      submit();
    }}>
      <label className="block">{words.title}
        <input className="block w-full rounded border border-border bg-background p-1" value={draft.title}
          maxLength={200} readOnly={!editing} onChange={event => setDraft({ ...draft, title: event.target.value })} />
      </label>
      <label className="block">{words.type}
        <select className="block w-full rounded border border-border bg-background p-1" value={draft.kind} aria-label={words.type}
          aria-disabled={!editing} onChange={event => {
            if (editing) setDraft({ ...draft, kind: event.target.value as Draft['kind'], largerUnits: false });
          }}>
          <option value="manual">{words.manual}</option>
          <option value="volume">{words.volume}</option>
          <option value="envelope">{words.envelope}</option>
        </select>
      </label>
      {draft.kind !== 'manual' && <>
        <label className="block">{words.design}
          <select className="block w-full rounded border border-border bg-background p-1" value={draft.design} aria-label={words.design}
            aria-disabled={!editing} onChange={event => { if (editing) setDraft({ ...draft, design: event.target.value }); }}>
            <option value="">—</option>
            {designs.map(design => <option key={design.path} value={design.path}>{design.name}</option>)}
          </select>
        </label>
        <label className="block">{words.units}
          <select className="block rounded border border-border bg-background p-1" value={draft.largerUnits ? 'cm' : 'mm'} aria-label={words.units}
            aria-disabled={!editing} onChange={event => { if (editing) setDraft({ ...draft, largerUnits: event.target.value === 'cm' }); }}>
            <option value="mm">{draft.kind === 'volume' ? 'mm³' : 'mm'}</option>
            <option value="cm">{draft.kind === 'volume' ? 'cm³' : 'cm'}</option>
          </select>
        </label>
        {(draft.kind === 'volume' ? [words.volume] : [words.axisX, words.axisY, words.axisZ]).map((label, index) =>
          <label key={label} className="block">{label}
            <input type="number" step="any" inputMode="decimal" className="block w-full rounded border border-border bg-background p-1"
              value={draft.values[index]} readOnly={!editing} onChange={event => {
                const values: Draft['values'] = [...draft.values];
                values[index] = event.target.value;
                setDraft({ ...draft, values });
              }} />
          </label>)}
      </>}
      {stale && <p role="status">{words.changed}</p>}
      {!review && <div className="flex flex-wrap gap-2">
        <Button size="sm" type="submit" aria-disabled={!editing || !bound || !draft.title.trim()}>{words.save}</Button>
        <Button size="sm" type="button" variant="ghost" disabled={submitting} onClick={() => { setDraft(null); onClose?.(); }}>{words.cancel}</Button>
      </div>}
    </Editor> : editOnly ? <>
      {inbox.requests.filter(retry => retry.kind === 'carry' && retry.item === row.item).map(retry => {
        const target = inbox.goals.find(candidate => candidate.goal === retry.goal);
        return target && <div key={target.goal}>
          <p>{target.title}</p>
          <WorkItemsRequestCard inbox={inbox} goal={target} row={retry} context={context} activation={activation} />
        </div>;
      })}
      {!review && <Button size="sm" variant="ghost" onClick={onClose}>{words.cancel}</Button>}
    </> : <>
      {selector && <label className="block">{action}
        <select className="block w-full rounded border border-border bg-background p-1" aria-disabled={!enabled} aria-label={action}
            value={selected} onChange={event => { if (enabled) setChoice({ seen: row.seen, value: event.target.value }); }}>
          <option value="">—</option>
          {targets.map(target => <option key={target.name} value={target.name} disabled={target.ambiguous}>{target.label}</option>)}
        </select>
      </label>}
      {selector && targets.some(target => target.ambiguous) && <p>{words.workItemsAcceptDestinationAmbiguous}</p>}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" aria-disabled={row.kind !== 'choose' && (!enabled || (selector && !selected))} onClick={() => {
          if (row.kind === 'choose') send();
          if (row.kind === 'confirm' || row.kind === 'carry') send({ kind: row.kind });
          if (row.kind === 'setTarget' && selected) send({ kind: 'setTarget', name: selected });
        }}>{action}</Button>
        {row.kind === 'confirm' && <Button size="sm" variant="ghost" aria-disabled={!enabled}
          onClick={() => { if (enabled) setDraft(initialDraft()); }}>{words.edit}</Button>}
        {row.kind !== 'choose' && <Button size="sm" variant="ghost" onClick={() => send()}>{words.open}</Button>}
      </div>
    </>}
  </section>;
  return review && onClose ? <WorkItemsReview title={review.title}
    back={{ label: review.back, run: onClose, disabled: submitting }}
    primary={draft ? { label: words.save, run: submit, disabled: !editing || !bound || !draft.title.trim() } : undefined}>
    {card}
  </WorkItemsReview> : card;
}
