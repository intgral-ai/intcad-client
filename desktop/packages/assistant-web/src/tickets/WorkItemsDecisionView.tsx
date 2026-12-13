import { useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, post } from '../host';
import type { TicketsState, WorkItemsDecision } from '../host';
import { WorkItemsReview } from './WorkItemsReview';

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-24, 0], ArrowRight: [24, 0], ArrowUp: [0, -24], ArrowDown: [0, 24],
};

export function WorkItemsDecisionView({ decision, context, words, refreshing }: {
  decision: WorkItemsDecision; context: string; words: TicketsState['strings']; refreshing?: boolean;
}) {
  const [option, setOption] = useState('');
  const [reason, setReason] = useState('');
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState(false);
  const previewButton = useRef<HTMLElement>();
  const orbitSurface = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number }>();
  const preview = decision.preview;
  const pin = { context, review: decision.id };
  const selected = decision.options.find(row => row.id === option);
  const canChoose = decision.current !== false && !decision.busy && !decision.readOnly && !refreshing && !sending;
  const close = () => post({ type: 'ticket_work_items_decision_close', ...pin });
  const closePreview = () => {
    if (preview) post({ type: 'ticket_work_items_preview_close', ...pin, option: preview.option });
  };
  useLayoutEffect(() => {
    if (preview) orbitSurface.current?.focus();
    else if (previewButton.current) {
      previewButton.current.focus();
      previewButton.current = undefined;
    }
  }, [preview?.option]);

  const orbit = (dx: number, dy: number) => {
    if (preview && (dx || dy)) post({ type: 'ticket_work_items_preview_orbit', ...pin, option: preview.option, dx, dy });
  };
  const verdicts = {
    pending: words.workItemsGoalCheckPending, pass: words.workItemsGoalCheckPass, miss: words.workItemsGoalCheckMiss,
    waived: words.workItemsGoalCheckWaived, uncovered: words.workItemsGoalCheckUncovered, unknown: words.workItemsGoalCheckUnknown,
  };
  return <WorkItemsReview title={preview?.title ?? decision.title}
    back={preview ? { label: words.workItemsDecisionBack, run: closePreview }
      : { label: words.workItemsDecisionLater, run: close, disabled: decision.choosing }}
    decline={preview ? undefined : { label: words.workItemsDecisionNone, run: close, disabled: decision.choosing }}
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
    {preview && <div ref={orbitSurface} tabIndex={0} role="region" aria-label={words.workItemsDecisionOrbit}
      className="mx-auto flex h-full max-w-4xl touch-none flex-col items-center justify-center gap-3"
      onPointerDown={event => {
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { x: event.clientX, y: event.clientY };
      }}
      onPointerCancel={() => { drag.current = undefined; }}
      onPointerUp={event => {
        const start = drag.current;
        drag.current = undefined;
        if (start) orbit(event.clientX - start.x, event.clientY - start.y);
      }}
      onKeyDown={event => {
        const direction = arrows[event.key];
        if (!direction) return;
        event.preventDefault();
        orbit(...direction);
      }}>
      {preview.picture ? <img draggable={false} alt={preview.title} className="min-h-0 w-full flex-1 object-contain"
        src={`data:image/png;base64,${preview.picture}`} /> : <p>{words.workItemsDecisionNoPicture}</p>}
      <p className="text-sm text-muted-foreground">{words.workItemsDecisionOrbit}</p>
    </div>}
    <div hidden={!!preview} className="space-y-4">
      {decision.description && <p className="whitespace-pre-wrap break-words">{decision.description}</p>}
      {decision.loading && <p role="status">{words.workItemsGoalHomeLoading}</p>}
      {(decision.error || refused || decision.current === false || (!decision.loading && !decision.options.length)) &&
        <p role="alert">{decision.error ?? words.workItemsDecisionUnverified}</p>}
      <div className="grid gap-3 md:grid-cols-2">
        {decision.options.map(row => <section key={row.id} data-work-items-option className="min-w-0 space-y-2 rounded-md border border-border p-3">
          <label className="flex items-start gap-2 font-semibold">
            <input type="radio" name="decision-option" value={row.id} checked={option === row.id}
              aria-disabled={!canChoose || !row.ready} onChange={() => { if (canChoose && row.ready) setOption(row.id); }} />
            <bdi>{row.title}</bdi>
          </label>
          {row.picture ? <img draggable={false} alt={row.title} className="max-h-48 w-full object-contain"
            src={`data:image/png;base64,${row.picture}`} /> : <p className="text-sm">{words.workItemsDecisionNoPicture}</p>}
          {row.canPreview && <Button type="button" size="sm" variant="secondary" onClick={event => {
            previewButton.current = event.currentTarget;
            ask({ type: 'ticket_work_items_preview_open', ...pin, option: row.id }, ok => setRefused(!ok));
          }}>{words.workItemsDecisionPreview}</Button>}
          {row.note && <p className="whitespace-pre-wrap break-words text-sm">{row.note}</p>}
          {!row.ready && <p className="text-sm">{row.requirementChanged
            ? words.workItemsDecisionRequirementChanged : words.workItemsDecisionUnverified}</p>}
          <ul className="space-y-1 text-sm">{row.checks.map((check, index) => <li key={index} className="break-words">
            {check.title && <bdi>{check.title}: </bdi>}{verdicts[check.verdict]}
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
