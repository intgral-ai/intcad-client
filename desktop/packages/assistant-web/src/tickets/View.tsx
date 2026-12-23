// The tickets view: the project's list, a ticket's page or a goal's page (in the side panel, or
// large over the window), and the form a person makes a ticket with. The host says what is open
// (`selected`, `goal`) and whether it is large (`expanded`), and checks every step against the
// ticket's state and the revision the person saw.
import { FileText, Paperclip, Plus } from 'lucide-react';
import { useLayoutEffect, useRef, useState } from 'react';
import type { TicketsState } from '../host';
import { ask, hear, pictureUrl } from '../host';
import { Board } from './Board';
import { GoalView } from './GoalView';
import { StateMark } from './icons';
import { full, lines, MAX_TEXT, MAX_TITLE, refusalText } from './shared';
import type { Full } from './shared';
import { TicketView } from './TicketView';
import { retireSessionToasts } from './steps';
import { AccountEntry, LegacyErrorNotice, WorkItemsOwned, WorkItemsCanWrite, WorkItemsSelfActor } from './ErrorNotice';
import { WorkItemsUnavailable, WorkItemsView } from './WorkItemsView';
import { WorkItemsDecisionView } from './WorkItemsDecisionView';
import { WorkItemsNotices } from './WorkItemsNotice';
import { ReadOnlyNotice } from './ReadOnlyNotice';
import { Button } from '@/ds/components/Button';
import { Dialog, DialogAction, DialogBody, DialogCancel, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/ds/components/Dialog';
import { Field, FieldLabel } from '@/ds/components/Field';
import { Input } from '@/ds/components/Input';
import { Textarea } from '@/ds/components/Textarea';
import { Toaster, toast } from '@/ds/components/Toaster';

/** A new ticket, a person's own: title, description, requirement lines, the parts (the model's selection to start with) and files. */
function NewTicket({ state, parent, tickets, onClose }: { state: TicketsState; parent: string | null; tickets: Full[]; onClose: () => void }) {
  const words = state.strings;
  const [title, setTitle] = useState('');
  const [text, setText] = useState('');
  const [typed, setTyped] = useState('');
  const [parts, setParts] = useState(state.selection ?? []);
  // A refusal keeps the form open with what was typed, and says why.
  const [refused, setRefused] = useState(false);
  const requirements = lines(typed);
  const ready = title.trim().length > 0 && requirements !== null;
  const files = state.adding ?? [];
  const above = parent ? tickets.find(ticket => ticket.id === parent) : undefined;
  const create = () => {
    if (!ready) return;
    setRefused(false);
    ask({ type: 'ticket_create', title: title.trim(), text: text.trim(), requirements, parts, attachments: files.map(file => file.path), parent }, ok => (ok ? onClose() : setRefused(true)));
  };
  return (
    <Dialog open onOpenChange={open => !open && onClose()}>
      <DialogContent showCloseButton={false} size="lg">
        <DialogHeader>
          <DialogTitle>{words.newTicket}</DialogTitle>
          {above && (
            <DialogDescription className="flex min-w-0 items-center gap-1.5">
              <span className="shrink-0">{words.parent}</span>
              <StateMark state={above.state} />
              <span className="shrink-0 font-medium">{above.id}</span>
              <span className="truncate">{above.title}</span>
            </DialogDescription>
          )}
        </DialogHeader>
        <DialogBody className="flex flex-col gap-3">
          {refused && state.error && (
            <LegacyErrorNotice text={refusalText(state)} words={words} context={state.workItemsContext ?? undefined} />
          )}
          <Field className="gap-1">
            <FieldLabel>{words.fieldTitle}</FieldLabel>
            <Input autoFocus maxLength={MAX_TITLE} value={title} onChange={event => setTitle(event.target.value)} />
          </Field>
          <Field className="gap-1">
            <FieldLabel>{words.fieldText}</FieldLabel>
            <Textarea rows={3} maxLength={MAX_TEXT} value={text} onChange={event => setText(event.target.value)} />
          </Field>
          <Field className="gap-1">
            <FieldLabel>{words.fieldLines}</FieldLabel>
            <Textarea rows={3} value={typed} onChange={event => setTyped(event.target.value)} />
          </Field>
          <Field className="gap-1">
            <FieldLabel>{words.part}</FieldLabel>
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              {parts.map(part => (
                <span key={`${part.kind}:${part.id}`} className="inline-flex h-6 max-w-full items-center rounded-full border border-border px-2 text-xs">
                  <span className="truncate">{part.id}</span>
                </span>
              ))}
              <Button size="sm" variant="ghost" icon={<Plus />} disabled={!state.selection?.length} tooltip={state.selection?.length ? undefined : words.selectFirst} onClick={() => setParts(state.selection ?? [])}>
                {words.useSelection}
              </Button>
            </div>
          </Field>
          <Field className="gap-1">
            <FieldLabel>{words.files}</FieldLabel>
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              {files.map(file => (
                <span key={file.path} className="inline-flex h-7 max-w-full min-w-0 items-center gap-1.5 rounded-md border border-border pr-2 pl-1 text-xs">
                  {file.picture ? <img src={pictureUrl(file.picture)} alt="" className="size-5 rounded-sm object-cover" draggable={false} /> : <FileText className="size-4 text-muted-foreground" aria-hidden />}
                  <span className="truncate">{file.name}</span>
                </span>
              ))}
              <Button size="sm" variant="ghost" icon={<Paperclip />} onClick={() => ask({ type: 'ticket_attach', id: null })}>
                {words.linkFile}
              </Button>
            </div>
          </Field>
        </DialogBody>
        <DialogFooter>
          <DialogCancel>{words.cancel}</DialogCancel>
          <DialogAction disabled={!ready} onConfirm={create}>
            {words.create}
          </DialogAction>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function Tickets({ state }: { state: TicketsState }) {
  // Record the host's answer sequence before child effects can send requests.
  useLayoutEffect(() => hear(state), [state]);
  // An offer made in a previous session must not survive into the next one: its action is bound
  // to the session that made it. Plain notifications (a dropped edit) carry no action and stay.
  const activation = useRef(state.ticketActivation);
  useLayoutEffect(() => {
    if (activation.current === state.ticketActivation) return;
    activation.current = state.ticketActivation;
    retireSessionToasts();
  }, [state.ticketActivation]);
  const decision = state.workItemsDecision;
  return <div className="flex h-dvh flex-col">
    {!decision && state.workItemsOwnerReason && <p role="status" className="shrink-0 border-b border-border bg-card px-4 py-2 text-sm">
      {state.workItemsOwnerReason}
    </p>}
    <div className={decision ? 'hidden' : 'min-h-0 flex-1 [&>*]:h-full'}><TicketsContent state={state} /></div>
    {decision && state.workItems && <div className="min-h-0 flex-1">
      <WorkItemsDecisionView key={decision.id} context={state.workItems.context} decision={decision} words={state.strings}
        refreshing={state.workItemsInbox?.refreshing} />
    </div>}
    {/* One notification boundary for every Tickets surface: list, detail, history, comparison and
        the no-project state. A dropped queued edit can be explained wherever the person lands. */}
    <Toaster theme={state.dark ? 'dark' : 'light'} position="bottom-center" />
  </div>;
}

function TicketsContent({ state }: { state: TicketsState }) {
  if (state.workItems) return <AccountEntry.Provider value={state.workItemsAccountEntry !== false}>
    <WorkItemsCanWrite.Provider value={state.workItemsCanComment === true}>
    <WorkItemsOwned.Provider value={state.workItemsOwned === true}>
    <WorkItemsSelfActor.Provider value={state.workItemsSelfActor ?? null}>
    <WorkItemsView key={state.workItems.context} view={state.workItems} words={state.strings} canComment={state.workItemsCanComment === true}
      inbox={state.workItemsInbox} canReturnToMain={state.workItemsCanReturnToMain === true}
      mainDeliveryTarget={state.workItemsMainDeliveryTarget}
      designs={state.workItemsDelegationDesigns} requirementWrite={state.workItemsRequirementWrite}
      handoffNotice={state.workItemsHandoffNotice} handoffAction={state.workItemsHandoffAction} handoffAttempt={state.workItemsHandoffAttempt}
      pendingDefinition={state.workItemsDelegatedDefinitionPending}
      activation={state.ticketActivation}
      readOnly={state.ticketPanelReadOnly === true} readOnlyNotice={<ReadOnlyNotice state={state} />}
      writeRefusals={state.ticketWriteRefusals}
      setupError={state.workItemsSetupError}
      historyBusy={state.workItemsHistoryBusy === true} answers={state.answered}
      goalPage={state.workItemsGoalPage} goalBusy={state.workItemsGoalBusy === true}
      goalReply={state.workItemsGoal} goalUncertain={state.workItemsGoalUncertain}
      contributionPage={state.workItemsContributionPage}
      contributionPlan={state.workItemsContributionPlan} contribution={state.workItemsContribution}
      contributionOpenError={state.workItemsContributionOpenError}
      deliveryReply={state.workItemsDeliveryChange} deliveryHold={state.workItemsDeliveryHold}
      snapshotReply={state.workItemsSnapshot} snapshotRefusals={state.workItemsSnapshotRefusals}
      snapshotRefusalOverflow={state.workItemsSnapshotRefusalOverflow === true} snapshotBusy={state.workItemsSnapshotBusy === true}
      record={state.workItemsRecord} unrecorded={state.workItemsUnrecorded}
      notice={state.workItemsNotice} additionalNotices={state.workItemsAdditionalNotices}
      recordedNotice={state.workItemsRecordedNotice} language={state.language}
      thirdEditor={state.workItemsThirdEditor} thirdBusy={state.workItemsThirdBusy} thirdRetained={state.workItemsThirdRetained} />
    </WorkItemsSelfActor.Provider>
    </WorkItemsOwned.Provider>
    </WorkItemsCanWrite.Provider>
  </AccountEntry.Provider>;
  // The legacy board remains for records it alone can show; otherwise the Work
  // Items surface keeps its own words even before a project or snapshot exists.
  const legacy = state.tickets.length > 0 || (state.goals?.length ?? 0) > 0;
  return <AccountEntry.Provider value={state.workItemsAccountEntry !== false}>
    <WorkItemsOwned.Provider value={state.workItemsOwned === true}>
    <WorkItemsCanWrite.Provider value={!state.ticketPanelReadOnly}>
    <WorkItemsSelfActor.Provider value={state.workItemsSelfActor ?? null}>
      {legacy ? <>
        <LegacyTickets key={state.workItemsContext} state={state} />
      </> : <WorkItemsUnavailable state={state} />}
    </WorkItemsSelfActor.Provider>
    </WorkItemsCanWrite.Provider>
    </WorkItemsOwned.Provider>
  </AccountEntry.Provider>;
}

function LegacyTickets({ state }: { state: TicketsState }) {
  // `undefined`: no form; `null`: a new top ticket; an id: a new sub-ticket of that ticket.
  const [creating, setCreating] = useState<string | null | undefined>(undefined);
  useLayoutEffect(() => {
    // A toast from the previous account can contain a Restore action.
    if (state.ticketPanelReadOnly) toast.dismiss();
  }, [state.ticketPanelReadOnly]);
  const tickets = state.tickets.map(full);
  const ticket = state.selected ? tickets.find(candidate => candidate.id === state.selected) : undefined;
  const goal = !ticket && state.goal ? state.goals?.find(candidate => candidate.id === state.goal) : undefined;
  const large = Boolean((ticket || goal) && state.expanded);
  return (
    // Large, the page lies over the app's own window, which the dimmed surround lets through.
    <div className={`flex h-dvh flex-col overflow-hidden text-foreground ${large ? '' : 'bg-background'}`}>
      {!large && <ReadOnlyNotice state={state} />}
      {state.workItemsNotice && <div className="shrink-0 px-4 pt-3">
        <WorkItemsNotices notice={state.workItemsNotice} additional={state.workItemsAdditionalNotices}
          recorded={state.workItemsRecordedNotice} words={state.strings}
          context={state.workItemsContext ?? ''} language={state.language} />
      </div>}
      {state.workItemsSetup && (
        <div role="status" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-2">
          <p className="min-w-0 flex-1 text-xs text-muted-foreground">{state.strings.workItemsSetupHint}</p>
          <Button size="sm" disabled={state.workItemsOwned || state.ticketPanelReadOnly} onClick={() => ask({ type: 'ticket_work_items_setup' })}>
            {state.strings.workItemsSetupAction}
          </Button>
        </div>
      )}
      {state.workItemsThirdRetained && <p role="status" className="shrink-0 break-all border-b border-border bg-card px-3 py-2 text-xs">
        {state.strings.workItemsThirdRetained} <code>{state.workItemsThirdRetained}</code>
      </p>}
      <div className="min-h-0 flex-1 overflow-hidden">
        {ticket ? (
          <TicketView state={state} ticket={ticket} tickets={tickets} large={large} onAddSub={() => setCreating(ticket.id)} />
        ) : goal ? (
          <GoalView state={state} goal={goal} tickets={tickets} large={large} />
        ) : (
          <Board state={state} tickets={tickets} onNew={() => setCreating(null)} />
        )}
      </div>
      {!state.ticketPanelReadOnly && creating !== undefined && <NewTicket state={state} parent={creating} tickets={tickets} onClose={() => setCreating(undefined)} />}
    </div>
  );
}
