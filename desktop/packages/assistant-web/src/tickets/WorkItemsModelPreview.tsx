import { useId, useLayoutEffect, useRef } from 'react';
import type { PointerEvent } from 'react';
import { Button } from '@/ds/components/Button';
import type { TicketsState, WorkItemsCameraMotion } from '../host';

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-24, 0], ArrowRight: [24, 0], ArrowUp: [0, -24], ArrowDown: [0, 24],
};

export function WorkItemsModelPreview({ picture, title, words, onMotion }: {
  picture?: string | null; title: string; words: TicketsState['strings'];
  onMotion: (motion: WorkItemsCameraMotion) => void;
}) {
  const surface = useRef<HTMLDivElement>(null);
  const drag = useRef<{ pointer: number; x: number; y: number; mode: 'orbit' | 'pan' } | undefined>(undefined);
  const pending = useRef<WorkItemsCameraMotion | undefined>(undefined);
  const timer = useRef<number | undefined>(undefined);
  const hint = useId();
  const send = useRef(onMotion);
  useLayoutEffect(() => { send.current = onMotion; }, [onMotion]);

  const clear = () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    pending.current = undefined;
  };
  const move = ({ mode, dx, dy }: WorkItemsCameraMotion) => {
    if (mode === 'reset') {
      send.current({ mode, dx, dy });
      return;
    }
    // The native renderer bounds each message. Preserve the distance of a coalesced gesture.
    const steps = Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) / 120);
    for (let step = 0; step < steps; step++) send.current({ mode, dx: dx / steps, dy: dy / steps });
  };
  const flush = () => {
    const motion = pending.current;
    clear();
    if (motion) move(motion);
  };
  const queue = (mode: WorkItemsCameraMotion['mode'], dx: number, dy: number) => {
    if (!dx && !dy) return;
    if (pending.current && pending.current.mode !== mode) flush();
    pending.current = { mode, dx: (pending.current?.dx ?? 0) + dx, dy: (pending.current?.dy ?? 0) + dy };
    if (timer.current == null) timer.current = window.setTimeout(flush, 50);
  };
  const reset = () => {
    clear();
    move({ mode: 'reset', dx: 0, dy: 0 });
  };
  const track = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start || event.pointerId !== start.pointer) return;
    const scale = start.mode === 'pan' ? 400 / Math.max(event.currentTarget.clientHeight, 1) : 1;
    queue(start.mode, (event.clientX - start.x) * scale, (event.clientY - start.y) * scale);
    start.x = event.clientX;
    start.y = event.clientY;
  };
  const finish = (event: PointerEvent<HTMLDivElement>) => {
    if (event.pointerId !== drag.current?.pointer) return;
    drag.current = undefined;
    flush();
  };
  useLayoutEffect(() => {
    const element = surface.current;
    element?.focus();
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 160 : 1;
      queue('zoom', 0, event.deltaY * scale);
    };
    element?.addEventListener('wheel', wheel, { passive: false });
    return () => {
      element?.removeEventListener('wheel', wheel);
      clear();
    };
  }, []);
  return <div ref={surface} tabIndex={0} role="region" aria-label={words.workItemsDecisionCamera} aria-describedby={hint}
    className="mx-auto flex h-full max-w-4xl touch-none flex-col items-center justify-center gap-3"
    onPointerDown={event => {
      if ((event.button !== 0 && event.button !== 1) || (event.target as HTMLElement).closest('button')) return;
      event.preventDefault();
      event.currentTarget.focus();
      event.currentTarget.setPointerCapture(event.pointerId);
      drag.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY,
        mode: event.button === 1 || event.shiftKey ? 'pan' : 'orbit' };
    }}
    onPointerMove={track} onPointerUp={event => { track(event); finish(event); }}
    onPointerCancel={finish} onLostPointerCapture={finish} onPointerLeave={flush}
    onKeyDown={event => {
      const direction = arrows[event.key];
      const zoom = event.key === '+' || event.key === '=' ? -60 : event.key === '-' ? 60 : 0;
      if (!direction && !zoom && event.key !== '0') return;
      event.preventDefault();
      if (event.key === '0') reset();
      else {
        flush();
        if (direction) move({ mode: event.shiftKey ? 'pan' : 'orbit', dx: direction[0], dy: direction[1] });
        else move({ mode: 'zoom', dx: 0, dy: zoom });
      }
    }}>
    {picture ? <img draggable={false} alt={title} className="min-h-0 w-full flex-1 object-contain"
      src={`data:image/png;base64,${picture}`} /> : <p>{words.workItemsDecisionNoPicture}</p>}
    <p id={hint} className="shrink-0 text-sm text-muted-foreground">{words.workItemsDecisionOrbit}</p>
    <Button className="shrink-0" type="button" size="sm" variant="subtle" onClick={reset}>{words.workItemsDecisionResetView}</Button>
  </div>;
}
