// The marks of the part tickets, drawn for Intcad: a ring that fills as the work goes on, a dashed
// ring for a draft, a disc with a tick once done, a ring struck through when void. A goal borrows
// the ticket marks: open as under way, closed as done.
import type { GoalStateName, TicketStateName } from '../host';

/** Each state's colour. */
export const TONE: Record<TicketStateName, string> = {
  draft: '#8f99a8',
  confirmed: '#a0a8b6',
  in_progress: '#eab308',
  waiting: '#34c27a',
  done: '#6370d8',
  blocked: '#e5534b',
  void: '#6b7280',
};

/** How much of the ring's inside is filled for work under way. */
const SHARE: Partial<Record<TicketStateName, number>> = { in_progress: 0.25, waiting: 0.5, blocked: 0.75 };

/** A slice of the inner disc (radius 3.5 about the centre) from twelve o'clock, clockwise. */
function slice(share: number) {
  const turn = Math.min(share, 0.999) * 2 * Math.PI;
  const x = 7 + 3.5 * Math.sin(turn);
  const y = 7 - 3.5 * Math.cos(turn);
  return `M7 7 V3.5 A3.5 3.5 0 ${share > 0.5 ? 1 : 0} 1 ${x.toFixed(3)} ${y.toFixed(3)} Z`;
}

export function StateMark({ state, size = 14 }: { state: TicketStateName; size?: number }) {
  const tone = TONE[state];
  const share = SHARE[state];
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" fill="none" aria-hidden focusable="false" className="shrink-0" data-state={state}>
      {state === 'done' ? (
        <>
          <circle cx="7" cy="7" r="6.5" fill={tone} />
          <path d="M4.2 7.3 6.1 9.2 9.9 5.3" stroke="#fff" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </>
      ) : (
        <>
          <circle cx="7" cy="7" r="5.75" stroke={tone} strokeWidth="1.5" strokeDasharray={state === 'draft' ? '2 1.6' : undefined} />
          {share !== undefined && <path d={slice(share)} fill={tone} />}
          {state === 'void' && <path d="M3.4 10.6 10.6 3.4" stroke={tone} strokeWidth="1.5" strokeLinecap="round" />}
        </>
      )}
    </svg>
  );
}

/** A goal's state as a ticket mark. */
export function goalMark(state: GoalStateName): TicketStateName {
  return ({ open: 'in_progress', blocked: 'blocked', closed: 'done', void: 'void' } as const)[state];
}

/**
 * The order the list goes in, inside a goal and in the groups of the tickets without one: drafts
 * to accept, work under way, what stopped, what waits for a person, what is ready, what is done.
 */
export const GROUPS: TicketStateName[] = ['draft', 'in_progress', 'blocked', 'waiting', 'confirmed', 'done'];
