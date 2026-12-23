import { useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, post } from '../host';
import type { TicketsState, WorkItemsDecision } from '../host';
import { WorkItemsReview } from './WorkItemsReview';
import { WorkItemsModelPreview } from './WorkItemsModelPreview';

export function WorkItemsDecisionView({ decision, context, words, refreshing }: {
  decision: WorkItemsDecision; context: string; words: TicketsState['strings']; refreshing?: boolean;
}) {
  const [option, setOption] = useState('');
  const [reason, setReason] = useState('');
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState(false);
  const previewButton = useRef<HTMLElement | undefined>(undefined);
  const preview = decision.preview;
  const pin = { context, review: decision.id };
  const selected = decision.options.find(row => row.id === option);
  const canChoose = decision.current !== false && !decision.busy && !decision.readOnly && !refreshing && !sending;
  const close = () => post({ type: 'ticket_work_items_decision_close', ...pin });
  const closePreview = () => {
    if (preview) post({ type: 'ticket_work_items_preview_close', ...pin, option: preview.option });
  };
  useLayoutEffect(() => {
    if (!preview && previewButton.current) {
      previewButton.current.focus();
      previewButton.current = undefined;
    }
  }, [preview?.option, context, decision.id]);
  const verdicts = {
    pending: words.workItemsGoalCheckPending, pass: words.workItemsGoalCheckPass, miss: words.workItemsGoalCheckMiss,
    waived: words.workItemsGoalCheckWaived, uncovered: words.workItemsGoalCheckUncovered, unknown: words.workItemsGoalCheckUnknown,
    requirement_changed: words.workItemsDecisionCheckChanged,
  };
  return <WorkItemsReview title={preview?.title ?? decision.title}
    back={preview ? { label: words.workItemsDecisionBack, run: closePreview }
      : { label: words.workItemsDecisionLater, run: close, disabled: decision.choosing }}
    decline={preview ? undefined : {
      // A real answer, unlike Later: the Decision is answered with no option and nothing excused.
      label: words.workItemsDecisionNone,
      disabled: !canChoose || decision.choosing,
      run: () => {
        setSending(true);
        setRefused(false);
        ask({ type: 'ticket_work_items_decision_choose', ...pin, none: true, reason: reason.trim() }, ok => {
          setSending(false);
          setRefused(!ok);
        });
      },
    }}
    primary={preview ? undefined : {
      label: words.workItemsDecisionChoose,
      disabled: !canChoose || !selected?.ready || !reason.trim(),
      run: () => {
        setSending(true);
        setRefused(false);
        ask({ type: 'ticket_work_items_decision_choose', ...pin, option, reason: reason.trim() }, ok => {
          setSending(false);
          setRefused(!ok);
        });
      },
    }}>
    {preview && <WorkItemsModelPreview key={`${context}/${decision.id}/${preview.option}`} picture={preview.picture}
      title={preview.title} words={words} onMotion={({ mode, dx, dy }) => {
        post({ type: `ticket_work_items_preview_${mode}`, ...pin, option: preview.option, dx, dy });
      }} />}
    <div hidden={!!preview} className="space-y-4">
      {decision.choosing && <p role="status">{words.workItemsDecisionRecording}</p>}
      {decision.description && <p className="whitespace-pre-wrap break-words">{decision.description}</p>}
      {decision.loading && <p role="status">{words.workItemsGoalHomeLoading}</p>}
      {(decision.error || refused || decision.current === false || (!decision.loading && !decision.options.length)) &&
        <p role="alert">{decision.error ?? words.workItemsDecisionUnverified}</p>}
      <div className="grid gap-3 md:grid-cols-2">
        {decision.options.map(row => <section key={row.id} data-work-items-option className="min-w-0 space-y-2 rounded-md border border-border p-3">
          <label className="flex items-start gap-2 font-semibold">
            <input type="radio" value={row.id} checked={option === row.id}
              aria-disabled={!canChoose || !row.ready} onChange={() => { if (canChoose && row.ready) setOption(row.id); }}
              onKeyDown={event => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  if (canChoose && row.ready) setOption(row.id);
                }
              }} />
            <bdi>{row.title}</bdi>
          </label>
          {row.picture ? <img draggable={false} alt={row.title} className="max-h-48 w-full object-contain"
            src={`data:image/png;base64,${row.picture}`} /> : <p className="text-sm">{words.workItemsDecisionNoPicture}</p>}
          {row.canPreview && <Button type="button" size="sm" variant="subtle" onClick={event => {
            previewButton.current = event.currentTarget;
            ask({ type: 'ticket_work_items_preview_open', ...pin, option: row.id }, ok => setRefused(!ok));
          }}>{words.workItemsDecisionPreview}</Button>}
          {row.note && <p className="whitespace-pre-wrap break-words text-sm">{row.note}</p>}
          {!row.ready && <p className="text-sm">{row.requirementChanged
            ? words.workItemsDecisionRequirementChanged : words.workItemsDecisionUnverified}</p>}
          <ul className="space-y-1 text-sm">{row.checks.map((check, index) => <li key={index} className="break-words">
            {check.title && <bdi>{check.title}: </bdi>}<span>{verdicts[check.verdict]}</span>
            {check.measured != null && ` · ${check.measured} mm³`}
            {check.extents?.length && ` · ${check.extents.join(' × ')} mm`}
            {check.waiver && <strong className="block">{words.workItemsDecisionWaiver}</strong>}
          </li>)}</ul>
        </section>)}
      </div>
      <label className="block text-sm">{words.workItemsDecisionReason}
        <textarea className="mt-1 block w-full rounded border border-border bg-background p-2" rows={3}
          maxLength={500} value={reason} readOnly={!canChoose} onChange={event => setReason(event.target.value)} />
      </label>
    </div>
  </WorkItemsReview>;
}
