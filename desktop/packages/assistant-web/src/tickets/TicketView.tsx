// One part ticket: in the side panel its properties sit under the title; opened large over the
// window they stand in a column at the right. Its title, description and requirement lines are
// edited where they stand; its state, waits and parts from the properties; its menu voids it,
// deletes it (restorable) or deletes it for good. What a ticket says is shown as plain text.
import { Ban, Camera, ChevronDown, ChevronUp, Ellipsis, FileText, Goal as GoalIcon, Maximize2, Minimize2, Paperclip, Plus, Trash2, X } from 'lucide-react';
import type { KeyboardEvent, ReactNode } from 'react';
import { useRef, useState } from 'react';
import type { TicketStateName, TicketsState } from '../host';
import { ask, pictureUrl, post } from '../host';
import { StateMark } from './icons';
import { Feed, Files, Person, Prop, Reason } from './parts';
import { fill, lines, MAX_COMMENT, MAX_TEXT, MAX_TITLE, moment, names, refusalText, stateWord, subCount, subsOf, walkOrder, whyNotAssistant, whyNotDone } from './shared';
import type { Full, Words } from './shared';
import { save, useAccept, useDelete, usePurge, useVoid } from './steps';
import { LegacyErrorNotice } from './ErrorNotice';
import { ReadOnlyNotice } from './ReadOnlyNotice';
import { Badge } from '@/ds/components/Badge';
import { Breadcrumb, Crumb } from '@/ds/components/Breadcrumb';
import { Button } from '@/ds/components/Button';
import { Dialog, DialogContent, DialogTitle } from '@/ds/components/Dialog';
import { DropdownMenu } from '@/ds/components/DropdownMenu';
import { Input } from '@/ds/components/Input';
import { Textarea } from '@/ds/components/Textarea';
import { toast } from '@/ds/components/Toaster';

interface View {
  state: TicketsState;
  words: Words;
  ticket: Full;
  /** The live tickets (not deleted). */
  tickets: Full[];
}

/** The states a person sets from the menu; a draft is accepted, not set, and void has its own step. */
const SETTABLE: TicketStateName[] = ['confirmed', 'in_progress', 'blocked', 'waiting', 'done'];

/** How far along a state is: a move to a lower one is a move back, and asks why. */
const STAGE: Record<TicketStateName, number> = { draft: 0, confirmed: 1, in_progress: 2, blocked: 2, waiting: 3, done: 4, void: 0 };

/** "It still waits for T-3": a person is reminded of it, never stopped by it. */
function reminder({ ticket, words, state }: View) {
  return ticket.openWaits.length ? fill(words.stillWaits, { ids: names(ticket.openWaits, state.language) }) : null;
}

/** Save one field; the others are not sent and stay as they are. */
function saveField(id: string, change: { title: string } | { text: string } | { requirements: string[] }, then: (ok?: boolean) => void) {
  if ('title' in change && !change.title.trim()) return then(false);
  save(id, latest => ({ type: 'ticket_edit', id: latest.id, revision: latest.revision, ...change }), then);
}

/**
 * Text that turns into its editor on a click and saves when the person leaves it; Esc leaves it as
 * it was. What was typed stays shown until the host has taken it, and a refused save reopens the
 * editor with it, so nothing typed is lost.
 */
function InPlace({ value, label, multiline, empty, readOnly, onSave, children }: { value: string; label: string; multiline?: boolean; empty?: string; readOnly?: boolean; onSave: (typed: string, then: (ok?: boolean) => void) => void; children: ReactNode }) {
  const [typing, setTyping] = useState<string | null>(null);
  const [sent, setSent] = useState<string | null>(null);
  const begin = () => setTyping(sent ?? value);
  if (readOnly) return <>{children}</>;
  if (typing === null) {
    return (
      <div role="button" tabIndex={0} aria-label={label} onClick={begin} onKeyDown={event => event.key === 'Enter' && begin()} className="-mx-2 cursor-text rounded-md px-2 py-0.5 hover:bg-fill-subtle focus-visible:bg-fill-subtle focus-visible:outline-none">
        {sent !== null ? <p className="text-sm break-words whitespace-pre-wrap text-muted-foreground">{sent}</p> : value ? children : <span className="text-sm text-muted-foreground">{empty}</span>}
      </div>
    );
  }
  const leave = () => {
    const typed = typing;
    setTyping(null);
    if (typed === value) return;
    setSent(typed);
    onSave(typed, ok => {
      setSent(null);
      if (ok === false) setTyping(typed);
    });
  };
  const keys = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      setTyping(null);
    } else if (!multiline && event.key === 'Enter') leave();
  };
  return multiline ? (
    <Textarea autoFocus aria-label={label} rows={Math.max(3, typing.split('\n').length + 1)} maxLength={MAX_TEXT} value={typing} onChange={event => setTyping(event.target.value)} onBlur={leave} onKeyDown={keys} />
  ) : (
    <Input autoFocus aria-label={label} maxLength={MAX_TITLE} value={typing} onChange={event => setTyping(event.target.value)} onBlur={leave} onKeyDown={keys} className="h-auto py-1 !text-xl !font-semibold" />
  );
}

/** The state and the menu a person changes it with; a move back asks why, a step not possible now says why beside it. */
function StatePicker(view: View) {
  const { ticket, words } = view;
  const [back, setBack] = useState<TicketStateName | null>(null);
  const notDone = ticket.state === 'done' ? null : whyNotDone(ticket, words);
  const note = reminder(view);
  const move = (to: TicketStateName, reason?: string) => ask({ type: 'ticket_set_state', id: ticket.id, revision: ticket.revision, to, ...(reason ? { reason } : {}) });
  if (ticket.state === 'void' || view.state.ticketPanelReadOnly) {
    return (
      <span className="inline-flex items-center gap-1.5">
        <StateMark state={ticket.state} />
        {stateWord(words, ticket.state)}
      </span>
    );
  }
  return (
    <>
      <DropdownMenu>
        <DropdownMenu.Trigger variant="ghost" size="sm" aria-label={words.state} className="-ml-2">
          <StateMark state={ticket.state} />
          {stateWord(words, ticket.state)}
        </DropdownMenu.Trigger>
        <DropdownMenu.Content align="start" className="min-w-60">
          {note && <DropdownMenu.Label className="max-w-72 whitespace-normal">{note}</DropdownMenu.Label>}
          <DropdownMenu.RadioGroup
            value={ticket.state}
            onValueChange={(picked: unknown) => {
              const to = picked as TicketStateName;
              if (STAGE[to] < STAGE[ticket.state]) setBack(to);
              else move(to);
            }}
          >
            {SETTABLE.map(name => {
              const why = name === 'done' ? notDone : null;
              return (
                <DropdownMenu.RadioItem key={name} value={name} disabled={Boolean(why)} closeOnClick>
                  <StateMark state={name} />
                  <span className="shrink-0">{stateWord(words, name)}</span>
                  {why && <span className="ml-auto min-w-0 truncate pl-4 text-xs text-muted-foreground">{why}</span>}
                </DropdownMenu.RadioItem>
              );
            })}
          </DropdownMenu.RadioGroup>
        </DropdownMenu.Content>
      </DropdownMenu>
      {back && (
        <Reason
          title={fill(words.backTitle, { state: stateWord(words, back) })}
          placeholder={words.backWhy}
          confirm={words.backConfirm}
          cancel={words.cancel}
          onGive={reason => move(back, reason)}
          onClose={() => setBack(null)}
        />
      )}
    </>
  );
}

/** A chip that opens another ticket or the goal, or names a part. */
function Chip({ children, onClick }: { children: ReactNode; onClick?: () => void }) {
  const look = 'inline-flex h-6 max-w-full min-w-0 items-center gap-1 rounded-full border border-border px-2 text-xs';
  return onClick ? (
    <button type="button" className={`${look} hover:bg-fill-hover`} onClick={onClick}>
      {children}
    </button>
  ) : (
    <span className={look}>{children}</span>
  );
}

function Properties(view: View) {
  const { ticket, tickets, words, state } = view;
  const goal = ticket.goal ? state.goals?.find(candidate => candidate.id === ticket.goal) : undefined;
  const picked = Boolean(state.selection?.length);
  const assign = () => save(ticket.id, latest => ({ type: 'ticket_assign_parts', id: latest.id, revision: latest.revision }));
  const candidates = tickets.filter(other => other.id !== ticket.id && other.parent !== ticket.id && other.state !== 'void');
  const toggle = (id: string) =>
    save(ticket.id, latest => {
      const waits = latest.waits ?? [];
      return { type: 'ticket_waits', id: latest.id, revision: latest.revision, waits: waits.includes(id) ? waits.filter(other => other !== id) : [...waits, id] };
    });
  const done = ticket.state === 'done';
  return (
    <dl className="flex flex-col" aria-label={words.properties}>
      <Prop label={words.state}>
        <StatePicker {...view} />
      </Prop>
      {ticket.state === 'blocked' && ticket.blocked && (
        <Prop label={words.stateBlocked}>
          <span className="whitespace-pre-wrap text-muted-foreground">{ticket.blocked}</span>
        </Prop>
      )}
      {ticket.state === 'void' && ticket.void && (
        <Prop label={words.voided}>
          <span className="whitespace-pre-wrap text-muted-foreground">{ticket.void}</span>
        </Prop>
      )}
      <Prop label={words.assignee}>
        <Person name={ticket.assigneeName} none={words.workerNone} />
      </Prop>
      <Prop label={words.creator}>
        <Person name={ticket.creatorName} none="—" />
        <span className="text-xs text-muted-foreground">{moment(ticket.created, state.language)}</span>
      </Prop>
      {goal && (
        <Prop label={words.goal}>
          <Chip onClick={() => post({ type: 'ticket_goal_open', id: goal.id })}>
            <GoalIcon className="size-3 shrink-0 text-muted-foreground" aria-hidden />
            <span className="truncate">{goal.title}</span>
          </Chip>
          {ticket.round && <span className="text-xs text-muted-foreground">{fill(words.round, { n: String(ticket.round) })}</span>}
        </Prop>
      )}
      <Prop label={words.part}>
        {ticket.parts.map(part => (
          <Chip key={`${part.kind}:${part.id}`} onClick={() => post({ type: 'ticket_show_parts', id: ticket.id })}>
            <span className="truncate">{part.id}</span>
          </Chip>
        ))}
        {!ticket.parts.length && <span className="text-muted-foreground">{words.noPart}</span>}
        {!state.ticketPanelReadOnly && <Button variant="ghost" size="icon-sm" aria-label={words.assign} tooltip={picked ? words.assign : words.selectFirst} disabled={!picked} onClick={assign}>
          <Plus />
        </Button>}
        {ticket.design && <span className="w-full text-xs text-muted-foreground">{fill(words.inDesign, { file: ticket.design.split('/').pop() ?? ticket.design })}</span>}
      </Prop>
      <Prop label={words.waitsFor}>
        {ticket.waits.map(id => {
          const other = tickets.find(candidate => candidate.id === id);
          return (
            <Chip key={id} onClick={() => post({ type: 'ticket_open', id })}>
              {other && <StateMark state={other.state} size={12} />}
              {id}
            </Chip>
          );
        })}
        {!state.ticketPanelReadOnly && <DropdownMenu>
          <DropdownMenu.Trigger variant="ghost" size="icon-sm" aria-label={words.setWaits} tooltip={words.setWaits}>
            <Plus />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="start" className="max-w-72">
            {candidates.map(other => (
              <DropdownMenu.CheckboxItem key={other.id} checked={ticket.waits.includes(other.id)} onCheckedChange={() => toggle(other.id)} closeOnClick={false}>
                <StateMark state={other.state} />
                <span className="shrink-0 text-muted-foreground">{other.id}</span>
                <span className="min-w-0 truncate">{other.title}</span>
              </DropdownMenu.CheckboxItem>
            ))}
          </DropdownMenu.Content>
        </DropdownMenu>}
      </Prop>
      {/* Once done it names who did it; until then who works it. */}
      <Prop label={done ? words.doneBy : words.worker}>
        <Person name={done ? (ticket.doneBy ?? ticket.workerName) : ticket.state === 'in_progress' ? ticket.workerName : null} none={words.workerNone} />
      </Prop>
    </dl>
  );
}

/** The buttons the ticket's state offers a person; one that cannot be pressed now says why under them. */
function Buttons(view: View) {
  const { ticket, tickets, words, state } = view;
  const accept = useAccept(ticket, tickets, words);
  const decline = useDelete(ticket, tickets, words, 'ticket_decline');
  if (state.ticketPanelReadOnly) return null;
  let row: ReactNode = null;
  let why: string | null = null;
  if (ticket.state === 'draft') {
    row = (
      <>
        <Button size="sm" variant="primary" onClick={accept.run}>
          {words.confirm}
        </Button>
        <Button size="sm" variant="ghost" onClick={decline.run}>
          {words.decline}
        </Button>
      </>
    );
  } else if (ticket.state === 'confirmed') {
    why = whyNotAssistant(ticket, state, tickets);
    const note = reminder(view);
    row = (
      <>
        <Button size="sm" variant="primary" disabled={Boolean(why)} onClick={() => ask({ type: 'ticket_start', id: ticket.id, revision: ticket.revision })}>
          {words.start}
        </Button>
        <Button size="sm" onClick={() => ask({ type: 'ticket_work_myself', id: ticket.id, revision: ticket.revision }, ok => ok && note && toast(note))}>
          {words.workMyself}
        </Button>
      </>
    );
  } else if ((ticket.state === 'in_progress' && ticket.worker === 'person') || ticket.state === 'waiting') {
    why = whyNotDone(ticket, words);
    row = (
      <Button size="sm" variant="primary" disabled={Boolean(why)} onClick={() => ask({ type: 'ticket_done', id: ticket.id, revision: ticket.revision })}>
        {words.done}
      </Button>
    );
  } else if (ticket.state === 'void') {
    row = (
      <Button size="sm" onClick={() => ask({ type: 'ticket_restore', id: ticket.id })}>
        {words.restore}
      </Button>
    );
  }
  if (!row) return null;
  return (
    <div className="mt-3">
      <div className="flex flex-wrap items-center gap-2">{row}</div>
      {why && <p className="mt-1.5 text-xs text-muted-foreground">{why}</p>}
      {accept.dialog}
      {decline.dialog}
    </div>
  );
}

/** The comment box: text, files taken in for it (a file, or the 3D view now), and Comment. */
function CommentBox({ ticket, state, words }: View) {
  const [text, setText] = useState('');
  const [dropped, setDropped] = useState<string[]>([]);
  const [sending, setSending] = useState(false);
  const files = (state.commenting ?? []).filter(file => !dropped.includes(file.path));
  const empty = !text.trim() && !files.length;
  const send = () => {
    if (state.ticketPanelReadOnly || empty || sending) return;
    setSending(true);
    ask({ type: 'ticket_comment', id: ticket.id, text: text.trim(), attachments: files.map(file => file.path) }, ok => {
      setSending(false);
      if (ok) {
        setText('');
        setDropped([]);
      }
    });
  };
  if (state.ticketPanelReadOnly && empty) return null;
  return (
    <div className="mt-3 flex flex-col gap-2 rounded-lg border border-border bg-card p-3" data-ticket={ticket.id}>
      {files.length > 0 && (
        <div className="flex flex-wrap gap-2" aria-label={words.attachments}>
          {files.map(file => (
            <span key={file.path} className="flex min-w-0 items-center gap-1">
              <Badge variant="neutral" emphasis="subtle" size="sm" icon={file.picture ? <img src={pictureUrl(file.picture)} alt="" className="size-4 rounded-sm object-cover" draggable={false} /> : <FileText aria-hidden />}>
                <span className="truncate">{file.name}</span>
              </Badge>
              <Button size="icon-sm" variant="ghost" aria-label={`${words.removeFile} ${file.name}`} onClick={() => setDropped([...dropped, file.path])}>
                <X />
              </Button>
            </span>
          ))}
        </div>
      )}
      <textarea
        value={text}
        readOnly={state.ticketPanelReadOnly}
        onChange={event => setText(event.target.value)}
        onKeyDown={event => event.key === 'Enter' && (event.metaKey || event.ctrlKey) && send()}
        aria-label={words.comment}
        placeholder={words.commentPlaceholder}
        maxLength={MAX_COMMENT}
        rows={2}
        className="w-full resize-none bg-transparent text-sm outline-none placeholder:text-muted-foreground"
      />
      <div className="flex items-center justify-between">
        {!state.ticketPanelReadOnly && <DropdownMenu>
          <DropdownMenu.Trigger variant="ghost" size="icon-sm" aria-label={words.attach} tooltip={words.attach} className="-ml-1.5">
            <Plus />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="start">
            <DropdownMenu.Item onClick={() => ask({ type: 'ticket_comment_attach', id: ticket.id, view: false })}>
              <FileText />
              {words.attachFile}
            </DropdownMenu.Item>
            <DropdownMenu.Item onClick={() => ask({ type: 'ticket_comment_attach', id: ticket.id, view: true })}>
              <Camera />
              {words.attachViewNow}
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu>}
        <Button size="sm" onClick={send} disabled={state.ticketPanelReadOnly || sending || empty}>
          {words.comment}
        </Button>
      </div>
    </div>
  );
}

/** A heading with its count beside it. */
function Heading({ label, count, big }: { label: string; count?: number | string | null; big?: boolean }) {
  return (
    <h2 className={big ? 'mb-2 text-base font-semibold' : 'mb-1.5 text-sm font-medium'}>
      {label}
      {count ? <span className="ml-1.5 text-muted-foreground tabular-nums">{count}</span> : null}
    </h2>
  );
}

/** Title, the state's buttons, (narrow) the properties, then description, requirement lines, files, sub-tickets, the record and the comment box. */
function Content({ view, narrow, onAddSub }: { view: View; narrow: boolean; onAddSub: () => void }) {
  const { ticket, tickets, words, state } = view;
  const subs = subsOf(ticket, tickets);
  return (
    <>
      {state.error && (
        <div className="mb-4"><LegacyErrorNotice text={refusalText(state)} words={words} context={state.workItemsContext ?? undefined} /></div>
      )}
      <InPlace readOnly={state.ticketPanelReadOnly} value={ticket.title} label={words.fieldTitle} onSave={(title, then) => saveField(ticket.id, { title }, then)}>
        <h1 className="text-xl leading-tight font-semibold break-words whitespace-pre-wrap sm:text-2xl">{ticket.title}</h1>
      </InPlace>
      <Buttons {...view} />
      {narrow && (
        <div className="mt-5">
          <Properties {...view} />
        </div>
      )}
      <div className="mt-6">
        <InPlace readOnly={state.ticketPanelReadOnly} value={ticket.text} multiline label={words.fieldText} empty={words.addText} onSave={(text, then) => saveField(ticket.id, { text }, then)}>
          <p className="text-sm leading-relaxed break-words whitespace-pre-wrap">{ticket.text}</p>
        </InPlace>
      </div>
      <section className="mt-8" aria-label={words.requirements}>
        <Heading label={words.requirements} count={ticket.requirements.length} />
        <InPlace
          readOnly={state.ticketPanelReadOnly}
          value={ticket.requirements.join('\n')}
          multiline
          label={words.requirements}
          empty={words.fieldLines}
          onSave={(typed, then) => {
            const kept = lines(typed);
            if (kept) saveField(ticket.id, { requirements: kept }, then);
            else then(false);
          }}
        >
          <ol className="border-t border-border">
            {ticket.requirements.map((line, at) => (
              <li key={at} className="flex min-h-10 items-start gap-3 border-b border-border px-1 py-2.5 text-sm">
                <span className="w-4 shrink-0 text-right text-xs leading-5 text-muted-foreground tabular-nums">{at + 1}</span>
                <span className="min-w-0 flex-1 break-words whitespace-pre-wrap">{line}</span>
              </li>
            ))}
          </ol>
        </InPlace>
      </section>
      <section className="mt-8" aria-label={words.files}>
        <Heading label={words.files} count={ticket.attachments.length} />
        <Files files={ticket.attachments} words={words}>
          {!state.ticketPanelReadOnly && <Button size="sm" variant="ghost" icon={<Paperclip />} onClick={() => ask({ type: 'ticket_attach', id: ticket.id })}>
            {words.linkFile}
          </Button>}
        </Files>
      </section>
      {!ticket.parent && (
        <section className="mt-8" aria-label={words.subTickets}>
          <Heading label={words.subTickets} count={subCount(ticket, tickets)} />
          {subs.length > 0 && (
            <div className="border-t border-border">
              {subs.map(sub => (
                <button key={sub.id} type="button" onClick={() => post({ type: 'ticket_open', id: sub.id })} className="flex h-10 w-full min-w-0 items-center gap-2.5 border-b border-border px-1 text-left text-sm hover:bg-fill-subtle">
                  <StateMark state={sub.state} />
                  <span className="shrink-0 text-xs text-muted-foreground">{sub.id}</span>
                  <span className="min-w-0 truncate font-medium">{sub.title}</span>
                  <span className="ml-auto shrink-0 text-xs text-muted-foreground">{sub.state === 'done' ? sub.doneBy : sub.state === 'in_progress' ? sub.workerName : sub.assigneeName}</span>
                </button>
              ))}
            </div>
          )}
          {!state.ticketPanelReadOnly && <Button size="sm" variant="ghost" icon={<Plus />} className="mt-1 -ml-2" onClick={onAddSub}>
            {words.addSub}
          </Button>}
        </section>
      )}
      <section className="mt-10" aria-label={words.activity}>
        <Heading label={words.activity} big />
        <Feed record={state.record} words={words} language={state.language} />
        {/* One box per ticket: what was typed on one never goes to the next. */}
        <CommentBox key={ticket.id} {...view} />
      </section>
    </>
  );
}

/** The path, the place in the list with previous and next, large or back to the panel, and the ticket's menu. */
function Top({ view, large }: { view: View; large: boolean }) {
  const { ticket, tickets, words, state } = view;
  const order = walkOrder(tickets);
  const at = order.findIndex(other => other.id === ticket.id);
  const before = at > 0 ? order[at - 1] : undefined;
  const after = at >= 0 && at < order.length - 1 ? order[at + 1] : undefined;
  const goal = ticket.goal ? state.goals?.find(candidate => candidate.id === ticket.goal) : undefined;
  const voiding = useVoid(ticket, words);
  const removing = useDelete(ticket, tickets, words, 'ticket_delete');
  const purging = usePurge(ticket, tickets, words);
  return (
    <header className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-border px-3">
      <Breadcrumb label={words.title} className="min-w-0">
        <Crumb as="button" onClick={() => post({ type: 'ticket_close' })}>
          {words.title}
        </Crumb>
        {goal && (
          <Crumb as="button" onClick={() => post({ type: 'ticket_goal_open', id: goal.id })}>
            {goal.title}
          </Crumb>
        )}
        {ticket.parent && (
          <Crumb as="button" onClick={() => ticket.parent && post({ type: 'ticket_open', id: ticket.parent })}>
            {ticket.parent}
          </Crumb>
        )}
        <Crumb as="span" isCurrent>
          {ticket.id}
        </Crumb>
      </Breadcrumb>
      <div className="flex shrink-0 items-center gap-0.5">
        {at >= 0 && <span className="mr-1.5 text-xs whitespace-nowrap text-muted-foreground tabular-nums">{`${at + 1} / ${order.length}`}</span>}
        <Button variant="ghost" size="icon-sm" aria-label={words.previous} tooltip={words.previous} disabled={!before} onClick={() => before && post({ type: 'ticket_open', id: before.id })}>
          <ChevronUp />
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label={words.next} tooltip={words.next} disabled={!after} onClick={() => after && post({ type: 'ticket_open', id: after.id })}>
          <ChevronDown />
        </Button>
        {large ? (
          <Button variant="ghost" size="icon-sm" aria-label={words.collapse} tooltip={words.collapse} onClick={() => post({ type: 'ticket_collapse' })}>
            <Minimize2 />
          </Button>
        ) : (
          <Button variant="ghost" size="icon-sm" aria-label={words.expand} tooltip={words.expand} onClick={() => post({ type: 'ticket_expand', id: ticket.id })}>
            <Maximize2 />
          </Button>
        )}
        {!state.ticketPanelReadOnly && <DropdownMenu>
          <DropdownMenu.Trigger variant="ghost" size="icon-sm" aria-label={words.more} tooltip={words.more}>
            <Ellipsis />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="end">
            {ticket.state !== 'void' && (
              <DropdownMenu.Item onClick={voiding.run}>
                <Ban />
                {words.voidIt}
              </DropdownMenu.Item>
            )}
            <DropdownMenu.Item onClick={removing.run}>
              <Trash2 />
              {words.delete}
            </DropdownMenu.Item>
            <DropdownMenu.Item variant="destructive" onClick={purging.run}>
              <Trash2 />
              {words.deleteForever}
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu>}
      </div>
      {!state.ticketPanelReadOnly && <>{voiding.dialog}{removing.dialog}{purging.dialog}</>}
    </header>
  );
}

export function TicketView({ state, ticket, tickets, large, onAddSub }: { state: TicketsState; ticket: Full; tickets: Full[]; large: boolean; onAddSub: () => void }) {
  const view: View = { state, words: state.strings, ticket, tickets: tickets.filter(other => !other.deleted) };
  // Opened large, the focus goes to the content, not the first button of the path.
  const body = useRef<HTMLDivElement>(null);
  if (large) {
    return (
      <Dialog open onOpenChange={open => !open && post({ type: 'ticket_collapse' })}>
        <DialogContent size="xl" showCloseButton={false} initialFocus={body} className="h-[calc(100dvh-4rem)] max-w-5xl overflow-hidden p-0">
          <DialogTitle className="sr-only">{ticket.title}</DialogTitle>
          <Top view={view} large />
          <ReadOnlyNotice state={state} />
          <div className="flex min-h-0 flex-1">
            <div ref={body} tabIndex={-1} className="min-h-0 min-w-0 flex-1 overflow-y-auto outline-none">
              <article className="mx-auto max-w-3xl px-10 py-8">
                <Content view={view} narrow={false} onAddSub={onAddSub} />
              </article>
            </div>
            <aside className="w-80 shrink-0 overflow-y-auto border-l border-border bg-surface-panel px-5 py-6">
              <h2 className="mb-2 text-xs font-medium text-muted-foreground">{view.words.properties}</h2>
              <Properties {...view} />
            </aside>
          </div>
        </DialogContent>
      </Dialog>
    );
  }
  return (
    <div className="flex h-full min-h-0 flex-col">
      <Top view={view} large={false} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <article className="mx-auto max-w-3xl px-4 py-6 sm:px-8">
          <Content view={view} narrow onAddSub={onAddSub} />
        </article>
      </div>
    </div>
  );
}
