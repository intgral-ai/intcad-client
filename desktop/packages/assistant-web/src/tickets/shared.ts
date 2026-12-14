// What the tickets view's parts share: the words for a state, dates in the person's own form, a
// ticket with its optional fields filled in, the order a person walks the tickets in, and why a
// step cannot be taken now. The host and the store decide; this only words and orders.
import type { GoalStateName, Ticket, TicketStateName, TicketsState, WorkItemsDestination } from '../host';
import { GROUPS } from './icons';

export type Words = TicketsState['strings'];

type DestinationWords = Pick<Words, 'workItemsAcceptMain' | 'workItemsAcceptRedirected'>;

export function destinationName(words: DestinationWords, destination: WorkItemsDestination = {}) {
  const date = destination.updatedAt ? new Date(destination.updatedAt) : null;
  const updated = date && Number.isFinite(date.valueOf())
    ? new Intl.DateTimeFormat(document.documentElement.lang || undefined, { dateStyle: 'medium', timeStyle: 'long' }).format(date)
    : null;
  return [destination.main ? words.workItemsAcceptMain : words.workItemsAcceptRedirected,
    destination.designName, updated, destination.updatedBy].filter(Boolean).join(' · ');
}

export function destinationChoices(words: DestinationWords, targets: { name: string; main?: boolean; destination?: WorkItemsDestination }[]) {
  const choices = targets.map(target => ({ name: target.name, label: destinationName(words, target.destination ?? { main: target.main }) }));
  return choices.map(choice => ({
    ...choice, ambiguous: choices.some(other => other.name !== choice.name && other.label === choice.label),
  }));
}

/** A request stays unique across reloads, including in WebViews without a secure context. */
export function workItemRequestId() {
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16).padStart(8, '0')).join('');
}

type Filled = 'parts' | 'attachments' | 'waits' | 'worker' | 'deleted' | 'whyNotDone' | 'openWaits';

/** A ticket with every optional field filled in, as a ticket without it reads. */
export type Full = Ticket & Required<Pick<Ticket, Filled>>;

export const full = (ticket: Ticket): Full => ({
  ...ticket,
  parts: ticket.parts ?? [],
  attachments: ticket.attachments ?? [],
  waits: ticket.waits ?? [],
  worker: ticket.worker ?? null,
  deleted: ticket.deleted ?? false,
  whyNotDone: ticket.whyNotDone ?? null,
  openWaits: ticket.openWaits ?? [],
});

/** The same limits as the store (crates/engine/src/project/tickets.rs). */
export const MAX_TITLE = 200;
export const MAX_TEXT = 8000;
export const MAX_COMMENT = 4000;
export const MAX_REASON = 1000;
const MAX_LINES = 40;
const MAX_LINE = 400;

/** Requirement lines as typed, one per line, blank ones dropped; null when they break the store's limits. */
export function lines(typed: string) {
  const kept = typed
    .split('\n')
    .map(line => line.trim())
    .filter(Boolean);
  return kept.length <= MAX_LINES && kept.every(line => line.length <= MAX_LINE) ? kept : null;
}

const STATE_WORD = {
  draft: 'stateDraft',
  confirmed: 'stateConfirmed',
  in_progress: 'stateInProgress',
  waiting: 'stateWaiting',
  done: 'stateDone',
  blocked: 'stateBlocked',
  void: 'voided',
} as const;

export const stateWord = (words: Words, state: TicketStateName) => words[STATE_WORD[state]];

/** A goal's state in the tickets' words: open is under way, closed is done. */
export const goalWord = (words: Words, state: GoalStateName) =>
  words[({ open: 'stateInProgress', blocked: 'stateBlocked', closed: 'stateDone', void: 'voided' } as const)[state]];

/** A word with `{name}` places filled in. */
export function fill(text: string, values: Record<string, string>) {
  return text.replace(/\{(\w+)\}/g, (all, name: string) => values[name] ?? all);
}

function format(at: string, language: string, options: Intl.DateTimeFormatOptions) {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return at;
  try {
    return new Intl.DateTimeFormat(language || undefined, options).format(date);
  } catch {
    return date.toLocaleString();
  }
}

/** The day, as a list row shows it: `11月26日`, `26 Nov`. */
export const day = (at: string, language: string) => format(at, language, { month: 'short', day: 'numeric' });

/** Day and time in the person's own time zone, for the record. */
export const moment = (at: string, language: string) => format(at, language, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });

/** Ticket numbers as a list in the person's language. */
export function names(ids: string[], language: string) {
  try {
    return new Intl.ListFormat(language || undefined, { type: 'conjunction' }).format(ids);
  } catch {
    return ids.join(', ');
  }
}

export const subsOf = (ticket: Ticket, tickets: Full[]) => tickets.filter(other => other.parent === ticket.id);

/** `2/5`: a parent's finished sub-tickets out of all of them (void ones left out); null without any. */
export function subCount(ticket: Ticket, tickets: Full[]) {
  const subs = subsOf(ticket, tickets).filter(sub => sub.state !== 'void');
  return subs.length ? `${subs.filter(sub => sub.state === 'done').length}/${subs.length}` : null;
}

/** By state in the list's order, then by number. */
export function byState(tickets: Full[]) {
  const rank = (ticket: Full) => GROUPS.indexOf(ticket.state);
  const number = (ticket: Full) => Number(ticket.id.slice(2)) || 0;
  return [...tickets].sort((a, b) => rank(a) - rank(b) || number(a) - number(b));
}

/** The tickets in the order a person walks them with previous and next: each top ticket by state, its sub-tickets after it. */
export function walkOrder(tickets: Full[]) {
  const live = tickets.filter(ticket => ticket.state !== 'void');
  const top = live.filter(ticket => !ticket.parent || !live.some(other => other.id === ticket.parent));
  return byState(top).flatMap(ticket => [ticket, ...subsOf(ticket, live)]);
}

/** Why it cannot be finished now, in the person's words: the store's reason (open sub-tickets). */
export function whyNotDone(ticket: Full, words: Words) {
  const why = ticket.whyNotDone;
  return why ? fill(words.whySubs, { n: String(why.ids.length) }) : null;
}

/** Why the host refused the last step, in the person's words where the host gave its kind; otherwise the store's own words. */
export function refusalText(state: TicketsState) {
  const why = state.refusal;
  const words = state.strings;
  if (!why) return state.error;
  switch (why.kind) {
    case 'stale':
      return words.whyStale;
    case 'subs':
      return fill(words.whySubs, { n: String(why.ids.length) });
    case 'waits':
      return fill(words.whyWaits, { ids: names(why.ids, state.language) });
    case 'busy':
      return fill(words.whyBusy, { id: why.id });
    case 'offline':
      return words.whyOffline;
    case 'sign_in_to_make_changes':
      return words.ticketsSignInToChange;
  }
}

/** Why the Assistant cannot take it: tickets it waits for (the store's list), no agent connected, or another ticket in its hands (one at a time). */
export function whyNotAssistant(ticket: Full, state: TicketsState, tickets: Full[]) {
  const waits = ticket.openWaits;
  if (waits.length) return fill(state.strings.whyWaits, { ids: names(waits, state.language) });
  if (state.assistant === false) return state.strings.whyOffline;
  const busy = tickets.find(other => other.state === 'in_progress' && other.worker === 'assistant');
  return busy ? fill(state.strings.whyBusy, { id: busy.id }) : null;
}

/** The plain label for a design path: its file name; when two rows would share one name, the
 * folder name is added. Full paths belong only in collapsed technical details. */
export function designNames(paths: string[]): Map<string, string> {
  const nameOf = (path: string) => path.split('/').pop() ?? path;
  const count = new Map<string, number>();
  for (const path of paths) count.set(nameOf(path), (count.get(nameOf(path)) ?? 0) + 1);
  return new Map(paths.map(path => {
    const name = nameOf(path);
    if ((count.get(name) ?? 0) < 2) return [path, name] as const;
    const folder = path.split('/').slice(-2, -1)[0] ?? '';
    return [path, folder ? `${name} · ${folder}` : name] as const;
  }));
}
