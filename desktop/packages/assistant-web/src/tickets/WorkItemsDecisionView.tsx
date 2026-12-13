import { useId, useLayoutEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';
import { Button } from '@/ds/components/Button';
import { ask, post } from '../host';
import type { TicketsState, WorkItemsDecision } from '../host';
import { WorkItemsReview } from './WorkItemsReview';

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-24, 0], ArrowRight: [24, 0], ArrowUp: [0, -24], ArrowDown: [0, 24],
};

type Motion = { mode: 'orbit' | 'pan' | 'zoom'; dx: number; dy: number };

export function WorkItemsDecisionView({ decision, context, words, refreshing }: {
  decision: WorkItemsDecision; context: string; words: TicketsState['strings']; refreshing?: boolean;
}) {
  const [option, setOption] = useState('');
  const [reason, setReason] = useState('');
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState(false);
  const previewButton = useRef<HTMLElement>();
  const orbitSurface = useRef<HTMLDivElement>(null);
  const drag = useRef<{ pointer: number; x: number; y: number; mode: 'orbit' | 'pan' }>();
  const pendingMotion = useRef<Motion>();
  const timer = useRef<number>();
  const hint = useId();
  const preview = decision.preview;
  const pin = { context, review: decision.id };
  const selected = decision.options.find(row => row.id === option);
  const canChoose = decision.current !== false && !decision.busy && !decision.readOnly && !refreshing && !sending;
  const close = () => post({ type: 'ticket_work_items_decision_close', ...pin });
  const closePreview = () => {
    clearMotion();
    if (preview) post({ type: 'ticket_work_items_preview_close', ...pin, option: preview.option });
  };
  const clearMotion = () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    pendingMotion.current = undefined;
  };
  const moveCamera = ({ mode, dx, dy }: Motion) => {
    if (!preview || (!dx && !dy)) return;
    const target = { ...pin, option: preview.option };
    if (mode === 'zoom') post({ type: 'ticket_work_items_preview_zoom', ...target, dy });
    else {
      // The native camera bounds each message. Subdivide a large coalesced gesture
      // instead of letting it discard part of the distance.
      const steps = Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) / 120);
      for (let step = 0; step < steps; step++) {
        post({ type: mode === 'pan' ? 'ticket_work_items_preview_pan' : 'ticket_work_items_preview_orbit', ...target,
          dx: dx / steps, dy: dy / steps });
      }
    }
  };
  const flushMotion = () => {
    const motion = pendingMotion.current;
    clearMotion();
    if (motion) moveCamera(motion);
  };
  const queueMotion = (mode: Motion['mode'], dx: number, dy: number) => {
    if (!dx && !dy) return;
    if (pendingMotion.current && pendingMotion.current.mode !== mode) flushMotion();
    const queued = pendingMotion.current;
    pendingMotion.current = { mode, dx: (queued?.dx ?? 0) + dx, dy: (queued?.dy ?? 0) + dy };
    if (timer.current == null) timer.current = window.setTimeout(flushMotion, 50);
  };
  const resetView = () => {
    clearMotion();
    if (preview) post({ type: 'ticket_work_items_preview_reset', ...pin, option: preview.option });
  };
  const trackDrag = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start || event.pointerId !== start.pointer) return;
    const scale = start.mode === 'pan' ? 400 / Math.max(event.currentTarget.clientHeight, 1) : 1;
    queueMotion(start.mode, (event.clientX - start.x) * scale, (event.clientY - start.y) * scale);
    start.x = event.clientX;
    start.y = event.clientY;
  };
  const finishDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (event.pointerId !== drag.current?.pointer) return;
    drag.current = undefined;
    flushMotion();
  };
  useLayoutEffect(() => {
    const surface = orbitSurface.current;
    if (preview && surface) {
      surface.focus();
      const wheel = (event: WheelEvent) => {
        event.preventDefault();
        const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 160 : 1;
        queueMotion('zoom', 0, event.deltaY * scale);
      };
      surface.addEventListener('wheel', wheel, { passive: false });
      return () => {
        surface.removeEventListener('wheel', wheel);
        clearMotion();
        drag.current = undefined;
      };
    } else if (previewButton.current) {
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
    {preview && <div ref={orbitSurface} tabIndex={0} role="region" aria-label={words.workItemsDecisionCamera} aria-describedby={hint}
      className="mx-auto flex h-full max-w-4xl touch-none flex-col items-center justify-center gap-3"
      onPointerDown={event => {
        if ((event.button !== 0 && event.button !== 1) || (event.target as HTMLElement).closest('button')) return;
        event.preventDefault();
        event.currentTarget.focus();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY,
          mode: event.button === 1 || event.shiftKey ? 'pan' : 'orbit' };
      }}
      onPointerMove={trackDrag}
      onPointerUp={event => { trackDrag(event); finishDrag(event); }}
      onPointerCancel={finishDrag}
      onLostPointerCapture={finishDrag}
      onPointerLeave={flushMotion}
      onKeyDown={event => {
        const direction = arrows[event.key];
        const zoom = event.key === '+' || event.key === '=' ? -60 : event.key === '-' ? 60 : 0;
        if (!direction && !zoom && event.key !== '0') return;
        event.preventDefault();
        if (event.key === '0') resetView();
        else {
          flushMotion();
          if (direction) moveCamera({ mode: event.shiftKey ? 'pan' : 'orbit', dx: direction[0], dy: direction[1] });
          else moveCamera({ mode: 'zoom', dx: 0, dy: zoom });
        }
      }}>
      {preview.picture ? <img draggable={false} alt={preview.title} className="min-h-0 w-full flex-1 object-contain"
        src={`data:image/png;base64,${preview.picture}`} /> : <p>{words.workItemsDecisionNoPicture}</p>}
      <p id={hint} className="shrink-0 text-sm text-muted-foreground">{words.workItemsDecisionOrbit}</p>
      <Button className="shrink-0" type="button" size="sm" variant="secondary" onClick={resetView}>{words.workItemsDecisionResetView}</Button>
    </div>}
    <div hidden={!!preview} className="space-y-4">
      {decision.choosing && <p role="status">{words.workItemsDecisionRecording}</p>}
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
