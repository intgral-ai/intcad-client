// A goal's page, as Linear shows a project: the person's request word for word, the numbers to
// check with the value last measured and whether it was met, each revision round (closed: its
// picture, numbers and design version; open: what the person asked for it and its change
// tickets), the linked files, and the record; its properties beside (large) or under (narrow) it.
// A closed goal takes the person's words for its next round.
import { Ban, Ellipsis, Goal as GoalIcon, Maximize2, Minimize2, RotateCcw } from 'lucide-react';
import type { ReactNode } from 'react';
import { useState } from 'react';
import type { Goal, GoalCheck, TicketsState } from '../host';
import { ReadOnlyNotice } from './ReadOnlyNotice';
import { ask, pictureUrl, post } from '../host';
import { StateMark, goalMark } from './icons';
import { Feed, Files, Person, Prop, Reason } from './parts';
import { fill, goalWord, moment, refusalText } from './shared';
import { LegacyErrorNotice } from './ErrorNotice';
import type { Full, Words } from './shared';
import { Badge } from '@/ds/components/Badge';
import { Breadcrumb, Crumb } from '@/ds/components/Breadcrumb';
import { Button } from '@/ds/components/Button';
import { Dialog, DialogContent, DialogTitle } from '@/ds/components/Dialog';
import { DropdownMenu } from '@/ds/components/DropdownMenu';
import { Meter } from '@/ds/components/Meter';

interface View {
  state: TicketsState;
  words: Words;
  goal: Goal;
  /** The live tickets (not deleted). */
  tickets: Full[];
}

/** Met or not, as a small badge. */
function Verdict({ pass, words }: { pass: boolean | null; words: Words }) {
  if (pass === null) return null;
  return (
    <Badge variant={pass ? 'success' : 'destructive'} emphasis="subtle" size="sm" className="shrink-0">
      {pass ? words.pass : words.fail}
    </Badge>
  );
}

/** A check as a row: the line, the value measured, met or not, and where the value comes from; a long value wraps under the line. */
function CheckRow({ check, words, n }: { check: GoalCheck; words: Words; n?: number }) {
  return (
    <li className="flex min-h-10 items-start gap-3 border-b border-border px-1 py-2 text-sm">
      {n !== undefined && <span className="w-4 shrink-0 text-right text-xs leading-5 text-muted-foreground tabular-nums">{n}</span>}
      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-0 grow-999 basis-48 break-words">{check.line}</span>
        <span className="flex max-w-full min-w-0 grow items-center justify-between gap-3">
          <span className="min-w-0 break-words tabular-nums">{check.measured ?? <span className="text-xs text-muted-foreground">{words.notMeasured}</span>}</span>
          <Verdict pass={check.pass} words={words} />
          {check.from && <span className="hidden w-28 shrink-0 truncate text-right text-xs text-muted-foreground sm:inline">{check.from}</span>}
        </span>
      </div>
    </li>
  );
}

/** The person's words, quoted, with whose they are. */
function Quote({ who, text, words }: { who: string | null; text: string; words: Words }) {
  return (
    <figure>
      <figcaption className="mb-1 text-xs text-muted-foreground">{who ? fill(words.requestOf, { who }) : words.request}</figcaption>
      <blockquote className="border-l-2 border-border pl-3 text-sm leading-relaxed break-words whitespace-pre-wrap">{text}</blockquote>
    </figure>
  );
}

/** A ticket under its round: mark, number, title, and on the right who did it, who works it, or who it is assigned to. */
function TicketRow({ ticket }: { ticket: Full }) {
  const who = ticket.state === 'done' ? (ticket.doneBy ?? ticket.workerName) : ticket.state === 'in_progress' ? ticket.workerName : ticket.assigneeName;
  return (
    <button type="button" onClick={() => post({ type: 'ticket_open', id: ticket.id })} className="flex h-10 w-full min-w-0 items-center gap-2.5 border-b border-border px-1 text-left text-sm hover:bg-fill-subtle" data-ticket={ticket.id}>
      <StateMark state={ticket.state} />
      <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{ticket.id}</span>
      <span className="min-w-0 truncate font-medium">{ticket.title}</span>
      {who && <span className="ml-auto shrink-0 pl-3 text-xs text-muted-foreground">{who}</span>}
    </button>
  );
}

function Section({ label, count, children }: { label: string; count?: number; children: ReactNode }) {
  return (
    <section className="mt-9" aria-label={label}>
      <h2 className="mb-2 text-sm font-medium">
        {label}
        {count ? <span className="ml-1.5 text-muted-foreground tabular-nums">{count}</span> : null}
      </h2>
      {children}
    </section>
  );
}

/** The rounds, oldest first; a blocked ticket is listed first in its round, with its reason. */
function Rounds({ goal, tickets, words, language }: { goal: Goal; tickets: Full[]; words: Words; language: string }) {
  return (
    <Section label={words.rounds}>
      <ol className="flex flex-col gap-6">
        {goal.rounds.map(round => {
          const mine = round.tickets.map(id => tickets.find(ticket => ticket.id === id)).filter((ticket): ticket is Full => Boolean(ticket));
          const ordered = [...mine.filter(ticket => ticket.state === 'blocked'), ...mine.filter(ticket => ticket.state !== 'blocked')];
          return (
            <li key={round.n} data-round={round.n}>
              <div className="mb-2 flex items-center gap-2 text-sm">
                <StateMark state={round.open ? 'confirmed' : 'done'} size={16} />
                <span className="font-medium">{fill(words.round, { n: String(round.n) })}</span>
                <span className="ml-auto text-xs text-muted-foreground">{round.open ? words.roundOpen : fill(words.roundClosed, { at: round.closed ? moment(round.closed, language) : '' })}</span>
              </div>
              <div className="ml-6 flex flex-col gap-3">
                {round.request && <Quote who={round.requester} text={round.request} words={words} />}
                {!round.open && (round.picture || round.numbers.length > 0 || round.design) && (
                  <div className="flex min-w-0 flex-wrap gap-4">
                    {round.picture && (
                      <div className="shrink-0 self-start overflow-hidden rounded-xl border border-border bg-fill">
                        <img src={pictureUrl(round.picture)} alt={fill(words.round, { n: String(round.n) })} className="block h-28 w-auto max-w-44 object-cover" draggable={false} />
                      </div>
                    )}
                    <div className="min-w-0 grow basis-60">
                      <ul className="border-t border-border">
                        {round.numbers.map((number, at) => (
                          <CheckRow key={at} check={{ line: number.line, measured: number.measured, pass: number.pass, from: null }} words={words} />
                        ))}
                      </ul>
                      {round.design && <p className="mt-2 text-xs text-muted-foreground">{fill(words.version, { file: round.design })}</p>}
                    </div>
                  </div>
                )}
                {ordered.length > 0 && (
                  <div>
                    {round.open && round.n > 1 && <p className="mb-1 text-xs text-muted-foreground">{words.changeTickets}</p>}
                    <div className="border-t border-border">
                      {ordered.map(ticket => (
                        <div key={ticket.id}>
                          <TicketRow ticket={ticket} />
                          {ticket.state === 'blocked' && ticket.blocked && <p className="border-b border-border py-1.5 pr-1 pl-7 text-xs break-words text-muted-foreground">{ticket.blocked}</p>}
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </Section>
  );
}

function Properties({ goal, words, state }: View) {
  const { done, total } = goal.progress;
  const round = goal.rounds[goal.rounds.length - 1]?.n ?? 1;
  return (
    <dl className="flex flex-col" aria-label={words.properties}>
      <Prop label={words.state}>
        <StateMark state={goalMark(goal.shown)} />
        <span>{goalWord(words, goal.shown)}</span>
      </Prop>
      {goal.shown === 'blocked' && goal.blocked && (
        <Prop label={words.stateBlocked}>
          <span className="whitespace-pre-wrap text-muted-foreground">{goal.blocked}</span>
        </Prop>
      )}
      {goal.state === 'void' && goal.void && (
        <Prop label={words.voided}>
          <span className="whitespace-pre-wrap text-muted-foreground">{goal.void}</span>
        </Prop>
      )}
      <Prop label={words.progress}>
        <span className="flex w-full items-center gap-2">
          <Meter value={done} max={total || 1} aria-label={words.progress} aria-valuetext={`${done}/${total}`} className="flex-1" />
          <span className="text-xs text-muted-foreground tabular-nums">{`${done}/${total}`}</span>
        </span>
      </Prop>
      <Prop label={words.rounds}>
        <span>{fill(words.round, { n: String(round) })}</span>
      </Prop>
      <Prop label={words.assignee}>
        <Person name={goal.requester} none={words.workerNone} />
      </Prop>
      <Prop label={words.creator}>
        <Person name={goal.creator} none="—" />
        <span className="text-xs text-muted-foreground">{moment(goal.created, state.language)}</span>
      </Prop>
    </dl>
  );
}

/** A closed goal's next round: the person's words, which the app hands to the Assistant. */
function NextRound({ goal, words }: { goal: Goal; words: Words }) {
  const [asking, setAsking] = useState(false);
  const n = (goal.rounds[goal.rounds.length - 1]?.n ?? 0) + 1;
  return (
    <>
      <Button size="sm" variant="primary" onClick={() => setAsking(true)}>
        {fill(words.nextRound, { n: String(n) })}
      </Button>
      {asking && (
        <Reason
          title={fill(words.nextRound, { n: String(n) })}
          placeholder={words.roundWords}
          confirm={fill(words.nextRound, { n: String(n) })}
          cancel={words.cancel}
          required
          onGive={words_ => ask({ type: 'ticket_goal_round', id: goal.id, words: words_ })}
          onClose={() => setAsking(false)}
        />
      )}
    </>
  );
}

function Content({ view, narrow }: { view: View; narrow: boolean }) {
  const { goal, words, state, tickets } = view;
  return (
    <>
      {state.error && (
        <div className="mb-4"><LegacyErrorNotice text={refusalText(state)} words={words} context={state.workItemsContext ?? undefined} /></div>
      )}
      <div className="mb-4 flex size-10 items-center justify-center rounded-lg bg-fill text-muted-foreground">
        <GoalIcon className="size-5" aria-hidden />
      </div>
      <h1 className="text-2xl leading-tight font-semibold break-words">{goal.title}</h1>
      <div className="mt-4">
        <Quote who={goal.requester || null} text={goal.request} words={words} />
      </div>
      {goal.state === 'closed' && (
        <div className="mt-4">
          <NextRound goal={goal} words={words} />
        </div>
      )}
      {narrow && (
        <div className="mt-5">
          <Properties {...view} />
        </div>
      )}
      {goal.checks.length > 0 && (
        <Section label={words.checks} count={goal.checks.length}>
          <ol className="border-t border-border">
            {goal.checks.map((check, at) => (
              <CheckRow key={at} check={check} words={words} n={at + 1} />
            ))}
          </ol>
        </Section>
      )}
      <Rounds goal={goal} tickets={tickets} words={words} language={state.language} />
      <Section label={words.files} count={goal.files.length}>
        <Files files={goal.files} words={words} />
      </Section>
      <Section label={words.activity}>
        <Feed record={state.goalRecord ?? []} words={words} language={state.language} />
      </Section>
    </>
  );
}

function Top({ view, large }: { view: View; large: boolean }) {
  const { goal, words } = view;
  const [voiding, setVoiding] = useState(false);
  return (
    <header className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-border px-3">
      <Breadcrumb label={words.title} className="min-w-0">
        <Crumb as="button" onClick={() => post({ type: 'ticket_close' })}>
          {words.title}
        </Crumb>
        <Crumb as="span" isCurrent>
          {goal.title}
        </Crumb>
      </Breadcrumb>
      <div className="flex shrink-0 items-center gap-0.5">
        {large ? (
          <Button variant="ghost" size="icon-sm" aria-label={words.collapse} tooltip={words.collapse} onClick={() => post({ type: 'ticket_collapse' })}>
            <Minimize2 />
          </Button>
        ) : (
          <Button variant="ghost" size="icon-sm" aria-label={words.expand} tooltip={words.expand} onClick={() => post({ type: 'ticket_expand', id: goal.id })}>
            <Maximize2 />
          </Button>
        )}
        {!view.state.ticketPanelReadOnly && <DropdownMenu>
          <DropdownMenu.Trigger variant="ghost" size="icon-sm" aria-label={words.more} tooltip={words.more}>
            <Ellipsis />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="end">
            {goal.state === 'void' ? (
              <DropdownMenu.Item onClick={() => ask({ type: 'ticket_goal_restore', id: goal.id })}>
                <RotateCcw />
                {words.restore}
              </DropdownMenu.Item>
            ) : (
              <DropdownMenu.Item onClick={() => setVoiding(true)}>
                <Ban />
                {words.voidIt}
              </DropdownMenu.Item>
            )}
          </DropdownMenu.Content>
        </DropdownMenu>}
      </div>
      {voiding && !view.state.ticketPanelReadOnly && (
        <Reason
          title={fill(words.voidTitle, { id: goal.title })}
          placeholder={words.voidWhy}
          confirm={words.voidIt.replace(/…$/, '')}
          cancel={words.cancel}
          required
          onGive={reason => ask({ type: 'ticket_goal_void', id: goal.id, reason })}
          onClose={() => setVoiding(false)}
        />
      )}
    </header>
  );
}

export function GoalView({ state, goal, tickets, large }: { state: TicketsState; goal: Goal; tickets: Full[]; large: boolean }) {
  const view: View = { state, words: state.strings, goal, tickets: tickets.filter(ticket => !ticket.deleted) };
  if (large) {
    return (
      <Dialog open onOpenChange={open => !open && post({ type: 'ticket_collapse' })}>
        <DialogContent size="xl" showCloseButton={false} className="h-[calc(100dvh-4rem)] max-w-5xl overflow-hidden p-0">
          <DialogTitle className="sr-only">{goal.title}</DialogTitle>
          <Top view={view} large />
          <ReadOnlyNotice state={state} />
          <div className="flex min-h-0 flex-1">
            <div className="min-h-0 min-w-0 flex-1 overflow-y-auto">
              <article className="mx-auto max-w-3xl px-10 py-8">
                <Content view={view} narrow={false} />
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
          <Content view={view} narrow />
        </article>
      </div>
    </div>
  );
}
