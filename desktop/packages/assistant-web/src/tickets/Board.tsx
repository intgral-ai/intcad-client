// The Tickets panel's list: the project's goals on top, each with its state, round and progress
// and, unfolded, its tickets (a blocked one says why under its line); then the tickets that belong
// to no goal, in groups by state, sub-tickets under their parent. The menu hands everything to the
// Assistant, asks it to draft, and opens the void and deleted tickets. Mastra's parts throughout.
import { Archive, Box, Ellipsis, Goal as GoalIcon, Lock, Paperclip, Plus, Sparkles, Trash2, Wand2, X } from 'lucide-react';
import type { ReactNode } from 'react';
import { useState } from 'react';
import type { Goal, TicketsState } from '../host';
import { ask, post } from '../host';
import { GROUPS, StateMark, goalMark } from './icons';
import { byState, day, fill, goalWord, names, refusalText, stateWord, subCount, subsOf } from './shared';
import type { Full, Words } from './shared';
import { useAccept, useDelete, usePurge } from './steps';
import { LegacyErrorNotice } from './ErrorNotice';
import { Badge } from '@/ds/components/Badge';
import { Breadcrumb, Crumb } from '@/ds/components/Breadcrumb';
import { Button } from '@/ds/components/Button';
import { DisclosureChevron } from '@/ds/components/DisclosureChevron';
import { DropdownMenu } from '@/ds/components/DropdownMenu';
import { EmptyState } from '@/ds/components/EmptyState';
import { Meter } from '@/ds/components/Meter';

interface Ctx {
  state: TicketsState;
  words: Words;
  /** Every live ticket (for a parent's count); `shown`: those the part's filter lets through. */
  live: Full[];
  shown: Full[];
}

/** The right end of a line: who works it (the Assistant's pulses), the ticket taken next, else its parts; files, a lock while it waits, the day when there is room. */
function Tail({ ticket, ctx }: { ticket: Full; ctx: Ctx }) {
  const working = ticket.state === 'in_progress' ? ticket.workerName : null;
  const next = !working && ctx.state.next === ticket.id;
  const [part, ...others] = ticket.parts;
  return (
    <span className="ml-auto flex shrink-0 items-center gap-2 pl-3 text-xs whitespace-nowrap text-muted-foreground">
      {working && (
        <Badge variant="info" emphasis="subtle" size="sm" indicator={ticket.worker === 'assistant' ? 'pulse' : 'dot'}>
          {working}
        </Badge>
      )}
      {next && (
        <Badge variant="neutral" emphasis="subtle" size="sm">
          {ctx.words.nextUp}
        </Badge>
      )}
      {!working && !next && part && (
        <span className="inline-flex max-w-24 items-center gap-1 sm:max-w-40">
          <span className="truncate">{part.id}</span>
          {others.length > 0 && <span>{`+${others.length}`}</span>}
        </span>
      )}
      {ticket.attachments.length > 0 && (
        <span className="inline-flex items-center gap-0.5">
          <Paperclip className="size-3" aria-hidden />
          {ticket.attachments.length}
        </span>
      )}
      {ticket.openWaits.length > 0 && (
        <span title={`${ctx.words.waitsFor} ${names(ticket.openWaits, ctx.state.language)}`} aria-label={ctx.words.waitsFor}>
          <Lock className="size-3" aria-hidden />
        </span>
      )}
      <span className="hidden md:inline">{day(ticket.created, ctx.state.language)}</span>
    </span>
  );
}

/** A draft the Assistant proposed: Accept and Decline right on its line. */
function DraftButtons({ ticket, ctx }: { ticket: Full; ctx: Ctx }) {
  const accept = useAccept(ticket, ctx.live, ctx.words);
  const decline = useDelete(ticket, ctx.live, ctx.words, 'ticket_decline');
  return (
    <span className="ml-2 flex shrink-0 items-center gap-1">
      <Button size="sm" variant="primary" onClick={accept.run}>
        {ctx.words.confirm}
      </Button>
      <Button size="sm" variant="ghost" onClick={decline.run}>
        {ctx.words.decline}
      </Button>
      {accept.dialog}
      {decline.dialog}
    </span>
  );
}

/** One ticket's line; `indent` steps it in under its goal or parent; `fold` is the chevron of a parent's sub-tickets. */
function Line({ ticket, ctx, indent, fold }: { ticket: Full; ctx: Ctx; indent: number; fold?: { open: boolean; toggle: () => void } }) {
  const count = subCount(ticket, ctx.live);
  const proposing = ticket.state === 'draft' && !ticket.parent;
  const pad = 16 + indent * 20;
  return (
    <div className="min-w-0 hover:bg-fill-subtle" data-line={ticket.id}>
      <div className="flex h-11 min-w-0 items-center pr-4" style={{ paddingLeft: pad - 16 }}>
        <span className="flex w-4 shrink-0 justify-center">
          {fold && (
            <button type="button" aria-expanded={fold.open} aria-label={ctx.words.subTickets} onClick={fold.toggle} className="flex size-4 items-center justify-center rounded-sm text-muted-foreground hover:text-foreground">
              <DisclosureChevron direction="right" open={fold.open} className="size-3.5" />
            </button>
          )}
        </span>
        <button type="button" data-ticket={ticket.id} onClick={() => post({ type: 'ticket_open', id: ticket.id })} className="flex h-full min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-none">
          <span className="flex size-5 shrink-0 items-center justify-center" title={stateWord(ctx.words, ticket.state)}>
            <StateMark state={ticket.state} />
          </span>
          <span className="shrink-0 text-sm text-muted-foreground tabular-nums">{ticket.id}</span>
          <span className="min-w-0 truncate text-sm font-medium">{ticket.title}</span>
          {count && <span className="shrink-0 rounded-full border border-border px-1.5 text-xs text-muted-foreground tabular-nums">{count}</span>}
          {!proposing && <Tail ticket={ticket} ctx={ctx} />}
        </button>
        {proposing && !ctx.state.ticketPanelReadOnly && <DraftButtons ticket={ticket} ctx={ctx} />}
      </div>
      {ticket.state === 'blocked' && ticket.blocked && (
        <p className="-mt-1 pr-4 pb-2.5 text-xs leading-snug break-words text-muted-foreground" style={{ paddingLeft: pad + 28 }}>
          {ticket.blocked}
        </p>
      )}
    </div>
  );
}

/** A ticket with its sub-tickets folded under it. */
function WithSubs({ ticket, ctx, indent }: { ticket: Full; ctx: Ctx; indent: number }) {
  const [open, setOpen] = useState(true);
  const subs = byState(subsOf(ticket, ctx.shown));
  return (
    <>
      <Line ticket={ticket} ctx={ctx} indent={indent} fold={subs.length ? { open, toggle: () => setOpen(!open) } : undefined} />
      {open && subs.map(sub => <Line key={sub.id} ticket={sub} ctx={ctx} indent={indent + 1} />)}
    </>
  );
}

/** A heading bar that stays on top while its section scrolls. */
function Bar({ children, tint }: { children: ReactNode; tint?: string }) {
  return (
    <div className="sticky top-0 z-10 bg-background">
      <div className="flex h-10 items-center gap-2 bg-fill-subtle/40 px-4 text-sm" style={tint ? { backgroundColor: tint } : undefined}>
        {children}
      </div>
    </div>
  );
}

/** A goal's line, as Linear lists a project: mark, name, state, round, progress; unfolded, its tickets in the list's order, a blocked one first once nothing is under way. */
function GoalLine({ goal, ctx }: { goal: Goal; ctx: Ctx }) {
  const [open, setOpen] = useState(goal.shown !== 'closed');
  const mine = byState(ctx.shown.filter(ticket => ticket.goal === goal.id && ticket.state !== 'void'));
  const round = goal.rounds[goal.rounds.length - 1]?.n ?? 1;
  const { done, total } = goal.progress;
  return (
    <section aria-label={goal.title} data-goal={goal.id}>
      <div className="flex h-12 min-w-0 items-center pr-4 hover:bg-fill-subtle">
        <span className="flex w-4 shrink-0 justify-center">
          {mine.length > 0 && (
            <button type="button" aria-expanded={open} aria-label={ctx.words.goal} onClick={() => setOpen(!open)} className="flex size-4 items-center justify-center rounded-sm text-muted-foreground hover:text-foreground">
              <DisclosureChevron direction="right" open={open} className="size-3.5" />
            </button>
          )}
        </span>
        <button type="button" onClick={() => post({ type: 'ticket_goal_open', id: goal.id })} className="flex h-full min-w-0 flex-1 items-center gap-2.5 text-left focus-visible:outline-none">
          <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-fill text-muted-foreground">
            <GoalIcon className="size-3.5" aria-hidden />
          </span>
          <span className="min-w-0 truncate text-sm font-semibold">{goal.title}</span>
          <span className="ml-auto flex shrink-0 items-center gap-2 pl-3 text-xs whitespace-nowrap text-muted-foreground">
            <span title={goalWord(ctx.words, goal.shown)} aria-label={goalWord(ctx.words, goal.shown)}>
              <StateMark state={goalMark(goal.shown)} />
            </span>
            <span>{fill(ctx.words.round, { n: String(round) })}</span>
            <Meter value={done} max={total || 1} aria-label={ctx.words.progress} aria-valuetext={`${done}/${total}`} className="w-12" />
            <span className="min-w-6 text-right tabular-nums">{`${done}/${total}`}</span>
          </span>
        </button>
      </div>
      {open && mine.map(ticket => <Line key={ticket.id} ticket={ticket} ctx={ctx} indent={1} />)}
    </section>
  );
}

/** The void and the deleted tickets and goals: each can be restored; a deleted ticket can also go for good. */
function SetAside({ state, tickets, onBack }: { state: TicketsState; tickets: Full[]; onBack: () => void }) {
  const words = state.strings;
  const voided = tickets.filter(ticket => ticket.state === 'void' && !ticket.deleted);
  const deleted = tickets.filter(ticket => ticket.deleted);
  const goals = (state.goals ?? []).filter(goal => goal.state === 'void');
  const empty = !voided.length && !deleted.length && !goals.length;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex h-12 shrink-0 items-center border-b border-border px-3">
        <Breadcrumb label={words.title} className="min-w-0">
          <Crumb as="button" onClick={onBack}>
            {words.title}
          </Crumb>
          <Crumb as="span" isCurrent>
            {words.setAside}
          </Crumb>
        </Breadcrumb>
      </header>
      {state.error && (
        <div className="mx-4 mt-3"><LegacyErrorNotice text={refusalText(state)} words={words} context={state.workItemsContext ?? undefined} /></div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {empty && <EmptyState iconSlot={null} titleSlot={words.noSetAside} className="py-16" />}
        {(voided.length > 0 || goals.length > 0) && (
          <section aria-label={words.voided}>
            <Bar>
              <span className="font-medium">{words.voided}</span>
              <span className="text-muted-foreground">{voided.length + goals.length}</span>
            </Bar>
            {goals.map(goal => (
              <AsideLine key={goal.id} id={goal.id} title={goal.title} why={goal.void ?? null} icon={<GoalIcon className="size-3.5 text-muted-foreground" aria-hidden />}>
                {!state.ticketPanelReadOnly && <Button size="sm" onClick={() => ask({ type: 'ticket_goal_restore', id: goal.id })}>
                  {words.restore}
                </Button>}
              </AsideLine>
            ))}
            {voided.map(ticket => (
              <AsideLine key={ticket.id} id={ticket.id} title={ticket.title} why={ticket.void ?? null} icon={<StateMark state="void" />}>
                {!state.ticketPanelReadOnly && <Button size="sm" onClick={() => ask({ type: 'ticket_restore', id: ticket.id })}>
                  {words.restore}
                </Button>}
              </AsideLine>
            ))}
          </section>
        )}
        {deleted.length > 0 && (
          <section aria-label={words.deleted}>
            <Bar>
              <span className="font-medium">{words.deleted}</span>
              <span className="text-muted-foreground">{deleted.length}</span>
            </Bar>
            {deleted.map(ticket => (
              <DeletedLine key={ticket.id} ticket={ticket} tickets={tickets} words={words} readOnly={state.ticketPanelReadOnly} />
            ))}
          </section>
        )}
      </div>
    </div>
  );
}

function AsideLine({ id, title, why, icon, children }: { id: string; title: string; why: string | null; icon: ReactNode; children: ReactNode }) {
  return (
    <div className="px-4 py-2" data-aside={id}>
      <div className="flex min-w-0 items-center gap-2">
        <span className="flex size-5 shrink-0 items-center justify-center">{icon}</span>
        <span className="shrink-0 text-sm text-muted-foreground">{id}</span>
        <span className="min-w-0 flex-1 truncate text-sm">{title}</span>
        <span className="flex shrink-0 items-center gap-1">{children}</span>
      </div>
      {why && <p className="mt-0.5 pl-7 text-xs break-words text-muted-foreground">{why}</p>}
    </div>
  );
}

function DeletedLine({ ticket, tickets, words, readOnly }: { ticket: Full; tickets: Full[]; words: Words; readOnly?: boolean }) {
  const purge = usePurge(ticket, tickets, words);
  return (
    <AsideLine id={ticket.id} title={ticket.title} why={null} icon={<StateMark state={ticket.state} />}>
      {!readOnly && <><Button size="sm" onClick={() => ask({ type: 'ticket_restore', id: ticket.id })}>
        {words.restore}
      </Button>
      <Button size="icon-sm" variant="ghost" aria-label={words.deleteForever} tooltip={words.deleteForever} onClick={purge.run}>
        <Trash2 />
      </Button>
      {purge.dialog}</>}
    </AsideLine>
  );
}

export function Board({ state, tickets, onNew }: { state: TicketsState; tickets: Full[]; onNew: () => void }) {
  const [aside, setAside] = useState(false);
  const words = state.strings;
  if (aside) return <SetAside state={state} tickets={tickets} onBack={() => setAside(false)} />;
  const live = tickets.filter(ticket => !ticket.deleted);
  const filter = state.filter;
  const shown = filter ? live.filter(ticket => ticket.parts.some(part => part.kind === filter.kind && part.id === filter.id)) : live;
  const ctx: Ctx = { state, words, live, shown };
  const goals = (state.goals ?? []).filter(goal => goal.state !== 'void');
  // A goal's tickets stand under their goal; a sub-ticket under its parent when that is shown.
  const loose = shown.filter(ticket => !ticket.goal && ticket.state !== 'void' && (!ticket.parent || !shown.some(other => other.id === ticket.parent)));
  const groups = GROUPS.map(name => ({ name, tickets: byState(loose.filter(ticket => ticket.state === name)) })).filter(group => group.tickets.length);
  const counted = live.filter(ticket => ticket.state !== 'void').length;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-border pr-3 pl-4">
        <div className="flex min-w-0 items-baseline gap-2">
          <h1 className="truncate text-sm font-medium">{words.title}</h1>
          {counted > 0 && <span className="text-sm text-muted-foreground tabular-nums">{counted}</span>}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <DropdownMenu>
            <DropdownMenu.Trigger variant="ghost" size="icon-sm" aria-label={words.more} tooltip={words.more}>
              <Ellipsis />
            </DropdownMenu.Trigger>
            <DropdownMenu.Content align="end">
              <DropdownMenu.Item disabled={!state.project || state.assistant === false} onClick={() => ask({ type: 'ticket_run_all' })}>
                <Wand2 />
                {words.runAll}
              </DropdownMenu.Item>
              <DropdownMenu.Item disabled={!state.project || state.assistant === false} onClick={() => ask({ type: 'ticket_ask_draft' })}>
                <Sparkles />
                {words.askDraft}
              </DropdownMenu.Item>
              <DropdownMenu.Separator />
              <DropdownMenu.Item onClick={() => setAside(true)}>
                <Archive />
                {words.setAside}
              </DropdownMenu.Item>
            </DropdownMenu.Content>
          </DropdownMenu>
          <Button size="sm" icon={<Plus />} onClick={onNew} disabled={!state.project || state.ticketPanelReadOnly}>
            {words.newTicket}
          </Button>
        </div>
      </header>
      {filter && (
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border pr-2 pl-4 text-sm">
          <Box className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
          <span className="min-w-0 flex-1 truncate">{fill(words.filterPart, { part: filter.id })}</span>
          <Button variant="ghost" size="icon-sm" aria-label={words.clear} tooltip={words.clear} onClick={() => post({ type: 'ticket_filter_clear' })}>
            <X />
          </Button>
        </div>
      )}
      {state.error && (
        <div className="mx-4 mt-3"><LegacyErrorNotice text={refusalText(state)} words={words} context={state.workItemsContext ?? undefined} /></div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {!goals.length && !groups.length ? (
          <EmptyState
            iconSlot={null}
            titleSlot={state.project ? words.empty : words.noProject}
            className="px-6 py-16"
            actionSlot={
              state.project && (
                <div className="flex flex-wrap justify-center gap-2">
                  <Button size="sm" icon={<Sparkles />} onClick={() => ask({ type: 'ticket_ask_draft' })}>
                    {words.askDraft}
                  </Button>
                  <Button size="sm" icon={<Plus />} onClick={onNew} disabled={state.ticketPanelReadOnly}>
                    {words.newTicket}
                  </Button>
                </div>
              )
            }
          />
        ) : (
          <>
            {goals.length > 0 && (
              <section aria-label={words.goals}>
                <Bar>
                  <span className="font-medium">{words.goals}</span>
                  <span className="text-muted-foreground">{goals.length}</span>
                </Bar>
                {goals.map(goal => (
                  <GoalLine key={goal.id} goal={goal} ctx={ctx} />
                ))}
              </section>
            )}
            {goals.length > 0 && groups.length > 0 && (
              <Bar>
                <span className="font-medium">{words.standalone}</span>
                <span className="text-muted-foreground">{loose.length}</span>
              </Bar>
            )}
            {groups.map(group => {
              const label = group.name === 'draft' ? words.proposed : stateWord(words, group.name);
              return (
                <section key={group.name} aria-label={label}>
                  <Bar>
                    <span className="flex size-5 items-center justify-center">
                      <StateMark state={group.name} />
                    </span>
                    <span className="font-medium">{label}</span>
                    <span className="text-muted-foreground">{group.tickets.length}</span>
                  </Bar>
                  {group.tickets.map(ticket => (
                    <WithSubs key={ticket.id} ticket={ticket} ctx={ctx} indent={0} />
                  ))}
                </section>
              );
            })}
          </>
        )}
      </div>
    </div>
  );
}
