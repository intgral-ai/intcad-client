// Pieces the ticket page and the goal page share: a property row, a person's name, linked files,
// the record (steps as lines, comments as Mastra's comment cards) and the two small questions a
// step may ask first (a reason; a yes to something that cannot be undone).
import { Ban, CircleDot, FileText, FileX, Image as Picture, PenLine, Pencil, Puzzle, RotateCcw, Unlock } from 'lucide-react';
import type { ReactNode } from 'react';
import { useState } from 'react';
import type { TicketAttachment, TicketEvent, TicketsState, WorkItemsCheckout, WorkItemsError } from '../host';
import { ask, pictureUrl } from '../host';
import { ErrorNotice, type ErrorRetry } from './ErrorNotice';
import { fill, goalWord, MAX_REASON, moment, stateWord } from './shared';
import type { Words } from './shared';
import { AttachmentCard } from '@/ds/components/AttachmentCard';
import { Avatar } from '@/ds/components/Avatar';
import { Button } from '@/ds/components/Button';
import { Comment, CommentItem, CommentItemAuthor, CommentItemBody, CommentItemHeader, CommentItemTimestamp, CommentList } from '@/ds/components/Comment';
import { Dialog, DialogAction, DialogBody, DialogCancel, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/ds/components/Dialog';
import { Textarea } from '@/ds/components/Textarea';

/** One property: its name in a narrow column, the value beside it. */
export function Prop({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid min-h-8 grid-cols-[4.5rem_minmax(0,1fr)] items-start gap-2 text-sm">
      <dt className="text-xs leading-8 text-muted-foreground">{label}</dt>
      <dd className="flex min-h-8 min-w-0 flex-wrap items-center gap-1.5 py-1">{children}</dd>
    </div>
  );
}

/**
 * A translated sentence with its values isolated: a label, author, branch or folder from a
 * repository may be right-to-left or contain directional characters, and must not reorder the
 * sentence around it. `fill` stays for plain text; this is for anyone-else's text.
 */
export function Filled({ text, values }: { text: string; values: Record<string, string> }) {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(/\{(\w+)\}/g)) {
    const at = match.index ?? 0;
    if (at > last) parts.push(text.slice(last, at));
    parts.push(<bdi key={at}>{values[match[1]] ?? match[0]}</bdi>);
    last = at + match[0].length;
  }
  if (last < text.length) parts.push(text.slice(last));
  return <>{parts}</>;
}

/** The open copy's header, in every Tickets view: list, detail, comparison and history. */
export function CheckoutNote({ checkout, words, className = '', pending = false, error = null, context, retry }: {
  checkout?: WorkItemsCheckout | null; words: TicketsState['strings']; className?: string;
  /** The header read is still on a worker; known data may stay but is not current. */
  pending?: boolean;
  /** The header read failed or reached its budget: a typed read-only notice, not an empty header. */
  error?: WorkItemsError | null;
  context?: string;
  /** An exact read retry for this view; omitted means the generic Work Items refresh. */
  retry?: ErrorRetry | null;
}) {
  if (error) {
    return <section aria-label={words.workItemsCopyRegion} data-work-items-copy
      className={`rounded-md border border-border bg-card px-3 py-2 ${className}`}>
      <ErrorNotice error={error} words={words} context={context} retry={retry} />
    </section>;
  }
  if (!checkout) {
    if (!pending) return null;
    return <section aria-label={words.workItemsCopyRegion} data-work-items-copy
      className={`rounded-md border border-border bg-card px-3 py-2 ${className}`}>
      <p role="status" className="text-xs text-muted-foreground">{words.workItemsCopyReading}</p>
    </section>;
  }
  const key = checkout.key ?? checkout.item;
  let text: string | null = null;
  let values: Record<string, string> = {};
  switch (checkout.kind) {
    case 'contribution':
      if (checkout.label && key) {
        text = words.workItemsCopyEditingContribution;
        values = { label: checkout.label, key, root: checkout.root };
      } else if (key) {
        text = words.workItemsCopyEditingUnnamed;
        values = { key, root: checkout.root };
      }
      break;
    case 'task':
      if (key) {
        text = words.workItemsCopyEditingResult;
        values = { key };
      }
      break;
    case 'other': {
      const branch = checkout.branch?.replace(/^refs\/heads\//, '') ?? '';
      if (branch) {
        text = words.workItemsCopyEditingBranch;
        values = { branch };
      }
      break;
    }
    case 'detached':
      text = words.workItemsCopyDetached;
      values = { commit: checkout.head.slice(0, 7) };
      break;
  }
  if (!text) return null;
  return (
    <section aria-label={words.workItemsCopyRegion} data-work-items-copy
      className={`rounded-md border border-border bg-card px-3 py-2 ${className}`}>
      <p data-work-items-checkout className="break-all text-xs text-muted-foreground"><Filled text={text} values={values} /></p>
      {pending && <p role="status" className="mt-1 text-xs text-muted-foreground">{words.workItemsCopyReading}</p>}
    </section>
  );
}

/** A person, or a person's Assistant, by name with Mastra's avatar; a dimmed word when nobody. */
export function Person({ name, none }: { name: string | null | undefined; none?: string }) {
  if (!name) return <span className="text-muted-foreground">{none}</span>;
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      <Avatar name={name} size="inline" />
      <span className="truncate">{name}</span>
    </span>
  );
}

const extension = (name: string) => (name.includes('.') ? (name.split('.').pop() ?? '').toUpperCase() : '');

/** Linked files: a picture as its thumbnail, any other file as a card, a missing one dimmed and closed; a click opens a file in the app or the system. */
export function Files({ files, words, children }: { files: TicketAttachment[]; words: Words; children?: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      {files.map(file => {
        if (file.missing) {
          return (
            <div key={file.path} className="w-52 min-w-0 opacity-55" data-missing={file.path} title={file.path}>
              <AttachmentCard name={file.name} typeLabel={words.missing} icon={<FileX aria-hidden />} />
            </div>
          );
        }
        const open = () => ask({ type: 'ticket_attachment', path: file.path });
        if (file.picture) {
          return (
            <button key={file.path} type="button" title={file.name} aria-label={file.name} onClick={open} className="overflow-hidden rounded-xl border border-border bg-fill hover:border-border-hover focus-visible:outline-2 focus-visible:outline-border-focus">
              <img src={pictureUrl(file.picture)} alt={file.name} className="block h-20 w-auto max-w-40 object-cover" draggable={false} />
            </button>
          );
        }
        return (
          <div key={file.path} className="w-52 min-w-0" title={file.path}>
            <AttachmentCard name={file.name} typeLabel={extension(file.name)} icon={<FileText aria-hidden />} onClick={open} />
          </div>
        );
      })}
      {children}
    </div>
  );
}

/** The words for each kind of step, by the store's action names. */
const STEP: Record<string, keyof Words> = {
  drafted: 'didDrafted',
  created: 'didCreated',
  edited: 'didEdited',
  confirmed: 'didConfirmed',
  started: 'didStarted',
  blocked: 'didBlocked',
  unblocked: 'didUnblocked',
  done: 'didDone',
  declined: 'didDeclined',
  deleted: 'didDeleted',
  restored: 'didRestored',
  taken: 'didTaken',
  moved: 'didMoved',
  finished: 'didFinished',
  view_attached: 'didViewAttached',
  voided: 'didVoided',
  parts: 'didParts',
  round: 'didRound',
  closed: 'didClosed',
  round_picture: 'didRoundPicture',
};

const STEP_ICON: Record<string, ReactNode> = {
  drafted: <PenLine />,
  created: <PenLine />,
  edited: <Pencil />,
  blocked: <Ban />,
  voided: <Ban />,
  unblocked: <Unlock />,
  restored: <RotateCcw />,
  parts: <Puzzle />,
  round_picture: <Picture />,
};

/** Steps whose note is what the person or the Assistant wrote with it: shown as a card, not a line. */
const WRITTEN = ['finished', 'blocked', 'unblocked', 'moved', 'voided', 'closed'];

function who(words: Words, event: TicketEvent) {
  if (event.who) return event.who;
  return event.actor === 'person' ? words.actorPerson : event.actor === 'agent' ? words.actorAgent : words.actorApp;
}

/** A card with who wrote it, when, the text and its files: a comment, or what a step said. */
function Card({ event, words, language, text }: { event: TicketEvent; words: Words; language: string; text: string | undefined }) {
  const name = who(words, event);
  return (
    <Comment variant="embed" className="my-2" data-comment={event.at}>
      <CommentList>
        <CommentItem>
          <CommentItemHeader>
            <Avatar name={name} size="inline" />
            <CommentItemAuthor>{name}</CommentItemAuthor>
            <CommentItemTimestamp dateTime={event.at}>{moment(event.at, language)}</CommentItemTimestamp>
          </CommentItemHeader>
          {text && <CommentItemBody className="break-words whitespace-pre-wrap">{text}</CommentItemBody>}
          {event.attachments && event.attachments.length > 0 && (
            <div className="mt-2">
              <Files files={event.attachments} words={words} />
            </div>
          )}
        </CommentItem>
      </CommentList>
    </Comment>
  );
}

/** One step of the record: who did what and when, its short note under it, or what was written with it as a card. */
function Step({ event, words, language, first }: { event: TicketEvent; words: Words; language: string; first?: boolean }) {
  const key = STEP[event.action];
  const moved = event.to ? stateWord(words, event.to) : event.goal_to ? goalWord(words, event.goal_to) : '';
  let did = key ? fill(words[key], { state: moved }) : event.action;
  if (event.action === 'created' && event.ticket.startsWith('G-')) did = words.didGoalCreated;
  const together = event.note?.match(/^with (T-\d+)$/);
  const written = WRITTEN.includes(event.action) && event.actor !== 'app' && !together ? event.note : undefined;
  // A picture's line carries its path, which the person does not need.
  const quiet = written || event.action === 'comment_view' || event.action === 'round_picture';
  const short = together ? fill(words.withTicket, { id: together[1] ?? '' }) : quiet ? undefined : event.note;
  return (
    <li className={first ? '' : 'mt-1'}>
      <div className="flex min-w-0 items-center gap-2.5 py-1 text-sm text-muted-foreground">
        <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-fill [&_svg]:size-3.5">{STEP_ICON[event.action] ?? <CircleDot />}</span>
        <span className="min-w-0 truncate">
          <span className="font-medium text-foreground">{who(words, event)}</span> {did}
        </span>
        <span className="shrink-0 text-xs">{`· ${moment(event.at, language)}`}</span>
      </div>
      {short && <p className="pb-1 pl-7.5 text-xs break-words whitespace-pre-wrap text-muted-foreground">{short}</p>}
      {(written || (event.attachments && event.attachments.length > 0)) && <Card event={event} words={words} language={language} text={written} />}
    </li>
  );
}

/** A ticket's or a goal's record, oldest first: steps as lines, comments as cards. */
export function Feed({ record, words, language }: { record: TicketEvent[]; words: Words; language: string }) {
  return (
    <ol className="flex flex-col">
      {record.map((event, at) =>
        event.action === 'comment' ? (
          <li key={at}>
            <Card event={event} words={words} language={language} text={event.note} />
          </li>
        ) : (
          <Step key={at} event={event} words={words} language={language} first={at === 0} />
        ),
      )}
    </ol>
  );
}

/** A question that wants a reason: required (void) or optional (moving back); the reason goes with the step. */
export function Reason({ title, placeholder, confirm, cancel, required, onGive, onClose }: { title: string; placeholder: string; confirm: string; cancel: string; required?: boolean; onGive: (reason: string) => void; onClose: () => void }) {
  const [reason, setReason] = useState('');
  return (
    <Dialog open onOpenChange={open => !open && onClose()}>
      <DialogContent showCloseButton={false} size="sm">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <Textarea autoFocus rows={3} aria-label={placeholder} placeholder={placeholder} maxLength={MAX_REASON} value={reason} onChange={event => setReason(event.target.value)} />
        </DialogBody>
        <DialogFooter>
          <DialogCancel>{cancel}</DialogCancel>
          <DialogAction
            disabled={required && !reason.trim()}
            onConfirm={() => {
              onGive(reason.trim());
              onClose();
            }}
          >
            {confirm}
          </DialogAction>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** A yes before a step: what it does, what it means (optional), the step's word, and Cancel; `other` is a second answer. */
export function Confirm({ title, body, yes, cancel, destructive, other, onYes, onOther, onClose }: { title: string; body?: string; yes: string; cancel: string; destructive?: boolean; other?: string; onYes: () => void; onOther?: () => void; onClose: () => void }) {
  return (
    <Dialog open intent={destructive ? 'destructive' : 'default'} onOpenChange={open => !open && onClose()}>
      <DialogContent showCloseButton={false} size="sm">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {body && <DialogDescription>{body}</DialogDescription>}
        </DialogHeader>
        <DialogFooter>
          <DialogCancel>{cancel}</DialogCancel>
          {other && onOther && (
            <Button
              size="md"
              onClick={() => {
                onOther();
                onClose();
              }}
            >
              {other}
            </Button>
          )}
          <DialogAction
            onConfirm={() => {
              onYes();
              onClose();
            }}
          >
            {yes}
          </DialogAction>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
