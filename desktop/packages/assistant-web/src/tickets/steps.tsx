// A person's steps that ask something first or take other tickets with them: accept a draft with
// its draft sub-tickets, delete or decline with the live ones (Undo in a toast), delete for good,
// void with a reason. And the saves of one ticket's fields, sent one after another on the ticket as
// the host has it, so two quick saves are not refused as made on an old revision.
import { useState } from 'react';
import type { Ticket, TicketAction } from '../host';
import { ask, lastTickets, withinTicketActivation } from '../host';
import { Confirm, Reason } from './parts';
import { fill, subsOf } from './shared';
import type { Full, Words } from './shared';
import { toast } from '@/ds/components/Toaster';

/** Toasts whose action belongs to the Tickets session that made it; a new activation retires them. */
const sessionToasts = new Set<string | number>();

/** Retire the offers a previous Tickets session created, leaving plain notifications alone. */
export function retireSessionToasts() {
  for (const id of sessionToasts) toast.dismiss(id);
  sessionToasts.clear();
}

/** Accept a draft: with its draft sub-tickets, or alone; asked first when it has any. */
export function useAccept(ticket: Full, tickets: Full[], words: Words) {
  const [asking, setAsking] = useState(false);
  const drafts = subsOf(ticket, tickets).filter(sub => sub.state === 'draft' && !sub.deleted).length;
  const send = (withSubs: boolean) => ask({ type: 'ticket_confirm', id: ticket.id, revision: ticket.revision, with_subs: withSubs });
  const dialog = asking ? (
    <Confirm
      title={fill(words.confirmWithSubs, { n: String(drafts) })}
      yes={words.together}
      other={words.onlyThis}
      cancel={words.cancel}
      onYes={() => send(true)}
      onOther={() => send(false)}
      onClose={() => setAsking(false)}
    />
  ) : null;
  return { run: () => (drafts ? setAsking(true) : send(false)), dialog };
}

/** Delete, or decline a draft: kept and restorable, its live sub-tickets with it (asked first); a toast offers Undo. */
export function useDelete(ticket: Full, tickets: Full[], words: Words, kind: 'ticket_delete' | 'ticket_decline') {
  const [asking, setAsking] = useState(false);
  const subs = subsOf(ticket, tickets).filter(sub => !sub.deleted).length;
  const send = () => {
    const undo = withinTicketActivation(() => ask({ type: 'ticket_restore', id: ticket.id }));
    ask({ type: kind, id: ticket.id, revision: ticket.revision }, withinTicketActivation((ok: boolean) => {
      if (!ok) return;
      const shown = toast(fill(words.deletedToast, { id: ticket.id }), {
        action: { label: words.undo, onClick: undo },
        onDismiss: entry => sessionToasts.delete(entry.id),
        onAutoClose: entry => sessionToasts.delete(entry.id),
      });
      if (typeof shown === 'string' || typeof shown === 'number') sessionToasts.add(shown);
    }));
  };
  const dialog = asking ? (
    <Confirm title={fill(words.deleteWithSubs, { n: String(subs) })} yes={kind === 'ticket_delete' ? words.delete : words.decline} destructive cancel={words.cancel} onYes={send} onClose={() => setAsking(false)} />
  ) : null;
  return { run: () => (subs ? setAsking(true) : send()), dialog };
}

/** Delete for good (a person only): always asked, since nothing brings it back; its sub-tickets go with it. */
export function usePurge(ticket: Full, tickets: Full[], words: Words) {
  const [asking, setAsking] = useState(false);
  const subs = subsOf(ticket, tickets).length;
  const title = subs ? fill(words.purgeWithSubs, { id: ticket.id, n: String(subs) }) : fill(words.purgeTitle, { id: ticket.id });
  const dialog = asking ? (
    <Confirm
      title={title}
      body={words.purgeBody}
      yes={words.deleteForever}
      destructive
      cancel={words.cancel}
      onYes={() => ask({ type: 'ticket_purge', id: ticket.id, revision: ticket.revision })}
      onClose={() => setAsking(false)}
    />
  ) : null;
  return { run: () => setAsking(true), dialog };
}

/** Void: set aside as no longer needed, with the reason the store requires; restorable. */
export function useVoid(ticket: Full, words: Words) {
  const [asking, setAsking] = useState(false);
  const dialog = asking ? (
    <Reason
      title={fill(words.voidTitle, { id: ticket.id })}
      placeholder={words.voidWhy}
      confirm={words.voidIt.replace(/…$/, '')}
      cancel={words.cancel}
      required
      onGive={reason => ask({ type: 'ticket_void', id: ticket.id, revision: ticket.revision, reason })}
      onClose={() => setAsking(false)}
    />
  ) : null;
  return { run: () => setAsking(true), dialog };
}

let busy = false;
const waiting: (() => void)[] = [];

/** Save a change of ticket `id`, built on the ticket as the host last told it when its turn comes. */
export function save(id: string, build: (ticket: Ticket) => TicketAction | null, then?: (ok?: boolean) => void) {
  const tell = then && withinTicketActivation(then, () => then());
  const go = withinTicketActivation(() => {
    const ticket = lastTickets()?.tickets.find(other => other.id === id);
    const action = ticket ? build(ticket) : null;
    if (!action) {
      tell?.(false);
      waiting.shift()?.();
      return;
    }
    busy = true;
    ask(action, ok => {
      busy = false;
      tell?.(ok);
      waiting.shift()?.();
    });
  }, () => {
    then?.();
    const message = lastTickets()?.strings.ticketsProjectChanged;
    if (message) toast(message, { id: 'stale-ticket-edit' });
    waiting.shift()?.();
  });
  if (busy) waiting.push(go);
  else go();
}
