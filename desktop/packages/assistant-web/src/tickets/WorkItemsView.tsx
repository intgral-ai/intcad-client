import { ChevronLeft, ChevronRight, Plus, RefreshCw, Ticket } from 'lucide-react';
import { useCallback, useContext, useEffect, useRef, useState } from 'react';
import { ask, post, ticketWriteRefusal } from '../host';
import type { TicketsState, WorkItemDefinitionReceipt, WorkItemsComparisonOpen, WorkItemsContributionPlanReply, WorkItemsContributionReply, WorkItemsRecord, WorkItemsSnapshot, WorkItemsThirdEditor, WorkItemsUnrecorded, WorkItemsWriteNotice } from '../host';
import { Badge } from '@/ds/components/Badge';
import { Button } from '@/ds/components/Button';
import { Notice } from '@/ds/components/Notice';
import { Textarea } from '@/ds/components/Textarea';
import { destinationChoices, destinationName, fill, workItemRequestId } from './shared';
import { WorkItemsComparisonView } from './WorkItemsComparisonView';
import { WorkItemsHistoryView } from './WorkItemsHistoryView';
import type { DeliveryOpening } from './WorkItemsHistoryView';
import { WorkItemsGoalView } from './WorkItemsGoalView';
import { WorkItemsAcceptance } from './WorkItemsAcceptance';
import { WorkItemsReview } from './WorkItemsReview';
import type { AcceptanceRequest } from './WorkItemsAcceptance';
import { WorkItemsNotices } from './WorkItemsNotice';
import { GoalHandoffForm, WorkItemDefinitionForm } from './WorkItemDefinitionForm';
import type { DefinitionEditor } from './WorkItemDefinitionForm';
import { StandaloneRequirementForm, WorkItemRequirementForm } from './WorkItemRequirementForm';
import type { RequirementEditor } from './WorkItemRequirementForm';
import { ErrorNotice, TechnicalDetails, WorkItemsCanWrite, WorkItemsOwned, useActorName } from './ErrorNotice';
import type { WorkItemsError } from '../host';
import { CheckoutNote, Filled } from './parts';
import { GitIdentity } from './GitIdentity';
import { ReadOnlyNotice } from './ReadOnlyNotice';
import { DefinitionNotice } from './WorkItemDefinitionMessages';
import { GoalHome, WorkItemsGoalFlow, goalNextStep, goalRequest } from './WorkItemsGoalFlow';
import { WorkItemsRequestCard, WorkItemsRequestCards } from './WorkItemsRequestCard';
import type { WorkItemsGoalProgress, WorkItemsInbox } from '../host';
import './tickets.css';

/** The localized "by {author}" line with only the person's name isolated in a `<bdi>`. */
function authorLine(template: string, author: string) {
  const at = template.indexOf('{author}');
  if (at < 0) return template;
  return <>{template.slice(0, at)}<bdi>{author}</bdi>{template.slice(at + '{author}'.length)}</>;
}

/**
 * A setup failure that may have written. Setup has no saved-change journal, so Recover is a
 * route the host refuses; signed in, the failure's read is the setup check. That check follows
 * the adjacent setup button's hold (another write, or read-only) and stays out of the way when
 * that button is already on screen, so one setup action is offered, never two.
 */
function SetupFailure({ error, words, context, disabled, covered }: {
  error: WorkItemsError; words: TicketsState['strings']; context?: string; disabled: boolean; covered: boolean;
}) {
  const canWrite = useContext(WorkItemsCanWrite);
  const setupCheck = canWrite && !covered;
  const shown = canWrite && error.action === 'recover'
    ? { ...error, action: setupCheck ? 'retry_read' as const : 'none' as const, next: '' }
    : error;
  return <ErrorNotice error={shown} words={words} context={context}
    retry={setupCheck ? { label: words.workItemsSetupAction, run: () => ask({ type: 'ticket_work_items_setup' }), disabled } : undefined} />;
}

/** The Work Items surface with no project, or with nothing readable as Work Items. */
export function WorkItemsUnavailable({ state }: { state: TicketsState }) {
  const words = state.strings;
  return (
    <div className="tickets-surface flex h-dvh min-w-0 flex-col overflow-hidden bg-background text-foreground">
      <header className="tickets-header">
        <div className="tickets-heading">
          <Ticket aria-hidden />
          <h1>{words.workItemsTitle}</h1>
        </div>
        <Button size="sm" variant="default" icon={<Plus />} disabled>{words.workItemsNew}</Button>
      </header>
      <ReadOnlyNotice state={state} />
      {state.workItemsSetupError && (
        <div className="shrink-0 border-b border-border bg-card px-3 py-2 text-destructive-foreground">
          <SetupFailure error={state.workItemsSetupError} words={words} context={state.workItemsContext ?? undefined}
            disabled={!!(state.workItemsOwned || state.ticketPanelReadOnly)} covered={!!state.workItemsSetup} />
        </div>
      )}
      {state.workItemsNotice && <div className="shrink-0 px-4 pt-3">
        <WorkItemsNotices notice={state.workItemsNotice} additional={state.workItemsAdditionalNotices}
          recorded={state.workItemsRecordedNotice} words={words} context={state.workItemsContext ?? ''} language={state.language} />
      </div>}
      {state.workItemsSetup && (
        <div role="status" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-2">
          <p className="min-w-0 flex-1 text-xs text-muted-foreground">{words.workItemsSetupHint}</p>
          <Button size="sm" disabled={state.workItemsOwned || state.ticketPanelReadOnly} onClick={() => ask({ type: 'ticket_work_items_setup' })}>
            {words.workItemsSetupAction}
          </Button>
        </div>
      )}
      {state.workItemsThirdRetained && <p role="status" className="shrink-0 break-all border-b border-border bg-card px-3 py-2 text-xs">
        {words.workItemsThirdRetained} <code>{state.workItemsThirdRetained}</code>
      </p>}
      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4">
        <p className="text-sm text-muted-foreground">{state.project ? words.workItemsEmpty : words.workItemsNoProject}</p>
        {!state.project && !state.ticketPanelReadOnly && <Button size="sm" variant="primary" className="mt-3"
          onClick={() => ask({ type: 'ticket_work_items_create_project' })}>{words.workItemsCreateProjectForDesign}</Button>}
      </div>
    </div>
  );
}

export function WorkItemsView({ view, words, canComment, readOnly, readOnlyNotice, setupError, historyBusy: scanBusy, answers, thirdEditor, thirdBusy, thirdRetained,
  goalPage, goalBusy, goalReply, goalUncertain, deliveryReply, deliveryHold, snapshotReply, snapshotRefusals, snapshotRefusalOverflow, snapshotBusy,
  contributionPage, contributionPlan, contribution, contributionOpenError, record, unrecorded,
  notice, additionalNotices, recordedNotice, language, writeRefusals, activation, inbox, canReturnToMain,
  designs = [], requirementWrite, handoffNotice, handoffAction, handoffAttempt, pendingDefinition, mainDeliveryTarget }: {
  inbox?: WorkItemsInbox;
  canReturnToMain?: boolean;
  mainDeliveryTarget?: string | null;
  designs?: TicketsState['workItemsDelegationDesigns'];
  requirementWrite?: TicketsState['workItemsRequirementWrite'];
  handoffNotice?: TicketsState['workItemsHandoffNotice'];
  handoffAction?: TicketsState['workItemsHandoffAction'];
  handoffAttempt?: TicketsState['workItemsHandoffAttempt'];
  pendingDefinition?: TicketsState['workItemsDelegatedDefinitionPending'];
  view: WorkItemsSnapshot; words: TicketsState['strings']; canComment: boolean; setupError?: WorkItemsError | null;
  readOnly: boolean; readOnlyNotice?: React.ReactNode;
  writeRefusals?: TicketsState['ticketWriteRefusals'];
  activation?: string;
  historyBusy: boolean;
  answers: TicketsState['answered'];
  thirdEditor?: WorkItemsThirdEditor | null; thirdBusy?: boolean; thirdRetained?: string | null;
  goalPage: TicketsState['workItemsGoalPage']; goalBusy: boolean;
  goalReply: TicketsState['workItemsGoal']; goalUncertain: TicketsState['workItemsGoalUncertain'];
  contributionPage?: TicketsState['workItemsContributionPage'];
  contributionPlan?: WorkItemsContributionPlanReply | null;
  contribution?: WorkItemsContributionReply | null;
  contributionOpenError?: WorkItemsError | null;
  deliveryReply: TicketsState['workItemsDeliveryChange']; deliveryHold: TicketsState['workItemsDeliveryHold'];
  snapshotReply: TicketsState['workItemsSnapshot']; snapshotRefusals: TicketsState['workItemsSnapshotRefusals'];
  snapshotRefusalOverflow: boolean; snapshotBusy: boolean;
  record?: WorkItemsRecord | null; unrecorded?: WorkItemsUnrecorded | null;
  notice?: WorkItemsWriteNotice | null; additionalNotices?: WorkItemsWriteNotice[];
  recordedNotice?: WorkItemsWriteNotice | null; language: string;
}) {
  const historyBusy = scanBusy || snapshotBusy;
  const owned = useContext(WorkItemsOwned);
  const { context, detail, items } = view;
  const byId = new Map(items.map(row => [row.id, row]));
  // Opening can be refused when the view it was named in is no longer current: say so
  // on the page instead of leaving the press with no visible effect.
  const [openNotice, setOpenNotice] = useState<string | null>(null);
  const open = (id: string) => {
    setOpenNotice(null);
    ask({ type: 'ticket_work_items_open', context, id }, ok => setOpenNotice(ok ? null : words.workItemsOpenStale));
  };
  const heading = useRef<HTMLHeadingElement>(null);
  const focusDetail = useCallback(() => heading.current?.focus(), []);
  const previous = useRef<string | null>(null);
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const compareButtons = useRef(new Map<string, HTMLButtonElement>());
  const returnToComparison = useRef<string | null>(null);
  const returnToDelivery = useRef(false);
  const deliveryButton = useRef<HTMLButtonElement>(null);
  const [deliveryRef, setDeliveryRef] = useState('');
  const [inspectOpen, setInspectOpen] = useState(false);
  useEffect(() => {
    if (!unrecorded?.inspect?.length) setInspectOpen(false);
  }, [unrecorded?.inspect]);
  const recordText = (() => {
    if (!record) return null;
    switch (record.status) {
      case 'recording': return words.workItemsRecordRecording;
      case 'recorded': return record.versionSummary ? null : words.workItemsRecordRecorded;
      case 'noChange': return words.workItemsRecordNoChange;
      case 'checkSettled': return words.workItemsRecordCheckSettled;
      case 'superseded': return record.path == null ? words.workItemsRecordSupersededSaveAgain : words.workItemsRecordSuperseded;
      case 'notRecorded': case 'unverified': case 'recordedIncomplete': return null;
    }
  })();
  const recordFailure = record?.status === 'notRecorded' || record?.status === 'unverified' ? record.reason : null;
  const recordNotice = record?.status === 'recorded' || record?.status === 'recordedIncomplete'
    ? record.warning : recordFailure;
  const recordHasAction = recordNotice?.action === 'retry' || recordNotice?.action === 'identity'
    || recordNotice?.action === 'recover' || recordNotice?.action === 'record_now';
  const recordBusy = recordFailure?.situation === 'busy';
  const sameRecordFailure = (error?: WorkItemsError | null) =>
    !!error && !!recordFailure && error.situation === recordFailure.situation
    && error.refusal === recordFailure.refusal;
  // The open copy, not the page's selection: it stays the same while history or
  // a comparison is open. Text and a labelled region, never color alone.
  const recoveryRunning = unrecorded?.recoveryRunning === true;
  const banner = !!unrecorded && (unrecorded.paths.length > 0 || unrecorded.manual.length > 0
    || (unrecorded.recoveryArchives?.length ?? 0) > 0 || !!unrecorded.keptArchive
    || !!unrecorded.error || !!unrecorded.lock || !!unrecorded.recovered || !!unrecorded.recoveryWait?.waiting
    || recoveryRunning);
  // A failed read derives none of the unrecorded states: only saved changes get that heading.
  const unrecordedHeading = !!unrecorded && (unrecorded.paths.length > 0 || unrecorded.manual.length > 0);
  const recordNow = () => post({ type: 'ticket_work_items_record_now', context });
  const recoverLock = () => post({ type: 'ticket_work_items_lock_recover', context });
  const recoverAnyway = () => post({ type: 'ticket_work_items_recovery_force', context });
  const projectRoot = view.checkout?.root;
  const restoreArchive = (action: string) => post({ type: 'ticket_work_items_recovery_restore', context, action, root: projectRoot });
  const keepArchive = (action: string) => post({ type: 'ticket_work_items_recovery_keep', context, action, root: projectRoot });
  const [discardPending, setDiscardPending] = useState<string | null>(null);
  const discardArchive = (action: string) => {
    setDiscardPending(action);
    post({ type: 'ticket_work_items_recovery_discard', context, action, root: projectRoot });
  };
  const confirmDiscard = (action: string) => {
    setDiscardPending(null);
    post({ type: 'ticket_work_items_recovery_discard', context, action, confirm: true, root: projectRoot });
  };
  const replaceArchive = (action: string, pins: Record<string, string | null>) =>
    post({ type: 'ticket_work_items_recovery_restore', context, action, confirm: true, currentSha256: pins, root: projectRoot });
  const inspect = () => {
    if (inspectOpen) setInspectOpen(false);
    else {
      setInspectOpen(true);
      post({ type: 'ticket_work_items_record_inspect', context });
    }
  };
  const deliveryTarget = detail?.deliveryTargets?.find(branch => branch.reference === deliveryRef);
  const detailId = detail?.id ?? null;
  const flowGoal = inbox?.goals.find(goal => goal.goal === detailId);
  const flowRequest = inbox && flowGoal ? goalRequest(inbox, flowGoal) : undefined;
  const editingGoal = inbox?.goals.find(goal => goal.editingHere);
  const goalReadOnly = flowGoal?.legacy || flowGoal?.readOnly || (!!inbox && detail?.definition?.kind === 'goal' && !flowGoal);
  const [activeGoal, setActiveGoal] = useState<{ page: string; item: string } | null>(null);
  const [acceptanceRequest, setAcceptanceRequest] = useState<AcceptanceRequest>();
  const acceptance = acceptanceRequest?.page === goalPage && acceptanceRequest?.context === context
    && acceptanceRequest.item === detailId && canComment ? acceptanceRequest : undefined;
  const acceptanceButton = useRef<HTMLButtonElement>(null);
  const returnFromAcceptance = useRef(false);
  useEffect(() => {
    if (!acceptance && returnFromAcceptance.current) {
      acceptanceButton.current?.focus();
      returnFromAcceptance.current = false;
    }
  }, [acceptance]);
  const inGoal = activeGoal !== null && activeGoal.page === goalPage && (!detail || detail.id === activeGoal.item);
  // A Refresh may remove the selected goal or make it ambiguous. Keep the
  // old review mounted but without a current pin. A view/selection change
  // instead gets a new native page generation and discards the old review.
  const goalItem = inGoal ? activeGoal.item : detail?.definition?.kind === 'goal' && !detail.error ? detail.id : null;
  const setGoalOpen = useCallback((active: boolean) =>
    setActiveGoal(active && goalPage && goalItem ? { page: goalPage, item: goalItem } : null), [goalPage, goalItem]);
  const goalBlocks = inGoal || goalBusy || !!acceptance;
  const [historyItem, setHistoryItem] = useState<string | null>(null);
  const [deliveryOpening, setDeliveryOpening] = useState<DeliveryOpening>();
  const [noticeHistoryItem, setNoticeHistoryItem] = useState<string | null>(null);
  const historyButton = useRef<HTMLElement>(null);
  const returnFromHistory = useRef(false);
  const [comparisonPending, setComparisonPending] = useState(false);
  const openComparison = (action: WorkItemsComparisonOpen) => {
    if (editor || comparisonPending || goalBlocks) return;
    setComparisonPending(true);
    ask(action, () => setComparisonPending(false));
  };
  const [drafts, setDrafts] = useState<Map<string, string>>(() => new Map());
  const [submitted, setSubmitted] = useState<{ id: string; request: string; text: string } | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [editor, setEditor] = useState<DefinitionEditor | null>(null);
  // Keep the form mounted while the list is shown so the draft can still receive its reply.
  const [definitionParked, setDefinitionParked] = useState(false);
  const [definitionLocked, setDefinitionLocked] = useState(false);
  const showingDefinition = editor !== null && !definitionParked;
  const [recorded, setRecorded] = useState<Extract<WorkItemDefinitionReceipt, { status: 'recorded' }> | null>(null);
  const newDefinition = useRef<HTMLElement>(null);
  const editDefinition = useRef<HTMLElement>(null);
  const resumeDefinition = useRef<HTMLElement>(null);
  const refreshButton = useRef<HTMLElement>(null);
  const returnFromDefinition = useRef<'create' | 'edit' | 'recorded' | null>(null);
  const canWrite = canComment && !view.definitionAdmissionError;
  const openAssistant = (goal: WorkItemsGoalProgress, autoOpen = false) => {
    if (!canWrite || owned || inbox?.generation == null || !goal.seen) return;
    // Only the auto-open that follows this page's own recording receipt names the attempt it
    // belongs to; a person's Open Assistant carries no attempt id, so a live hand-off refuses it.
    ask({ type: 'ticket_work_items_resume_goal', context, generation: inbox.generation, goal: goal.goal, seen: goal.seen,
      ...(autoOpen ? { autoOpen: true, attempt: handoffAttempt ?? undefined } : {}) });
  };
  const continueUndone = () => {
    if (!canWrite || owned || inbox?.generation == null || !flowGoal?.seen || flowGoal.outcome?.kind !== 'undone'
      || !flowGoal.session || !flowGoal.assistantAvailable) return;
    ask({ type: 'ticket_work_items_resume_goal', context, generation: inbox.generation, goal: flowGoal.goal,
      seen: flowGoal.seen, afterUndo: true });
  };
  const editedGoal = editor?.operation === 'edit' && editor.goal && inbox
    ? inbox.goals.find(goal => goal.goal === editor.item) ?? null : undefined;
  const goalEditorReadOnly = editedGoal === null || !!(editedGoal?.legacy || editedGoal?.readOnly);
  const createGoal = (goal?: WorkItemsGoalProgress) => {
    if (canWrite && !owned && !pendingDefinition && view.createBase && designs.length) {
      openDefinition({ operation: 'create', goalOnly: true, pin: view.createBase, title: goal?.title, description: goal?.description });
    }
  };
  const closeDefinition = useCallback((receipt?: Extract<WorkItemDefinitionReceipt, { status: 'recorded' }>) => {
    returnFromDefinition.current = receipt ? 'recorded' : editor?.operation ?? null;
    setRecorded(receipt ?? null);
    setDefinitionLocked(false);
    setDefinitionParked(false);
    setEditor(null);
  }, [editor]);
  useEffect(() => {
    if (definitionParked) resumeDefinition.current?.focus();
  }, [definitionParked]);
  const deniedComment = submitted && ticketWriteRefusal(writeRefusals, 'ticket_work_items_comment', context, submitted.request, words);
  const reply = submitted?.request === view.comment?.request ? view.comment : deniedComment
    ? { status: 'refused' as const, error: deniedComment, identity: false } : null;
  useEffect(() => {
    // The host can refuse at the page door after sign-out, before a comment receipt exists.
    if (readOnly && submitted && !reply) setSubmitted(null);
  }, [readOnly, submitted, reply]);
  const waiting = submitted !== null && !reply;
  const commentBlocksDefinition = waiting || refreshing || reply?.status === 'uncertain' || comparisonPending || goalBlocks;
  const openDefinition = (next: DefinitionEditor) => {
    if (editor || commentBlocksDefinition) return;
    // The editor can reread the snapshot and retire a terminal comment reply.
    // Settle that matching request now, without changing any comment draft.
    if (reply) setSubmitted(null);
    setRecorded(null);
    setDefinitionLocked(false);
    setEditor(next);
  };
  const tip = detail?.definition && detail.locations.find(location => location.reference === `refs/heads/task/${detail.id}`)?.tip;
  const goalPin = detail?.definition?.kind === 'goal' && !detail.error && detail.locations.find(location =>
    location.reference === `refs/heads/task/${detail.id}` && !location.error);
  const [contributionOpen, setContributionOpen] = useState(false);
  const [requirementOpen, setRequirementOpen] = useState(false);
  const [standaloneRequirement, setStandaloneRequirement] = useState<RequirementEditor | null>(null);
  const actorName = useActorName();
  const [manualPage, setManualPage] = useState<{ goal: string; kind: 'merge' | 'destination' | 'restore' | 'update' } | null>(null);
  const manualKind = manualPage?.goal === detailId ? manualPage.kind : undefined;
  const [mergeSource, setMergeSource] = useState('');
  const [manualRequirement, setManualRequirement] = useState<{ goal: string; item: string }>();
  const showingRequirement = standaloneRequirement && (
    standaloneRequirement.operation === 'edit' ? standaloneRequirement.item === detailId : standaloneRequirement.goal === detailId
  );
  const linkedGoal = standaloneRequirement?.operation === 'edit' && inbox?.words
    ? inbox.goals.find(goal => !goal.legacy && goal.requirements.some(row => row.item === standaloneRequirement.item)) : undefined;
  const linkedRequirement = linkedGoal?.requirements.find(row => row.item === detailId);
  const [contributionLabel, setContributionLabel] = useState('');
  const [contributionFolder, setContributionFolder] = useState('');
  const [contributionLabelEdited, setContributionLabelEdited] = useState(false);
  const [contributionFolderEdited, setContributionFolderEdited] = useState(false);
  const [contributionPlanRequest, setContributionPlanRequest] = useState<string | null>(null);
  const [contributionStartRequest, setContributionStartRequest] = useState<string | null>(null);
  const [contributionStartLabel, setContributionStartLabel] = useState('');
  const plan = contributionPlanRequest && contributionPlan?.request === contributionPlanRequest ? contributionPlan : null;
  const started = contributionStartRequest && contribution?.request === contributionStartRequest ? contribution : null;
  const contributionBusy = plan?.status === 'pending' || started?.status === 'pending';
  useEffect(() => {
    if (!plan || plan.status !== 'ready') return;
    if (!contributionLabelEdited) setContributionLabel(plan.plan.label);
    if (!contributionFolderEdited) setContributionFolder(plan.plan.directory);
  }, [plan, contributionLabelEdited, contributionFolderEdited]);
  useEffect(() => {
    if (started?.status === 'started') setContributionOpen(false);
  }, [started?.status]);
  useEffect(() => {
    setContributionOpen(false);
    setRequirementOpen(false);
    setContributionPlanRequest(null);
    setContributionStartRequest(null);
    setContributionLabel('');
    setContributionFolder('');
    setContributionLabelEdited(false);
    setContributionFolderEdited(false);
    setManualPage(null);
    setManualRequirement(undefined);
    setStandaloneRequirement(null);
  }, [detailId, context, goalPage]);
  const planContribution = (label: string, folder: string) => {
    if (!canComment || !detailId || !tip || !contributionPage || commentBlocksDefinition) return;
    const request = `contribution-plan-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setContributionPlanRequest(request);
    post({ type: 'ticket_work_items_contribution_plan', context, item: detailId, label, directory: folder,
      request, page: contributionPage });
  };
  const openContributionForm = () => {
    if (!canComment || !detail || !detailId || !tip || !contributionPage || commentBlocksDefinition) return;
    setContributionOpen(true);
    setContributionLabel('');
    setContributionFolder('');
    setContributionLabelEdited(false);
    setContributionFolderEdited(false);
    setContributionStartRequest(null);
    planContribution('', '');
  };
  const checkContributionFolder = () => {
    if (!contributionLabel.trim() || !contributionFolder.trim() || started?.status === 'pending') return;
    planContribution(contributionLabel, contributionFolder);
  };
  const createContribution = () => {
    if (!canComment || !detailId || !tip || !contributionPage || !plan || plan.status !== 'ready'
      || !contributionLabel.trim() || !contributionFolder.trim() || started?.status === 'pending') return;
    const request = `contribution-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setContributionStartLabel(contributionLabel.trim());
    setContributionStartRequest(request);
    post({ type: 'ticket_work_items_contribution_start', context, item: detailId, label: contributionLabel,
      directory: contributionFolder, tip, request, page: contributionPage });
  };
  const openContributionWindow = () => {
    if (!started || started.status !== 'started' || !contributionPage) return;
    post({ type: 'ticket_work_items_contribution_open', context, item: started.item, request: started.request, page: contributionPage });
  };
  const draft = detailId ? drafts.get(detailId) ?? '' : '';
  const updateDraft = (id: string, text: string) => setDrafts(current => new Map(current).set(id, text));
  useEffect(() => {
    const target = returnFromDefinition.current;
    if (editor || !target) return;
    const preferred = target === 'recorded' ? heading.current : target === 'create' ? newDefinition.current : editDefinition.current;
    (preferred && !preferred.matches(':disabled') ? preferred : refreshButton.current)?.focus();
    returnFromDefinition.current = null;
  }, [editor]);
  useEffect(() => {
    if (submitted && reply?.status === 'recorded') {
      setDrafts(current => current.get(submitted.id) === submitted.text
        ? new Map(current).set(submitted.id, '') : current);
    }
  }, [submitted, reply?.status]);
  useEffect(() => {
    if (refreshing && !view.comment) {
      setRefreshing(false);
      setSubmitted(null);
    }
  }, [refreshing, view.comment]);
  const refresh = () => {
    if (reply?.status === 'stale') setRefreshing(true);
    else if (reply?.status !== 'uncertain') setSubmitted(null);
    // A refresh revokes the pending plan; the page must stop waiting for its reply.
    setContributionPlanRequest(null);
    post({ type: 'ticket_work_items_refresh', context });
  };
  const submit = () => {
    if (!canComment || !detailId || !tip || waiting || refreshing || comparisonPending || goalBlocks
      || reply?.status === 'stale' || reply?.status === 'uncertain' || !draft.trim()) return;
    const request = `comment-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setSubmitted({ id: detailId, request, text: draft });
    post({ type: 'ticket_work_items_comment', context, id: detailId, tip, request, text: draft });
  };
  useEffect(() => {
    if (detailId) heading.current?.focus();
    else if (previous.current) rows.current.get(previous.current)?.focus();
    previous.current = detailId;
  }, [detailId]);
  // The notice's history route needs the item selected first. Once the host opens it, show the
  // same history screen the item's own delivery-history button opens.
  useEffect(() => {
    if (noticeHistoryItem && detailId === noticeHistoryItem) {
      setHistoryItem(noticeHistoryItem);
      setNoticeHistoryItem(null);
    }
  }, [detailId, noticeHistoryItem]);
  const openNoticeHistory = (item: string) => {
    if (detailId === item) setHistoryItem(item);
    else {
      setNoticeHistoryItem(item);
      post({ type: 'ticket_work_items_open', context, id: item });
    }
  };
  // The shared review worker may belong to this very history screen. Keep
  // history mounted during preparation, but still gate unrelated entry points.
  const inHistory = historyItem !== null && detailId === historyItem && !view.comparison && !editor
    && !waiting && !refreshing && reply?.status !== 'uncertain' && !comparisonPending && !inGoal;
  useEffect(() => {
    if (!inHistory && historyItem !== null) {
      setHistoryItem(null);
      setDeliveryOpening(undefined);
    }
    if (!inHistory && returnFromHistory.current) {
      const trigger = historyButton.current;
      const reachable = trigger && !trigger.matches(':disabled') && trigger.getClientRects().length > 0;
      (reachable ? trigger : heading.current)?.focus();
      returnFromHistory.current = false;
    }
  }, [historyItem, inHistory]);
  useEffect(() => {
    if (view.comparison) setManualPage(null);
    if (view.comparison?.formalDelivery) returnToDelivery.current = true;
    else if (view.comparison) returnToComparison.current = view.comparison.sourceRef;
    else if (returnToDelivery.current) {
      deliveryButton.current?.focus();
      returnToDelivery.current = false;
    }
    else if (returnToComparison.current) {
      compareButtons.current.get(returnToComparison.current)?.focus();
      returnToComparison.current = null;
    }
  }, [view.comparison?.id]);
  const accessNotices = <>
    {readOnlyNotice}
    {unrecorded?.waitingForWriter && <p role="status" className="shrink-0 border-b border-border px-3 py-2 text-sm">{words.workItemsRecoverySignInWait}</p>}
  </>;
  const manualDefinition = showingDefinition && inbox && editor?.operation === 'edit' && editor.goal;
  if (manualDefinition) return <div className="h-dvh min-h-0">
    <WorkItemDefinitionForm editor={editor} view={view} words={words} visible canWrite={canWrite && !owned && !goalEditorReadOnly}
      descriptionOnly writeRefusals={writeRefusals} onLocked={setDefinitionLocked} onClose={closeDefinition}
      readNotice={goalEditorReadOnly ? inbox.readNotice || words.workItemsInboxIncomplete : undefined} />
  </div>;
  if (flowGoal && showingRequirement && standaloneRequirement?.operation === 'create') return <div className="h-dvh min-h-0">
    <StandaloneRequirementForm manual editor={standaloneRequirement} context={context}
      designs={designs} receipt={requirementWrite} words={words} canWrite={canWrite && !owned && !goalBlocks && !goalReadOnly}
      onClose={() => setStandaloneRequirement(null)} />
  </div>;
  const editedRequirement = manualRequirement?.goal === flowGoal?.goal
    ? flowGoal?.requirements.find(row => row.item === manualRequirement?.item) : undefined;
  if (editedRequirement && flowGoal && inbox?.words) return <div className="h-dvh min-h-0">
    <WorkItemsRequestCard editOnly inbox={inbox} goal={flowGoal} context={context}
      row={{ goal: flowGoal.goal, item: editedRequirement.item, seen: editedRequirement.seen ?? undefined, kind: 'confirm',
        title: editedRequirement.title, description: editedRequirement.description,
        source: editedRequirement.source, constraint: editedRequirement.constraint,
        answerable: canWrite && !owned && !goalBlocks && !goalReadOnly }}
      review={{ title: words.workItemsRequirementEdit, back: words.workItemsManualBack }}
      onClose={() => setManualRequirement(undefined)} />
  </div>;
  const copyReady = canComment && !owned && !!tip && !contributionBusy && plan?.status === 'ready'
    && !!contributionLabel.trim() && !!contributionFolder.trim();
  const copyFields = <div className="space-y-2" data-work-items-contribution-form>
    <label htmlFor="work-item-contribution-label" className="block text-sm font-medium">{words.workItemsContributionLabel}</label>
    <input id="work-item-contribution-label" value={contributionLabel} maxLength={64} disabled={started?.status === 'pending'}
      aria-describedby="work-item-contribution-label-hint"
      onChange={event => { setContributionLabelEdited(true); setContributionLabel(event.target.value); }}
      className="w-full rounded border border-border bg-background px-2 py-1 text-sm" />
    <p id="work-item-contribution-label-hint" className="text-xs text-muted-foreground">{words.workItemsContributionLabelHint}</p>
    <label htmlFor="work-item-contribution-folder" className="block text-sm font-medium">{words.workItemsContributionFolder}</label>
    <input id="work-item-contribution-folder" value={contributionFolder} disabled={started?.status === 'pending'}
      aria-describedby="work-item-contribution-folder-hint"
      onChange={event => { setContributionFolderEdited(true); setContributionFolder(event.target.value); }}
      className="w-full rounded border border-border bg-background px-2 py-1 text-sm" />
    <p id="work-item-contribution-folder-hint" className="text-xs text-muted-foreground">{words.workItemsContributionFolderHint}</p>
    {(plan?.status === 'pending' || (contributionPlanRequest && !plan)) && <p role="status" className="text-sm">{words.workItemsContributionPlanning}</p>}
    {plan?.status === 'refused' && <ErrorNotice error={plan.error} words={words} context={context} />}
    {plan?.status === 'stale' && <p role="alert" className="text-sm">{words.workItemsContributionStale}</p>}
  </div>;
  const checkCopy = <Button type="button" size="sm" variant="ghost" data-work-items-contribution-check
    disabled={contributionBusy || !contributionLabel.trim() || !contributionFolder.trim()}
    onClick={checkContributionFolder}>{words.workItemsContributionCheck}</Button>;
  if (flowGoal && contributionOpen) return <div className="h-dvh min-h-0">
    <WorkItemsReview title={words.workItemsContributionHeading}
      primary={{ label: words.workItemsContributionCreate, run: createContribution, disabled: !copyReady || !!goalReadOnly }}
      back={{ label: words.workItemsManualBack, run: () => setContributionOpen(false), disabled: started?.status === 'pending' }}>
      {accessNotices}
      {copyFields}
      {checkCopy}
      {started?.status === 'refused' && <ErrorNotice error={started.error} words={words} context={context} />}
      {started?.status === 'refused' && started.identity && <GitIdentity context={context} words={words} />}
      {started?.status === 'stale' && <p role="alert">{words.workItemsContributionStale}</p>}
    </WorkItemsReview>
  </div>;
  if (acceptance) return <div className="h-dvh min-h-0">
    <WorkItemsAcceptance key={acceptance.request} opening={acceptance} pin={goalPin || undefined}
      targetTip={flowGoal?.target ? flowGoal.target.tip : inbox?.loaded ? null : undefined} native={goalReply} words={words}
      blocked={owned || goalBusy || refreshing || !!inbox?.refreshing || !!flowGoal?.unknown}
      assistantBound={!!flowGoal?.assistantAvailable && !!flowGoal.session}
      onContinue={flowGoal ? () => post({ type: 'ticket_work_items_continue_goal', context, goal: flowGoal.goal, conflict: true }) : undefined}
      onHandBack={flowGoal?.assistantAvailable && flowGoal.session ? () => openAssistant(flowGoal) : undefined}
      onDoItMyself={flowGoal?.target?.tip ? () => setManualPage({ goal: flowGoal.goal, kind: 'update' }) : undefined}
      onReopen={tip => {
        const request = { ...acceptance, tip, request: workItemRequestId() };
        setAcceptanceRequest(request);
        ask({ type: 'ticket_work_items_goal_accept_review', ...request }, ok => {
          if (!ok) {
            setAcceptanceRequest(undefined);
            setOpenNotice(words.workItemsOpenStale);
          }
        });
      }}
      onClose={() => {
        returnFromAcceptance.current = true;
        setAcceptanceRequest(undefined);
      }} />
  </div>;
  if (view.comparison && !editor) return <WorkItemsComparisonView activation={activation} accessNotices={accessNotices} view={view.comparison} checkout={view.checkout} context={context} words={words}
    canChoose={canComment && !owned && !(view.comparison.formalDelivery && detail?.definition?.kind === 'goal')}
    error={view.comparisonError} identity={view.comparisonIdentity}
    checkoutPending={view.checkoutPending} checkoutError={view.checkoutError}
    thirdEditor={thirdEditor} thirdBusy={thirdBusy} thirdRetained={thirdRetained} goalDesign={flowGoal?.designPath}
    goalReview={!!flowGoal} targetLabel={(() => {
      const target = detail?.deliveryTargets?.find(entry => entry.reference === view.comparison?.targetRef);
      return target?.destination ? destinationName(words, target.destination) : undefined;
    })()} />;
  if (inHistory) return <WorkItemsHistoryView accessNotices={accessNotices} view={view} item={historyItem} busy={scanBusy} words={words} answers={answers}
    manual={!!flowGoal && !deliveryOpening} restoreOnly={manualKind === 'restore'}
    opening={deliveryOpening} assistantAvailable={!!flowGoal?.assistantAvailable && !!flowGoal.session}
    onContinue={canWrite && flowGoal?.outcome?.kind === 'undone' ? continueUndone : undefined}
    page={goalPage} reviewBusy={goalBusy || owned} signedIn={canComment} nativeReply={deliveryReply} nativeHold={deliveryHold}
    snapshotReply={snapshotReply} snapshotRefusals={snapshotRefusals} snapshotRefusalOverflow={snapshotRefusalOverflow} snapshotBusy={snapshotBusy}
    onClose={() => {
      returnFromHistory.current = true;
      setHistoryItem(null);
      setManualPage(null);
      setDeliveryOpening(undefined);
      post({ type: 'ticket_work_items_history_close', context });
    }} />;
  if (manualKind === 'destination' && flowGoal && inbox && !goalReadOnly) return <div className="h-dvh min-h-0">
    <MissingDestination goal={flowGoal} inbox={inbox} context={context} words={words}
      blocked={!canWrite || owned || goalBlocks} onClose={() => setManualPage(null)} />
  </div>;
  if (manualKind === 'update' && flowGoal?.target?.tip && !goalReadOnly) {
    const { name, tip } = flowGoal.target;
    return <div className="h-dvh min-h-0">
      <WorkItemsReview title={words.workItemsManualUpdate}
        back={{ label: words.workItemsManualBack, run: () => setManualPage(null) }}
        primary={{ label: words.workItemsCompare, disabled: !canWrite || owned || goalBlocks || comparisonPending,
          run: () => tip && openComparison({ type: 'ticket_work_items_compare', context, source: `refs/heads/${name}`,
            tip, updateGoal: true }) }}>
        {words.workItemsAcceptDestinationChanged}
        {view.comparisonError && <ErrorNotice error={view.comparisonError} words={words} context={context} />}
      </WorkItemsReview>
    </div>;
  }
  if (manualKind === 'merge' && flowGoal && detail && !goalReadOnly) {
    const branches = detail.contributions ?? [];
    const branch = branches.find(branch => branch.reference === mergeSource);
    return <div className="h-dvh min-h-0">
      <WorkItemsReview title={words.workItemsManualMerge}
        back={{ label: words.workItemsManualBack, run: () => setManualPage(null) }}
        primary={{ label: words.workItemsCompare, disabled: !canComment || owned || commentBlocksDefinition
          || !!detail.contributionsPending || !branch,
          run: () => {
            if (!branch) return;
            openComparison({ type: 'ticket_work_items_compare', context, source: branch.reference, tip: branch.tip });
          } }}>
        {accessNotices}
        <label htmlFor="work-items-merge-copy">{words.workItemsManualMergeCopy}</label>
        <select id="work-items-merge-copy" value={branch?.reference ?? ''} onChange={event => setMergeSource(event.target.value)}
          className="mt-2 block w-full rounded border border-border bg-background px-2 py-1 text-sm">
          <option value="">—</option>
          {branches.map((copy, index) => <option key={copy.reference} value={copy.reference}>
            {fill(words.workItemsManualCopyNumber, { number: String(index + 1), name: copy.label || words.workItemsCopyEditing })}
          </option>)}
        </select>
        {branch && <TechnicalDetails text={`${branch.reference}\n${branch.tip}`} words={words} />}
        {detail.contributionsError && <ErrorNotice error={detail.contributionsError} words={words} context={context} />}
        {view.comparisonError && <ErrorNotice error={view.comparisonError} words={words} context={context} />}
      </WorkItemsReview>
    </div>;
  }
  const error = view.error;
  const links = detail?.definition?.links ?? [];
  const hasRequirement = links.some(link => link.rel === 'requires');
  const Manual = inbox ? 'details' : 'div';
  const manualRows = inbox ? items.filter(row => row.kind !== 'goal' && !inbox.goals.some(goal => goal.goal === row.id)) : items;
  const fetched = (row: { locations: { reference: string }[] }) => row.locations.length > 0
    && row.locations.every(location => location.reference.startsWith('refs/remotes/'));
  const otherGoals = inbox ? items.filter(row => row.kind === 'goal' && !inbox.goals.some(goal => goal.goal === row.id))
    .map(row => ({ id: row.id, title: row.title, fetched: fetched(row) })) : [];
  const stalled = !!inbox?.continuationStalled && flowGoal?.session != null;
  const next = flowGoal && goalNextStep(flowGoal, flowRequest, words, stalled, inbox?.assistantTurn);
  // A stopped handoff that still has a request keeps a way to finish it, after Cancel or a reopen.
  const pendingHandoff = pendingDefinition ?? null;
  const pendingRecorded = pendingHandoff && view.definitionReceipt?.status === 'partial'
    && view.definitionReceipt.request === pendingHandoff.request ? view.definitionReceipt.recorded : [];
  const resumeHandoff = () => {
    if (!pendingHandoff || !view.createBase || !canWrite || owned) return;
    openDefinition({ operation: 'create', goalOnly: true, pin: view.createBase,
      description: pendingHandoff.description, resume: pendingHandoff });
  };
  const acceptanceBlocked = goalBlocks || owned || waiting || refreshing || !!inbox?.refreshing || !!flowGoal?.unknown;
  const openAcceptance = () => {
    if (!goalPage || !goalPin || !flowGoal || !canComment || goalReadOnly || acceptanceBlocked) return;
    const request = { page: goalPage, context, item: flowGoal.goal, tip: goalPin.tip, request: workItemRequestId() };
    setAcceptanceRequest(request);
    setOpenNotice(null);
    ask({ type: 'ticket_work_items_goal_accept_review', ...request }, ok => {
      if (!ok) {
        setAcceptanceRequest(undefined);
        setOpenNotice(words.workItemsOpenStale);
      }
    });
  };
  const review = goalItem && goalPage && <WorkItemsGoalView
    key={`${goalPage}/${goalItem}`} page={goalPage} context={context} item={goalItem} pin={goalPin || undefined}
    words={words} signedIn={canComment && !goalReadOnly} busy={goalBusy}
    showEntry={!goalReadOnly && !inbox}
    blocked={owned || waiting || refreshing || !!inbox?.refreshing || !!flowGoal?.unknown || reply?.status === 'uncertain' || comparisonPending || historyBusy || !!thirdBusy}
    nativeReply={goalReply} nativeUncertain={goalUncertain} focusDetail={focusDetail} setActive={setGoalOpen} />;
  const goalAction = () => {
    if (!flowGoal || !next) return null;
    const delivery = flowGoal.outcome?.delivery;
    if (delivery && (flowGoal.outcome?.kind === 'delivered' || flowGoal.outcome?.kind === 'undone')) {
      const show = (operation: DeliveryOpening['operation']) => {
        setDeliveryOpening({ delivery, operation });
        setHistoryItem(flowGoal.goal);
      };
      return <div className="tickets-actions">
        <Button size="sm" variant="ghost" disabled={next.verifying || snapshotBusy || owned}
          onClick={() => show('snapshot')}>{words.workItemsDeliveryViewModel}</Button>
        {flowGoal.outcome.kind === 'delivered' && canComment && !goalReadOnly &&
          <Button size="sm" variant="ghost" disabled={next.verifying || goalBusy || owned}
            onClick={() => show('undo')}>{words.workItemsDeliveryUndoThis}</Button>}
        {flowGoal.outcome.kind === 'undone' && canWrite && flowGoal.session && flowGoal.assistantAvailable &&
          <Button size="sm" variant="primary" disabled={next.verifying || owned}
            onClick={continueUndone}>{words.workItemsDeliveryContinue}</Button>}
      </div>;
    }
    if (inbox?.humanControlsReady && inbox.words && ['confirm', 'choose', 'setTarget', 'carry'].includes(next.kind)) return null;
    const reviewEntry = (variant: 'primary' | 'ghost') => canComment && !goalReadOnly && goalPage && goalPin && <Button
      ref={variant === 'primary' ? acceptanceButton : undefined} size="sm" variant={variant}
      disabled={acceptanceBlocked} onClick={openAcceptance}>{words.workItemsAcceptReview}</Button>;
    const reviewBlocked = canComment && !goalReadOnly && goalPage && goalPin && acceptanceBlocked &&
      <p data-work-items-review-blocked className="text-xs text-muted-foreground">{words.workItemsAcceptReviewBlocked}</p>;
    switch (next.kind) {
      case 'review': return next.second?.kind === 'openAssistant' && canWrite ? <>
        <div className="tickets-actions">
          {reviewEntry('primary')}
          <Button size="sm" variant="ghost" disabled={owned || goalBlocks}
            onClick={() => openAssistant(flowGoal)}>{next.second.action}</Button>
        </div>
        {reviewBlocked}
      </> : <>{reviewEntry('primary')}{reviewBlocked}</>;
      case 'new': return canWrite && <Button size="sm" variant="primary" disabled={!view.createBase || owned || !designs.length}
        onClick={() => createGoal(flowGoal)}>{next.action}</Button>;
      case 'retry': return <Button size="sm" variant="primary" onClick={refresh}>{next.action}</Button>;
      case 'result': return <Button size="sm" variant="ghost" aria-disabled={next.verifying}
        onClick={() => { if (!next.verifying) setHistoryItem(flowGoal.goal); }}>{next.action}</Button>;
      case 'confirm':
      case 'choose': return flowRequest && <Button size="sm" variant="primary" onClick={() => open(flowRequest.item)}>{next.action}</Button>;
      case 'setTarget': return canWrite && inbox && flowRequest && <MissingDestination
        key={`${context}/${flowGoal.goal}`} goal={flowGoal} request={flowRequest} inbox={inbox} context={context}
        blocked={owned || goalBlocks} words={words} />;
      case 'openAssistant': return canWrite && <>
        <div className="tickets-actions">
          <Button size="sm" variant="primary" disabled={owned || goalBlocks}
            onClick={() => openAssistant(flowGoal)}>{next.action}</Button>
          {next.second && reviewEntry('ghost')}
        </div>
        {next.second && reviewBlocked}
      </>;
      // While the bound turn runs, the detail keeps the gate's review as the same secondary
      // action the card offers, so a gate-ready goal never loses its acceptance entry.
      case 'progress': return next.second ? <>
        <div className="tickets-actions">{reviewEntry('ghost')}</div>
        {reviewBlocked}
      </> : null;
      case 'continue': return canWrite && <Button size="sm" variant="primary" disabled={owned || goalBlocks}
        onClick={() => post({ type: 'ticket_work_items_continue_goal', context, goal: flowGoal.goal })}>{next.action}</Button>;
      default: return null;
    }
  };
  const eventWords: Record<string, string> = {
    comment: words.workItemsCommentRecorded,
    check: words.workItemsGoalActivityChecked,
    check_report: words.workItemsGoalActivityChecked,
    check_measurement: words.workItemsGoalActivityChecked,
    goal_closure: words.workItemsGoalRecordedClosure,
    decision: words.workItemsGoalActivityDecided,
    delivery: words.workItemsGoalDelivered,
    delivery_undo: words.workItemsGoalUndone,
  };
  const activityTime = new Intl.DateTimeFormat(language === 'zh' ? 'zh' : 'en', { dateStyle: 'medium', timeStyle: 'short' });
  const detailHeader = detail ? <div className="tickets-detail-head">
    {(!canWrite || goalReadOnly || !detail.editTarget || !detail.definition) &&
      <Badge variant="neutral" emphasis="subtle" size="sm">{words.workItemsReadOnly}</Badge>}
    <h1 ref={heading} tabIndex={-1} className="tickets-title">
      {detail.definition?.title ?? (byId.get(detail.id)?.divergent ? words.workItemsDivergent : words.workItemsRepair)}
    </h1>
    {detail.definition?.key && <p className="tickets-key">{detail.definition.key}</p>}
    {detail.error && <ErrorNotice error={detail.error} words={words} context={context} />}
    {detail.probeError && !detail.error && <ErrorNotice error={detail.probeError} words={words} context={context} />}
    {detail.definition?.description && <p className="tickets-description">{detail.definition.description}</p>}
  </div> : null;
  return (
    <div className="tickets-surface flex h-dvh min-w-0 flex-col overflow-hidden bg-background text-foreground">
      <header className="tickets-header">
        {detail || showingDefinition ? (
          <Button size="sm" variant="ghost" icon={<ChevronLeft />} className="tickets-back"
            disabled={!showingDefinition && (waiting || reply?.status === 'uncertain' || comparisonPending || inGoal)}
            onClick={() => {
              if (showingDefinition) {
                if (!definitionLocked) { closeDefinition(); return; }
                setDefinitionParked(true);
                if (!detail) return;
              }
              setSubmitted(null);
              post({ type: 'ticket_work_items_close', context });
            }}>
            {words.workItemsTitle}
          </Button>
        ) : <div className="tickets-heading">
          <Ticket aria-hidden />
          <h1>{words.workItemsTitle}</h1>
        </div>}
        {!showingDefinition && <Button ref={refreshButton} size="icon-sm" variant="ghost"
          aria-label={words.workItemsRefresh} tooltip={words.workItemsRefresh}
          disabled={waiting || comparisonPending || goalBusy} onClick={refresh}>
          <RefreshCw />
        </Button>}
      </header>
      {accessNotices}
      <CheckoutNote checkout={view.checkout} words={words} className="mx-4 mt-3 shrink-0"
        pending={view.checkoutPending} error={view.checkoutError} context={context}
        goalTitle={editingGoal?.title} canReturn={canReturnToMain && !owned} />
      <div className="tickets-body">
        <div className="tickets-notices">
        {handoffNotice && <div role="status" className="mb-3 flex flex-wrap items-center gap-2">
          <p className="min-w-0 flex-1 text-sm">{handoffNotice}</p>
          {handoffAction === 'open_connections' && <Button size="sm" variant="primary"
            onClick={() => post({ type: 'ticket_work_items_open_connections' })}>{words.workItemsHandoffOpenConnections}</Button>}
        </div>}
        {openNotice && <p role="alert" data-work-items-open-notice className="mb-3 text-sm">{openNotice}</p>}
        {!editor && pendingHandoff && <div role="status" className="mb-3 space-y-2 text-sm">
          <p>{pendingHandoff.partial ? words.workItemsHandoffPartial : words.workItemsHandoffUnlinked}</p>
          {pendingRecorded.length > 0 && <ul className="list-disc pl-5">
            {pendingRecorded.map((title, at) => <li key={at}>{title}</li>)}
          </ul>}
          <div className="flex flex-wrap gap-2">
            {pendingHandoff.partial && <Button size="sm" variant="primary" disabled={!canWrite || owned || !view.createBase}
              onClick={resumeHandoff}>{words.workItemsHandoffFinish}</Button>}
            <Button size="sm" variant="ghost" onClick={() => ask({ type: 'ticket_work_items_delegate_goal_check', context,
              request: pendingHandoff.request })}>{words.workItemsHandoffRecheck}</Button>
          </div>
        </div>}
        {!editor && !pendingHandoff && view.definitionReceipt?.status === 'partial' && <div role="status" className="mb-3 space-y-1 text-sm">
          <p>{words.workItemsHandoffPartial}</p>
          <ul className="list-disc pl-5">{view.definitionReceipt.recorded.map((title, at) => <li key={at}>{title}</li>)}</ul>
        </div>}
        <WorkItemsNotices notice={notice} additional={additionalNotices} recorded={recordedNotice}
          words={words} context={context} language={language}
          onViewHistory={!editor && !waiting && !refreshing && !inGoal && !comparisonPending && reply?.status !== 'uncertain'
            ? openNoticeHistory : undefined} />
        {setupError && <div className="mb-3 text-destructive-foreground">
          <SetupFailure error={setupError} words={words} context={context} disabled={owned || readOnly} covered={view.baselineMissing === true} />
        </div>}
        {view.baselineMissing && (
          <div role="status" className="mb-3 flex flex-wrap items-center gap-2 rounded-md border border-border p-2">
            <p className="min-w-0 flex-1 text-sm">{words.workItemsSetupHint}</p>
            <Button size="sm" disabled={owned || readOnly} onClick={() => ask({ type: 'ticket_work_items_setup' })}>
              {words.workItemsSetupAction}
            </Button>
          </div>
        )}
        {error && <div data-work-items-project-error className="mb-3 rounded-md border border-border p-3">
          <ErrorNotice error={error} words={words} context={context} />
        </div>}
        {(recordText || recordNotice || record?.fileSummary || record?.versionSummary) && (
          <div role="status" data-work-items-record className="mb-3 flex flex-wrap items-center gap-2 rounded-md border border-border bg-card px-3 py-2 text-sm">
            {record?.fileSummary && <p className="w-full">{record.fileSummary}</p>}
            {record?.versionSummary && <p className="w-full">{record.versionSummary}</p>}
            {recordText && <p className="min-w-0 flex-1 break-words">{recordText}</p>}
            {record?.actor && <p className="w-full text-xs text-muted-foreground">{actorName(record.actor, words)}</p>}
            {recordNotice && <div className="w-full"><ErrorNotice error={recordNotice} words={words} context={context} /></div>}
            {record?.status === 'recorded' && !record.warning &&
              <TechnicalDetails text={record.commit} words={words} />}
          </div>
        )}
        {banner && unrecorded && (
          <section role="status" data-work-items-unrecorded aria-label={unrecordedHeading ? words.workItemsRecordUnrecordedTitle : undefined}
            className="mb-3 space-y-2 rounded-md border border-border bg-card px-3 py-2 text-sm">
            {unrecordedHeading && <h2 className="text-sm font-semibold">{words.workItemsRecordUnrecordedTitle}</h2>}
            {recoveryRunning && <p role="status" data-work-items-recovery-running>{words.workItemsRecoveryRunning}</p>}
            {unrecorded.recoveryWait?.waiting && <div role="status" data-work-items-recovery-wait className="space-y-1">
              <p>{words.workItemsRecoveryWaiting}</p>
              {unrecorded.recoveryWait.canForce && <>
                <p role="alert" className="break-words text-xs">{words.workItemsRecoveryForceWarning}</p>
                <Button size="sm" variant="secondary" disabled={!canComment || owned} onClick={recoverAnyway}>{words.workItemsRecoveryForce}</Button>
              </>}
            </div>}
            {unrecorded.recoveryArchives?.map(archive => <div key={archive.action} data-work-items-recovery-archive className="space-y-1 border-t border-border pt-2">
              <TechnicalDetails text={archive.files.map(file => file.path).join('\n')} words={words} />
              {archive.decisions?.includes('discard')
                && <div className="space-y-1" data-work-items-recovery-discard>
                  {discardPending === archive.action && unrecorded.discardConfirm?.action === archive.action
                    ? <>
                      <p className="text-xs">{words.workItemsRecoveryDiscardConfirm}</p>
                      <TechnicalDetails text={unrecorded.discardConfirm.paths.join('\n')} words={words} />
                      <div className="flex flex-wrap gap-2">
                        <Button size="sm" variant="primary" disabled={!canComment || owned} onClick={() => confirmDiscard(archive.action)}>{words.workItemsRecoveryDiscardAction}</Button>
                        <Button size="sm" disabled={!canComment} onClick={() => setDiscardPending(null)}>{words.workItemsRecoveryDiscardCancel}</Button>
                      </div>
                    </>
                    : <Button size="sm" disabled={!canComment || owned} onClick={() => discardArchive(archive.action)}>{words.workItemsRecoveryDiscard}</Button>}
                </div>}
              {archive.manualOnly && <div role="status" className="space-y-1">
                  <p className="text-xs">{words.workItemsRecoveryManualOnly}</p>
                  {!!archive.manual?.length &&
                    <TechnicalDetails text={archive.manual.map(file => `${file.path} — ${file.reason}`).join('\n')} words={words} />}
                </div>}
              <div className="flex flex-wrap gap-2">
                {archive.decisions?.includes('restore') && <Button size="sm" variant="primary" disabled={!canComment || owned} onClick={() => restoreArchive(archive.action)}>{words.workItemsRecoveryRestore}</Button>}
                {archive.decisions?.includes('keep') && <Button size="sm" disabled={!canComment || owned} onClick={() => keepArchive(archive.action)}>{words.workItemsRecoveryKeep}</Button>}
              </div>
            </div>)}
            {unrecorded.keptArchive && <div role="status" className="text-xs">
              <p>{words.workItemsRecoveryKept}</p>
              <TechnicalDetails text={unrecorded.keptArchive} words={words} />
            </div>}
            {unrecorded.restoreConfirm?.length ? <div role="alert" data-work-items-recovery-confirm className="space-y-1 border-t border-border pt-2">
              <p className="text-xs">{words.workItemsRecoveryDiffer}</p>
              <TechnicalDetails text={unrecorded.restoreConfirm.map(file =>
                `${file.path}: ${file.currentSize ?? 0} → ${file.savedSize}\n${file.currentSha256 ?? '—'} → ${file.savedSha256}`
              ).join('\n\n')} words={words} />
              <Button size="sm" variant="primary" disabled={!canComment || owned}
                onClick={() => replaceArchive(unrecorded.restoreConfirm![0].action, Object.fromEntries(unrecorded.restoreConfirm!.map(file => [file.path, file.currentSha256])))}>{words.workItemsRecoveryReplace}</Button>
            </div> : null}
            {unrecorded.recovered?.completed && <p role="status" data-work-items-recovery>{words.workItemsRecoveryCompleted}</p>}
            {unrecorded.recovered?.undone && <p role="status" data-work-items-recovery>{words.workItemsRecoveryUndone}</p>}
            {unrecorded.recovered?.notApplied && <p role="status" data-work-items-recovery>{words.workItemsRecoveryNotApplied}</p>}
            {unrecorded.lock && !recordBusy && <div role="status" data-work-items-lock className="flex flex-wrap items-center gap-2">
              <p className="min-w-0 flex-1 break-words text-sm">{words.workItemsLockNotice}</p>
              {canComment && <Button size="sm" disabled={owned} onClick={recoverLock}>{words.workItemsLockRecover}</Button>}
              {unrecorded.lock.error && <div className="w-full text-xs"><ErrorNotice error={unrecorded.lock.error} words={words} context={context} /></div>}
              {!canComment && <p className="w-full break-words text-xs">{words.workItemsRecordSignIn}</p>}
            </div>}
            {unrecorded.paths.length > 0 && <p className="text-xs text-muted-foreground">{words.workItemsRecordUnrecordedHint}</p>}
            {unrecorded.paths.length > 0 &&
              <TechnicalDetails text={unrecorded.paths.join('\n')} words={words} />}
            {unrecorded.manual.length > 0 && <div className="space-y-1">
              <p className="break-words text-xs">{words.workItemsRecordManual}</p>
              <TechnicalDetails text={unrecorded.manual.join('\n')} words={words} />
            </div>}
            {unrecorded.error && !sameRecordFailure(unrecorded.error) && <ErrorNotice error={unrecorded.error} words={words} context={context} retry={recoveryRunning ? null : undefined} />}
            {(unrecorded.paths.length > 0 || inspectOpen) && <div className="flex flex-wrap gap-2">
              {!recordHasAction && unrecorded.paths.length > 0 && canComment && <Button size="sm" variant="primary" disabled={owned || unrecorded.canRecord === false} onClick={recordNow}>{words.workItemsRecordNow}</Button>}
              {/* Inspecting the saved changes is a read: it stays when signed out; Record now does not. */}
              <Button size="sm" disabled={owned} onClick={inspect}>{inspectOpen ? words.workItemsRecordCloseInspection : words.workItemsRecordInspectChanges}</Button>
            </div>}
            {unrecorded.paths.length > 0 && !canComment && <p className="text-xs">{words.workItemsRecordSignIn}</p>}
            {inspectOpen && !!unrecorded.inspect?.length &&
              <TechnicalDetails text={unrecorded.inspect.map(entry =>
                `${entry.path}\n${words.workItemsRecordBase}: ${entry.base ?? '—'}\n${words.workItemsRecordCurrent}: ${entry.current ?? '—'}`
              ).join('\n\n')} words={words} />}
          </section>
        )}
        {view.definitionAdmissionError && <DefinitionNotice words={words} context={view.context} summary="workItemsDefAdmission" detail={view.definitionAdmissionError} />}
        {editor && <div hidden={definitionParked}>
          {editor.operation === 'create' && editor.goalOnly ? <GoalHandoffForm editor={editor} context={context} words={words}
            designs={designs} receipt={view.definitionReceipt} inbox={inbox} visible={showingDefinition} canWrite={canWrite && !owned}
            pending={pendingHandoff?.request} openAssistant={openAssistant} onLocked={setDefinitionLocked}
            onClose={closeDefinition} onPark={() => setDefinitionParked(true)} />
            : <WorkItemDefinitionForm editor={editor} view={view} words={words} visible={showingDefinition}
              canWrite={canWrite && !owned && !goalEditorReadOnly} writeRefusals={writeRefusals}
              readNotice={goalEditorReadOnly ? inbox?.readNotice || words.workItemsInboxIncomplete : undefined}
              onLocked={setDefinitionLocked} onClose={closeDefinition} />}
        </div>}
        </div>
        {!showingDefinition && <>
        <div className="tickets-notices">
        {definitionParked && <Button ref={resumeDefinition} className="mb-3" size="sm" onClick={() => {
          if (editor?.operation === 'edit' && detailId !== editor.item) open(editor.item);
          setDefinitionParked(false);
        }}>{words.workItemsDefRetainedDraft}</Button>}
        {recorded && <div role="status" className="mb-3 space-y-1 text-sm">
          <p>{words.workItemsDefRecorded}</p>
          {recorded.actor && <p className="text-xs text-muted-foreground">{actorName(recorded.actor, words)}</p>}
          <TechnicalDetails text={`${recorded.item}\n${recorded.reference}\n${recorded.commit}`} words={words} />
        </div>}
        {thirdRetained && <div role="status" className="text-xs">
          <p>{words.workItemsThirdRetained}</p>
          <TechnicalDetails text={thirdRetained} words={words} />
        </div>}
        {view.comparisonError && <div className="space-y-2">
          <ErrorNotice error={view.comparisonError} words={words} context={context} />
          {view.comparisonIdentity && <GitIdentity context={context} words={words} />}
        </div>}
        {reply?.status === 'recorded' && (
          <div role="status" className="mb-3 text-sm">
            <p>{words.workItemsCommentRecorded}</p>
            {reply.needs_recovery && <p>{words.workItemsCommentRecovery}</p>}
          </div>
        )}
        {reply?.status === 'uncertain' && <div className="space-y-1"><p className="text-xs">{words.workItemsCommentUncertain}</p><ErrorNotice error={reply.error} words={words} context={context} /></div>}
        {Array.from(drafts).filter(([id, text]) => text.trim() && !byId.has(id)).map(([id, text]) => (
          <section className="mb-3 space-y-2 rounded-lg border border-border bg-card p-3" key={id} aria-label={words.workItemsOrphanDraft}>
            <h2 className="text-sm font-medium">{words.workItemsOrphanDraft}</h2>
            <TechnicalDetails text={id} words={words} />
            <Textarea data-recovery-draft aria-label={words.workItemsOrphanDraft} readOnly rows={3} value={text} />
            <Button size="sm" variant="ghost" onClick={() => post({ type: 'copy', text })}>{words.workItemsCopyDraft}</Button>
          </section>
        ))}
        </div>
        {!detail ? (
          <div className="tickets-list">
          {inbox && <GoalHome inbox={inbox} context={context} otherGoals={otherGoals} words={words} canCreate={!!view.createBase && canWrite && !owned && !pendingDefinition && designs.length > 0}
            canWrite={canWrite} open={open} openResult={open} openAssistant={openAssistant} create={createGoal} retry={refresh} />}
          <Manual className="tickets-manual">
          {inbox && <summary className="tickets-summary">{words.workItemsGoalManual}</summary>}
          {canWrite && !editor && !inbox && (
            <Button ref={newDefinition} className="mb-3" size="sm" variant={view.createBase ? 'primary' : 'default'} icon={<Plus />}
              disabled={owned || !view.createBase || commentBlocksDefinition}
              title={view.createBase ? undefined : words.workItemsSetupHint}
              onClick={() => {
                if (!view.createBase) return;
                openDefinition({ operation: 'create', pin: view.createBase });
              }}>{words.workItemsNew}</Button>
          )}
          <ul className="divide-y divide-border">
            {!manualRows.length && !error && !inbox && <li className="text-sm text-muted-foreground">{words.workItemsEmpty}</li>}
            {manualRows.map(row => {
              const diagnostic = row.divergent ? words.workItemsDivergent : row.locations.some(location => location.error) ? words.workItemsRepair : null;
              const problem = row.locations.find(location => location.error)?.error;
              return (
                <li key={row.id}>
                  <button type="button" data-work-item={row.id} ref={node => { if (node) rows.current.set(row.id, node); else rows.current.delete(row.id); }}
                    onClick={() => open(row.id)} className="flex min-h-11 w-full items-center gap-2 rounded px-1 py-2 text-left hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus">
                    <span className="min-w-0 flex-1">
                      {row.key && <span className="block text-xs text-muted-foreground">{row.key}</span>}
                      <span className="block break-words text-sm font-medium">{diagnostic ?? row.title}</span>
                    </span>
                    {row.kind && <Badge variant="neutral" emphasis="subtle" size="sm">{row.kind}</Badge>}
                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  </button>
                  {row.kind === 'goal' && problem && <ErrorNotice error={problem} words={words} context={context} />}
                </li>
              );
            })}
          </ul>
          </Manual>
          </div>
        ) : (
          <article className="tickets-detail" data-work-items-item-card>
            {flowGoal ? <WorkItemsGoalFlow goal={flowGoal} request={flowRequest} words={words} language={language}
              nextAction={goalAction()} stalled={stalled} turn={inbox?.assistantTurn} heading={detailHeader}
              notice={inbox ? <WorkItemsRequestCards inbox={inbox} goal={flowGoal} context={context} /> : undefined} />
              : detailHeader}
            {goalReadOnly && !flowGoal && !detail.error && <p role="status">{fetched(detail) ? words.workItemsGoalFetched : words.workItemsGoalProblem}</p>}
            {!goalReadOnly && <Manual className="tickets-manual tickets-manual-detail">
            {inbox && <summary className="tickets-summary">{words.workItemsGoalManual}</summary>}
            <Button ref={historyButton} size="sm" variant="ghost" disabled={!!editor || historyBusy || commentBlocksDefinition}
              onClick={() => setHistoryItem(detail.id)}>{words.workItemsHistoryOpen}</Button>
            {canWrite && !editor && detail.editTarget && detail.definition && !(inbox && detail.definition.kind === 'requirement') && (
              <Button ref={editDefinition} size="sm" variant="ghost" disabled={owned || commentBlocksDefinition} onClick={() => {
                if (!detail.editTarget || !detail.definition) return;
                openDefinition({ operation: 'edit', item: detail.id, pin: detail.editTarget,
                  title: detail.definition.title, description: detail.definition.description ?? '', goal: detail.definition.kind === 'goal' });
              }}>{flowGoal ? words.workItemsManualDescription : words.workItemsEdit}</Button>
            )}
            {flowGoal && canWrite && <>
              <Button size="sm" variant="ghost" disabled={owned || goalBlocks || commentBlocksDefinition}
                onClick={() => {
                  setManualPage({ goal: flowGoal.goal, kind: 'restore' });
                  setHistoryItem(flowGoal.goal);
                }}>{words.workItemsChangeRestore}</Button>
              <Button size="sm" variant="ghost" disabled={owned || goalBlocks || !inbox?.loaded || !flowGoal.targetChoices?.length}
                onClick={() => setManualPage({ goal: flowGoal.goal, kind: 'destination' })}>{words.workItemsManualDestination}</Button>
              <Button size="sm" variant="ghost" disabled={owned || commentBlocksDefinition || detail.contributionsPending}
                onClick={() => {
                  setMergeSource('');
                  setManualPage({ goal: flowGoal.goal, kind: 'merge' });
                }}>{words.workItemsManualMerge}</Button>
              {flowGoal.target?.tip && <Button size="sm" variant="ghost" disabled={owned || goalBlocks || !goalPin}
                onClick={() => setManualPage({ goal: flowGoal.goal, kind: 'update' })}>{words.workItemsManualUpdate}</Button>}
            </>}
            {canComment && !detail.contributionsPending && detail.integrations?.map((saved, index) =>
              <div key={saved.id} className="space-y-1">
                <p>{fill(words.workItemsManualSaved, { number: String(index + 1) })}</p>
                <Button size="sm" variant="ghost" disabled={owned || goalBlocks || comparisonPending || !saved.current}
                  onClick={() => openComparison({ type: 'ticket_work_items_compare', context, checkpoint: saved.id })}>
                  {words.workItemsManualResume}
                </Button>
                <Button size="sm" variant="ghost" disabled={owned || goalBlocks || comparisonPending}
                  onClick={() => openComparison({ type: 'ticket_work_items_compare', context, checkpoint: saved.id, abandon: true })}>
                  {words.workItemsManualAbandon}
                </Button>
                {!saved.current && <p>{words.workItemsGoalStale}</p>}
                <TechnicalDetails words={words} text={`${saved.source}\n${saved.sourceTip}\n${saved.target}\n${saved.targetTip}`} />
              </div>)}
            {inbox && canWrite && detail.editTarget && !showingRequirement && (flowGoal || detail.definition?.kind === 'requirement') && (
              <Button size="sm" variant="ghost" disabled={owned || commentBlocksDefinition || goalBlocks}
                onClick={() => {
                  const pin = detail.editTarget;
                  if (!pin) return;
                  if (flowGoal) setStandaloneRequirement({ operation: 'create', goal: detail.id, seen: pin.tip });
                  else if (detail.definition) setStandaloneRequirement({ operation: 'edit', item: detail.id, seen: pin.tip,
                    title: detail.definition.title, volume: detail.definition.volume_limit });
                }}>{flowGoal ? words.workItemsStandaloneRequirement : words.workItemsRequirementEdit}</Button>
            )}
            {flowGoal && canWrite && inbox?.words && flowGoal.requirements.length > 0 && !showingRequirement && <ul className="space-y-1">
              {flowGoal.requirements.filter(requirement => requirement.seen).map(requirement => <li key={requirement.item}
                className="flex flex-wrap items-center gap-2">
                <Button size="sm" variant="ghost" disabled={owned || commentBlocksDefinition || goalBlocks}
                  onClick={() => setManualRequirement({ goal: flowGoal.goal, item: requirement.item })}>
                  {words.workItemsRequirementEdit}: {requirement.title}
                </Button>
              </li>)}
            </ul>}
            {standaloneRequirement && showingRequirement && (inbox && linkedGoal && linkedRequirement
              ? <WorkItemsRequestCard editOnly inbox={inbox} goal={linkedGoal} context={context}
                row={{ goal: linkedGoal.goal, item: linkedRequirement.item, seen: linkedRequirement.seen ?? undefined, kind: 'confirm',
                  title: linkedRequirement.title, description: linkedRequirement.description,
                  source: linkedRequirement.source, constraint: linkedRequirement.constraint,
                  answerable: canWrite && !owned && !goalBlocks }}
                onClose={() => setStandaloneRequirement(null)} />
              : <StandaloneRequirementForm editor={standaloneRequirement} context={context}
                designs={designs} receipt={requirementWrite} words={words} canWrite={canWrite && !owned && !goalBlocks}
                onClose={() => setStandaloneRequirement(null)} />)}
            {!inbox && canWrite && detail.editTarget && detail.definition?.kind === 'goal' && !hasRequirement && !detail.requirementError && (
              <Button size="sm" variant="ghost" data-work-items-requirement-start
                disabled={owned || commentBlocksDefinition || !!view.definitionAdmissionError}
                onClick={() => setRequirementOpen(true)}>{words.workItemsRequirementAdd}</Button>
            )}
            {!inbox && detail.definition?.kind === 'goal' && !hasRequirement && detail.requirementError && (
              <ErrorNotice error={detail.requirementError} words={words} role="status" context={context} />
            )}
            {!inbox && requirementOpen && detail.editTarget && detail.definition?.kind === 'goal' && (
              <WorkItemRequirementForm view={view} pin={detail.editTarget} words={words} canWrite={canWrite && !owned} writeRefusals={writeRefusals}
                onClose={() => setRequirementOpen(false)} />
            )}
            {canComment && tip && contributionPage && (
              <Button size="sm" variant="ghost" data-work-items-contribution-start disabled={owned || commentBlocksDefinition || contributionBusy}
                onClick={openContributionForm}>{words.workItemsContributionStart}</Button>
            )}
            {contributionOpen && (
              <form aria-label={words.workItemsContributionHeading}
                className="space-y-2 rounded-lg border border-border bg-card p-3"
                onSubmit={event => { event.preventDefault(); createContribution(); }}>
                <h2 className="text-sm font-semibold">{words.workItemsContributionHeading}</h2>
                {copyFields}
                <div className="flex flex-wrap gap-2">
                  <Button type="submit" size="sm" variant="primary"
                    disabled={!copyReady}>
                    {words.workItemsContributionCreate}
                  </Button>
                  {checkCopy}
                  <Button type="button" size="sm" variant="ghost" disabled={started?.status === 'pending'}
                    onClick={() => setContributionOpen(false)}>{words.workItemsContributionCancel}</Button>
                </div>
              </form>
            )}
            {contributionOpenError && <ErrorNotice error={contributionOpenError} words={words} context={context} />}
            {started?.status === 'pending' && <p role="status" className="text-sm">{words.workItemsContributionStarting}</p>}
            {started?.status === 'started' && (
              <div role="status" data-work-items-contribution-result className="flex flex-wrap items-center gap-2 rounded-md border border-border bg-card px-3 py-2">
                <p className="min-w-0 flex-1 break-all text-sm">
                  <Filled text={words.workItemsContributionStarted} values={{ label: contributionStartLabel || contributionLabel }} />
                </p>
                <details className="w-full text-xs">
                  <summary className="cursor-pointer">{words.workItemsTechnicalDetails}</summary>
                  <dl className="space-y-1">
                    <dt className="font-medium">{words.workItemsContributionFolder}</dt>
                    <dd className="break-all whitespace-pre-wrap font-mono">{started.directory}</dd>
                  </dl>
                  <button type="button" onClick={() => post({ type: 'copy', text: started.directory })}
                    className="inline-flex text-xs underline underline-offset-2">{words.workItemsTechnicalCopy}</button>
                </details>
                <Button size="sm" onClick={openContributionWindow}>{words.workItemsContributionOpen}</Button>
              </div>
            )}
            {started?.status === 'refused' && <ErrorNotice error={started.error} words={words} context={context} />}
            {started?.status === 'refused' && started.identity && (
              <GitIdentity context={context} words={words} />
            )}
            {started?.status === 'stale' && <p role="alert" className="text-sm">{words.workItemsContributionStale}</p>}
            {detail.contributionsPending && (
              <p role="status" className="text-sm">{words.workItemsContributionReading}</p>
            )}
            {detail.contributionsError && <ErrorNotice error={detail.contributionsError} words={words} context={context} />}
            {detail.integrationsError && <ErrorNotice error={detail.integrationsError} words={words} context={context} />}
            {view.comparisonError && <ErrorNotice error={view.comparisonError} words={words} context={context} />}
            {canComment && detail.definition?.kind !== 'goal' && !!detail.deliveryTargets?.length && (
              <div className="space-y-2 rounded-md border border-border p-2">
                <label htmlFor="work-item-delivery-target" className="block text-xs font-medium">{words.workItemsDeliveryTarget}</label>
                <select id="work-item-delivery-target" value={deliveryRef} disabled={goalBlocks} onChange={event => setDeliveryRef(event.target.value)}
                  className="w-full rounded border border-border bg-background px-2 py-1 text-sm">
                  <option value="">—</option>
                  {detail.deliveryTargets.map((branch, index) => {
                    const label = destinationName(words, branch.destination ?? { main: branch.reference === mainDeliveryTarget });
                    const duplicate = detail.deliveryTargets?.some(other => other !== branch
                      && label === destinationName(words, other.destination ?? { main: other.reference === mainDeliveryTarget }));
                    return <option value={branch.reference} key={branch.reference}>
                      {duplicate ? fill(words.workItemsManualCopyNumber, { number: String(index + 1), name: label }) : label}
                      {branch.open ? ` (${words.workItemsDeliveryOpenInWindow})` : ''}
                    </option>;
                  })}
                </select>
                {deliveryTarget && <TechnicalDetails text={`${deliveryTarget.reference}\n${deliveryTarget.tip}`} words={words} />}
                {deliveryTarget?.open && <p role="status" className="text-xs">{words.workItemsDeliveryWindowUpdate}</p>}
                <button ref={deliveryButton} type="button" disabled={!!editor || !deliveryTarget || commentBlocksDefinition}
                  className="rounded border border-border px-2 py-1 text-sm hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-60"
                  onClick={() => deliveryTarget && openComparison({ type: 'ticket_work_items_delivery_open', context, target: deliveryTarget.reference, targetTip: deliveryTarget.tip })}>
                  {words.workItemsDeliveryOpen}
                </button>
              </div>
            )}
            {!flowGoal && canComment && detail.contributions?.map(branch => {
              return (
                <div key={branch.reference} data-contribution={branch.reference}
                  className="flex flex-wrap items-center gap-2 rounded-md border border-border p-2">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <p className="break-words text-sm font-medium">
                      {branch.label ? <bdi>{branch.label}</bdi>
                        : words.workItemsCopyEditing}
                    </p>
                    {branch.author && (
                      <p className="break-words text-xs text-muted-foreground">
                        {authorLine(words.workItemsContributionBy, branch.author)}
                      </p>
                    )}
                    <TechnicalDetails text={`${branch.reference}\n${branch.tip}`} words={words} />
                  </div>
                  {branch.open ? (
                    <button type="button" data-contribution-open={branch.reference}
                      className="shrink-0 rounded border border-border px-2 py-1 text-sm hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus"
                      disabled={!contributionPage || commentBlocksDefinition || detail.contributionsPending === true}
                      onClick={() => post({ type: 'ticket_work_items_contribution_open', context, item: detail.id,
                        reference: branch.reference, page: contributionPage ?? '' })}>
                      {words.workItemsContributionOpen}
                    </button>
                  ) : view.checkout?.branch === branch.reference ? (
                    <span data-contribution-in-window className="shrink-0 text-xs text-muted-foreground">
                      {words.workItemsContributionInWindow}
                    </span>
                  ) : null}
                  <button type="button" className="shrink-0 rounded border border-border px-2 py-1 text-sm hover:bg-fill-subtle focus-visible:outline-2 focus-visible:outline-border-focus"
                    ref={node => { if (node) compareButtons.current.set(branch.reference, node); else compareButtons.current.delete(branch.reference); }}
                    disabled={!!editor || commentBlocksDefinition || detail.contributionsPending === true}
                    onClick={() => openComparison({ type: 'ticket_work_items_compare', context, source: branch.reference, tip: branch.tip })}>
                    {words.workItemsCompare}
                  </button>
                </div>
              );
            })}
            {!flowGoal && links.length ? <ul className="space-y-1 text-sm">
              {links.map((link, i) => {
                const volume = link.rel === 'requires' && detail?.volumeRequirement?.id === link.id
                  ? detail.volumeRequirement : null;
                const related = byId.get(link.id);
                const relation = link.rel === 'parent' ? words.workItemsRelationParent
                  : link.rel === 'requires' ? words.workItemsRelationRequires
                  : link.rel === 'resolves' ? words.workItemsRelationResolves : words.workItemsRelationOther;
                return <li key={`${link.rel}/${link.id}/${i}`} className="break-words">
                  {volume
                    ? fill(words.workItemsRequirementRequires, {
                        title: volume.title, max: String(volume.maxMm3), path: volume.path.split('/').pop() ?? volume.path,
                      })
                    : <>{relation}: {related
                      ? <button type="button" className="underline" disabled={waiting || reply?.status === 'uncertain' || comparisonPending || inGoal} onClick={() => { setSubmitted(null); open(link.id); }}>{related.title || related.key || words.workItemsRelationOther}</button>
                      : <span>{words.workItemsRelationOther}</span>}</>}
                  <TechnicalDetails text={`${link.rel}: ${link.id}`} words={words} />
                </li>;
              })}
            </ul> : null}
            <section className="tickets-locations space-y-2">
              <h2 className="tickets-section-title">{words.workItemsLocations}</h2>
              <ul className="space-y-1 border-t border-border pt-2">
                {detail.locations.map(location => <li key={`${location.reference}/${location.tip}`}>
                  {location.error
                    ? <ErrorNotice error={{ ...location.error, details: `${location.reference}\n${location.tip}\n${location.error.details}` }} words={words} context={context} />
                    : <TechnicalDetails text={`${location.reference}\n${location.tip}`} words={words} />}
                </li>)}
              </ul>
            </section>
            </Manual>}
            {detail.definition && <section className="tickets-activity space-y-2">
              <h2 className="tickets-section-title">{words.workItemsActivity}</h2>
              <ul className="divide-y divide-border border-t border-border">
                {detail.events.map((event, i) => {
                  const when = event.recordedAt ? new Date(event.recordedAt) : null;
                  const at = when && Number.isFinite(when.valueOf()) ? activityTime.format(when) : null;
                  return <li key={i} className="space-y-1 py-2">
                    <p className="break-words text-xs text-muted-foreground">{[event.actor ? actorName(event.actor, words) : null, at, eventWords[event.type]].filter(Boolean).join(' · ')}</p>
                    {event.actor && <TechnicalDetails text={event.actor} words={words} />}
                    {event.provenance === 'reported_unverified' && <p className="text-xs">{words.workItemsUnverified}</p>}
                    {event.type === 'comment' && event.text && <p className="whitespace-pre-wrap break-words text-sm">{event.text}</p>}
                  </li>;
                })}
              </ul>
            </section>}
            {((canComment && tip && !goalReadOnly) || draft) && <form className="tickets-comment-form space-y-2" onSubmit={event => { event.preventDefault(); if (!goalReadOnly) submit(); }}>
              <label htmlFor="work-item-comment" className="block text-sm font-medium">{words.workItemsComment}</label>
              <Textarea id="work-item-comment" value={draft} readOnly={!canComment || goalReadOnly} disabled={waiting} rows={3} maxLength={4000}
                onChange={event => updateDraft(detail.id, event.target.value)} />
              {waiting && <p role="status" className="text-sm">{words.workItemsCommentRecording}</p>}
              {reply?.status === 'stale' && <p role="alert" className="text-sm">{words.workItemsCommentStale}</p>}
              {reply?.status === 'refused' && <div className="space-y-2">
                <ErrorNotice error={reply.error} words={words} context={context} />
                {reply.identity && <GitIdentity context={context} words={words} />}
              </div>}
                <Button type="submit" size="sm" variant="default" disabled={!canComment || goalReadOnly || owned || !tip || waiting || refreshing || comparisonPending || goalBlocks || !draft.trim() || reply?.status === 'stale' || reply?.status === 'uncertain'}>
                {words.workItemsSubmitComment}
              </Button>
            </form>}
          </article>
        )}
        {review}
        </>}
      </div>
    </div>
  );
}

function MissingDestination({ goal, request, inbox, context, blocked, words, onClose }: {
  goal: WorkItemsGoalProgress; request?: WorkItemsInbox['requests'][number]; inbox: WorkItemsInbox;
  context: string; blocked: boolean; words: TicketsState['strings']; onClose?: () => void;
}) {
  const [name, setName] = useState('');
  const [sending, setSending] = useState(false);
  const [refused, setRefused] = useState(false);
  const choices = destinationChoices(words, goal.targetChoices ?? []);
  const unavailable = blocked || sending || !inbox.loaded || request?.answerable === false;
  const generation = inbox.generation;
  const seen = request?.seen ?? goal.seen;
  const submit = () => {
    if (unavailable || generation == null || !seen || !choices.some(choice => choice.name === name && !choice.ambiguous)) return;
    setSending(true);
    setRefused(false);
    ask({ type: 'ticket_work_items_set_destination', context, generation, goal: goal.goal, seen, name, redirect: !!onClose }, ok => {
      setSending(false);
      setRefused(!ok);
    });
  };
  const body = <div className="space-y-2">
    <label className="block text-sm" htmlFor="work-item-missing-destination">{words.workItemsGoalChooseDestination}</label>
    <select id="work-item-missing-destination" value={name} disabled={unavailable} onChange={event => setName(event.target.value)}
      className="w-full rounded border border-border bg-background px-2 py-1 text-sm">
      <option value="">—</option>
      {choices.map(choice => <option key={choice.name} value={choice.name} disabled={choice.ambiguous}>{choice.label}</option>)}
    </select>
    {choices.some(choice => choice.ambiguous) && <p>{words.workItemsAcceptDestinationAmbiguous}</p>}
    {!onClose && <Button type="submit" size="sm" variant="primary" disabled={unavailable || !name}>{words.workItemsGoalChooseDestination}</Button>}
    {(refused || (inbox.lastResponse?.item === goal.goal && inbox.lastResponse.error)) &&
      <p role="alert" className="text-sm">{words.workItemsGoalDestinationUnverified}</p>}
  </div>;
  return onClose ? <WorkItemsReview title={words.workItemsManualDestination}
    back={{ label: words.workItemsManualBack, run: onClose, disabled: sending }}
    primary={{ label: words.workItemsGoalChooseDestination, run: submit, disabled: unavailable || !name }}>
    {body}
  </WorkItemsReview> : <form className="pt-2" onSubmit={event => { event.preventDefault(); submit(); }}>{body}</form>;
}
