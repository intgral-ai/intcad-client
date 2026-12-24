// The page's side of the bridge to the desktop app. The app pushes the Assistant's state by
// calling `window.__assistantHost.state(...)`; the page asks for things with
// `window.ipc.postMessage(JSON)`. What the app accepts is listed in
// crates/ui-egui/src/agent_chat/web.rs (`act`).
import { useEffect, useState } from 'react';

/** One thing a message was sent with, and its place among all of that message's things. */
export interface ContextChip {
  index: number;
  label: string;
  detail: string;
}

/** What a message was sent with: a group for each kind, and what was left out, in words. */
export interface ContextGroups {
  groups: { heading: string; items: ContextChip[]; more: string | null }[];
  omitted: string | null;
}

/** A picture the app serves by `key` (see `pictureUrl`); the bytes are never part of the state. */
export interface PictureRef {
  key: string;
  note: string;
  view: boolean;
}

/** A message waiting in the queue. It has no name of its own: actions say which text they mean. */
export interface QueuedMessage {
  text: string;
  image: boolean;
  files: string[];
  context: ContextGroups;
}

export interface PermissionOption {
  id: string;
  name: string;
  kind: string;
}

export interface ConfigOption {
  id: string;
  name: string;
  description: string;
  category: string;
  currentValue: string;
  options: { value: string; name: string; description: string; group: string | null }[];
}

/** A slash command the agent advertised for the open session; `name` is its own, unaltered. */
export interface AvailableCommand {
  name: string;
  description: string;
}

export interface AuthMethod {
  id: string;
  label: string;
  kind: 'agent' | 'terminal' | 'env';
  action?: string;
  command?: string;
  note?: string;
}

export type ToolStatus = 'completed' | 'failed' | 'running' | 'pending';

/** One finding of a DFM check. `requirement` is that finding's own number, never a data table. */
export interface CheckFinding {
  id: string;
  sheet: number;
  body: string;
  from: string;
  rules: string[];
  state: string;
  status: string;
  code: string | null;
  measured: { value: number; unit: string } | null;
  requirement: { value: number; unit: string; layer: string; confirmed: string | null; source: string } | null;
  feature: { kind: string; number: number | null } | null;
  faces: string[];
  reason: string | null;
}

export interface CheckCard {
  runId: string;
  candidateDigest: string;
  configDigest: string;
  modelVersion: string;
  projectId: string;
  source: string;
  freshness: string;
  findings: CheckFinding[];
  rules: { ruleId: string; state: string; count: number }[];
  notChecked: string;
  status: 'running' | 'cancelled' | 'done' | 'error';
  error: string | null;
  counts: { passed: number; failed: number; advisory: number; checked: number; unsupported: number };
}

/** One entry of the app's transcript. */
export type Item =
  | { kind: 'user'; index: number; text: string; image: boolean; pictures: PictureRef[]; files: string[]; context: ContextGroups }
  /** `objects`: the names in this answer that the app can select, in the order a click names them by. */
  | { kind: 'text'; index: number; text: string; thought: boolean; objects: string[] }
  /**
   * `pictures`: what the call handed back as pictures (a file the agent read); `index` opens one, as a message's.
   * `file`: a file the call read that has a card; a click (`file` with `index`) previews its text here or opens it with the system's program.
   */
  | { kind: 'tool'; id: string; index: number; title: string; toolKind: string; status: ToolStatus; words: string | null; input: string | null; output: string | null; pictures: PictureRef[]; file: { name: string; act: 'preview' | 'open' } | null }
  | { kind: 'plan'; steps: { text: string; status: string }[] }
  | { kind: 'skill'; line: string; warnings: string[]; terminal: string | null; revalidate: boolean }
  | { kind: 'permission'; index: number; heading: string; answered: string | null; options: PermissionOption[] }
  | { kind: 'approval'; id: number; title: string; details?: string | null; allowAlways?: boolean; answer: boolean | null }
  | { kind: 'changes'; index: number; label: string; undone: boolean; undoable: boolean; unsaved?: string | null }
  /** A part ticket the agent drafted in this turn; it waits in the tickets view's 待接受 group. Ahead of the host. */
  | { kind: 'ticket'; id: string; title: string; state: TicketStateName }
  | { kind: 'review'; index: number; review: number; steps: string[]; more: number; made: { name: string; volume: number }[]; changed: { name: string; before: number; after: number }[]; removed: { name: string; volume: number }[]; outcome: string }
  /** `problem`: a turn of the built-in agent failed on its connection; `text` already says so in full. */
  | { kind: 'notice'; text: string; error: boolean; problem?: TurnProblem | null }
  | {
      kind: 'check';
      id: string;
      status: 'running' | 'cancelled' | 'done' | 'error' | 'pending';
      card: CheckCard | null;
      display: 'all' | 'selected' | 'off';
      selected: { runId: string; findingId: string } | null;
    };

/**
 * Why a turn of the built-in agent failed, and on which connection (`name` in the user's words).
 * `auth` is a plan whose sign-in was refused; `key` is an API key or a custom address that was.
 */
export interface TurnProblem {
  kind: 'auth' | 'key' | 'quota' | 'rate' | 'network' | 'model';
  prefix: string;
  name: string;
}

/**
 * The built-in agent's connections: what it can talk to, and a sign-in under way. `prefix` is the
 * part before `/` in the ids of the models a connection gives.
 */
export interface Connect {
  plans: { id: string; name: string; state: 'in' | 'out' | 'expired'; account: string | null; prefix: string }[];
  /** `shadowed`: a signed-in plan serves the same models, and wins. */
  keys: { id: string; name: string; saved: boolean; shadowed: boolean; prefix: string; title: string }[];
  custom: { id: string; name: string; url: string; models: string[]; keyed: boolean; prefix: string }[];
  login: { id: string; phase: 'starting' | 'browser' | 'device' | 'code'; userCode: string | null; error: 'incomplete' | null } | null;
  /** The last sign-in that could not finish. */
  /** `text`: why, worded by the app in full (who holds the port, which step failed). */
  problem: { id: string; kind: 'port' | 'listen' | 'timeout' | 'offline' | 'refused' | 'failed'; text?: string } | null;
  /** A key or custom address the app could not keep, in the user's language. */
  error: string | null;
  /** The key saves the app has answered (kept or refused), counted: a save is answered once it moves on. */
  keySaves: number;
  /** Release date (`YYYY-MM-DD`) by model id. */
  dates: Record<string, string>;
  /** A plan signed in, a key saved, or a custom address: there is something to talk to. */
  connected: boolean;
}

export interface MissingAgent {
  id: string;
  name: string;
  install: string;
  /** One of the basic agents: listed although it is not found, with `body` saying what to do. */
  basic: boolean;
  body: string | null;
}

export interface AssistantState {
  workItemsInbox?: WorkItemsInbox;
  ticketActivation?: string;
  /** A goal hand-off is preparing the Assistant conversation: the composer holds its own draft. */
  handoffUnderWay?: boolean;
  /** One-shot counter: when it moves, the page opens the built-in agent's Connections view. */
  openConnections?: number;
  items: Item[];
  /** A text file open from a file card: the start of its text; `markdown`: drawn as Markdown. */
  filePreview: { name: string; text: string; markdown: boolean } | null;
  /** off, starting, ready, busy, auth, failed, exited */
  state: string;
  waiting: number;
  stopped: boolean;
  pending: QueuedMessage[];
  attachments: { name: string; picture: string | null; report: string | null }[];
  loading: string[];
  picked: ContextGroups;
  /** Files are being dragged over the panel. */
  dragging: boolean;
  attachView: boolean;
  attachSelection: boolean;
  images: boolean;
  selected: number;
  /** What is selected in the design now, as the agent can read it through the app's tools. */
  selection: ContextGroups;
  /** The corner radius of the page's own surface, in points: the floating panel's, 0 when docked. */
  radius: number;
  /** At the bottom centre of the window: the most height the page may take, in points; absent in the side panel. */
  centre?: number | null;
  /** A next-step suggestion, or why there is none, for the line over the message box; `ready`: its ghost is drawn. */
  suggestion?: { label: string | null; text: string; guess: boolean; ready: boolean; id?: string } | null;
  permissions: 'ask' | 'edits' | 'all';
  previewChanges?: boolean;
  previewLocked?: boolean;
  skill: string;
  skills: { id: string; title: string }[];
  /** The running turn's change count, in words. */
  turn: string | null;
  /** The agents this conversation can use, and the one it uses. */
  /** `hint`: what is known of an installed agent without starting it, in a word; null for one the user added. */
  agents: { id: string; name: string; detail: string; hint: string | null }[];
  agent: string | null;
  detecting: boolean;
  running: boolean;
  /** The agent's own modes and models, when it has them; `config` replaces both when given. */
  modes: { id: string; name: string }[];
  mode: string;
  models: { id: string; name: string; group: string | null; tip: string }[];
  model: string;
  /** The agent takes a model it did not list. */
  customModels: boolean;
  config: ConfigOption[] | null;
  configPending: boolean;
  /** The slash commands the agent advertised for this session, in the agent's own words. */
  commands: AvailableCommand[];
  /** Lines about the agent worth saying: a model warning, the runtime, the sign-in. */
  notes: string[];
  /** The agent asks for a sign-in: how each of its methods is done. */
  auth: AuthMethod[] | null;
  /** The known agents not found. The basic ones are listed as not ready. */
  missing: MissingAgent[];
  confirmNew: boolean;
  left: boolean;
  dark: boolean;
  /** The page's own words in the app's language. */
  strings: Strings;
  /** Which findings the viewport marks, and the one selected. */
  dfm: { display: 'all' | 'selected' | 'off'; selected: { runId: string; findingId: string } | null };
  /** Present exactly when the current agent is the built-in one; without it the page is as it was. */
  connect?: Connect | null;
}

/** The names of the page's own words: the list `state` sends in crates/ui-egui/src/agent_chat/web.rs. */
// prettier-ignore
export type StringKey =
  | 'placeholder' | 'placeholderBusy' | 'send' | 'stop' | 'working' | 'ready' | 'off' | 'starting' | 'auth'
  | 'failed' | 'exited' | 'undone' | 'undo' | 'allowOnce' | 'alwaysAllow' | 'deny' | 'allowed' | 'denied'
  | 'approval' | 'details' | 'copy' | 'title' | 'add' | 'addFile' | 'attachView'
  | 'attachSelection' | 'pickContext' | 'modeAsk' | 'modeEdits' | 'modeAll' | 'queued' | 'viewAttached' | 'waiting'
  | 'connect' | 'disconnect' | 'retry' | 'newChat' | 'newChatConfirm' | 'cancel' | 'close' | 'minimize'
  | 'dockLeft' | 'dockRight' | 'expand' | 'collapse' | 'addAgent' | 'settings' | 'switchAgent' | 'detecting' | 'noneFound' | 'notInstalled'
  | 'notReady' | 'notSetUp'
  | 'refresh' | 'authTitle' | 'authNeeded' | 'authNone' | 'authTerminal' | 'authRetry' | 'setupTitle'
  | 'setupBody' | 'openSettings' | 'model' | 'queuedStopped' | 'sendNow' | 'sendNowTip' | 'edit'
  | 'remove' | 'save' | 'modelSearch' | 'modelCustom' | 'modelNoMatch' | 'modelRefine' | 'modelFilter' | 'modelEffort' | 'revalidate' | 'dropHint' | 'removeChip'
  | 'openPicture' | 'selectedNow'
  | 'messageBox' | 'composer' | 'withNext' | 'latest' | 'turnLabel' | 'moveBox'
  | 'reviewTitle' | 'reviewAccept' | 'reviewReject' | 'reviewMade' | 'reviewChanged' | 'reviewRemoved'
  | 'previewChanges' | 'previewChangesNote'
  | 'reviewAccepted' | 'reviewRejected' | 'reviewMore' | 'ticketShow'
  | 'dfmCheckTitle' | 'dfmRunning' | 'dfmDone' | 'dfmCancelled' | 'dfmError' | 'dfmNotChecked'
  | 'dfmRefresh' | 'dfmStale' | 'dfmFindings' | 'dfmAdvisory' | 'dfmFailed' | 'dfmChecked'
  | 'dfmNotCovered' | 'dfmMeasured' | 'dfmRequirement' | 'dfmSource' | 'dfmOverride'
  | 'dfmAll' | 'dfmSelected' | 'dfmOff' | 'dfmSelect'
  | 'connTitle' | 'connNoneTitle' | 'connBack'
  | 'connPlans' | 'connKeys' | 'connCustom' | 'connSignedIn' | 'connExpired' | 'connSigningIn'
  | 'connSignIn' | 'connSignInAgain' | 'connSignOut' | 'connUse' | 'connInUse' | 'connShadowed'
  | 'connKeySaved' | 'connKeyAdd' | 'connKeyUpdate' | 'connRemove' | 'connKeyTitle'
  | 'connKeyBody' | 'connKeyPlaceholder' | 'connSave' | 'connCustomAdd' | 'connCustomName'
  | 'connCustomUrl' | 'connCustomKey' | 'connCustomModels' | 'connCustomNeedBoth' | 'connCustomNeedModel' | 'connCustomTooMany' | 'connCustomPlainUrl' | 'connCustomExists' | 'connAdd'
  | 'connWaiting' | 'connStarting' | 'connReopen' | 'connCodeHint' | 'connCodePlaceholder' | 'connCodeIncomplete'
  | 'connCodeDone' | 'connDeviceHint' | 'connProblemPort' | 'connProblemOffline' | 'connProblemFailed'
  | 'connButton' | 'connButtonNone' | 'connButtonTip'
  | 'planOpenaiCodex' | 'planAnthropic' | 'planKimiForCoding' | 'planXai' | 'planGithubCopilot'
  | 'problemAuth' | 'problemKey' | 'problemQuota' | 'problemRate' | 'problemNetwork' | 'problemModel'
  | 'workItemsHandoffRecording'
  | 'effort' | 'effortOff' | 'effortLow' | 'effortMedium' | 'effortHigh' | 'effortXhigh' | 'effortMax';

export type Strings = Record<StringKey, string>;

export type Action =
  | { type: 'ready'; generation?: string }
  | { type: 'focus'; on: boolean }
  | { type: 'log'; text: string }
  | { type: 'send'; text: string; now?: boolean }
  | { type: 'send_now' }
  | { type: 'remove_pending'; index: number; text: string }
  | { type: 'edit_pending'; index: number; was: string; text: string }
  | { type: 'object'; index: number; ref: number; label: string }
  | { type: 'picture'; index: number; at: number }
  | { type: 'file'; index: number }
  | { type: 'file_close' }
  | { type: 'revalidate' }
  | { type: 'stop' }
  | { type: 'approve'; id: number; allow: boolean | 'always' }
  | { type: 'permission'; index: number; option: string }
  | { type: 'undo'; index: number }
  | { type: 'permissions'; mode: 'ask' | 'edits' | 'all' }
  | { type: 'attach_view'; on: boolean }
  | { type: 'preview_changes'; on: boolean }
  | { type: 'attach_selection'; on: boolean }
  | { type: 'pick_context' }
  | { type: 'remove_picked'; index: number; label: string }
  | { type: 'add_file' }
  | { type: 'paste_picture' }
  | { type: 'remove_file'; index: number }
  | { type: 'skill'; id: string }
  | { type: 'new_chat' }
  | { type: 'confirm_new'; yes: boolean }
  | { type: 'agent'; id: string }
  | { type: 'connect' }
  | { type: 'disconnect' }
  | { type: 'agent_mode'; id: string }
  | { type: 'model'; id: string }
  | { type: 'custom_model'; text: string }
  | { type: 'config'; id: string; value: string }
  | { type: 'auth'; id: string }
  | { type: 'refresh' }
  | { type: 'add_agent' }
  | { type: 'settings' }
  | { type: 'close' }
  | { type: 'minimize' }
  /** At the bottom centre: how tall the page wants to be, in points (the host keeps it within `centre`). */
  | { type: 'size'; height: number }
  /** There: the user moves the box sideways; the pointer's travel since the press, in screen units (`screenX`). */
  | { type: 'move'; dx: number; done?: boolean }
  /** Tab (accept) or Esc in the empty message box, with a suggestion over it. */
  | { type: 'suggestion'; accept: boolean; id: string }
  | { type: 'side'; left: boolean }
  | { type: 'surface'; color: string }
  | { type: 'copy'; text: string }
  | { type: 'review'; id: number; accept: boolean }
  /** Show a drafted part ticket in the tickets view. Ahead of the host: its `act` refuses it today. */
  | { type: 'ticket_show'; id: string }
  | { type: 'open_link'; url: string }
  // The built-in agent's connections; the app refuses these for any other agent.
  | { type: 'conn_login'; id: string }
  | { type: 'conn_code'; id: string; code: string }
  | { type: 'conn_reopen' }
  | { type: 'conn_cancel' }
  | { type: 'conn_logout'; id: string }
  | { type: 'conn_key'; provider: string; key: string }
  | { type: 'conn_key_remove'; provider: string }
  | { type: 'conn_custom'; name: string; url: string; key?: string; models: string[] }
  | { type: 'conn_custom_remove'; id: string }
  | { type: 'conn_retry' };

// ---- The project's part tickets (a second view of this page) ----
// The host pushes this state instead of the Assistant's, marked `view: 'tickets'`; the shapes
// are the store's own (crates/engine/src/project/tickets.rs). What a ticket says was written by
// an agent or a person: the page shows it as plain text.

export type TicketStateName = 'draft' | 'confirmed' | 'in_progress' | 'waiting' | 'done' | 'blocked' | 'void';

/** Where a goal stands (`shown` adds blocked for an open goal whose run stopped on a blocked ticket). */
export type GoalStateName = 'open' | 'blocked' | 'closed' | 'void';

/** A part a ticket bears on, as the model names it. */
export interface TicketPart {
  kind: string;
  id: string;
}

/**
 * A file in the project folder a ticket, a goal or a comment points to; `picture`: the key the app
 * serves a picture's thumbnail by (`pictureUrl`); `missing`: a linked file that is not in the
 * project folder now (renamed, deleted, not copied).
 */
export interface TicketAttachment {
  path: string;
  name: string;
  picture: string | null;
  missing?: boolean;
}

/** One number a goal is checked against, with the value the last closed round measured on the whole design. */
export interface GoalCheck {
  line: string;
  measured: string | null;
  pass: boolean | null;
  /** Where the value comes from, in words: 「第 1 轮结束时」. */
  from: string | null;
}

/** A revision round: who asked for it and in which words (none for the first), its tickets, and once closed its picture, numbers and design copy. */
export interface GoalRound {
  n: number;
  open: boolean;
  request: string | null;
  requester: string | null;
  opened: string;
  closed: string | null;
  picture: string | null;
  design: string | null;
  numbers: { line: string; measured: string; pass: boolean }[];
  tickets: string[];
}

/** A goal, as Linear keeps a project: the person's request word for word, the numbers to check, its rounds and linked files. */
export interface Goal {
  id: string;
  title: string;
  state: GoalStateName;
  shown: GoalStateName;
  request: string;
  requester: string;
  checks: GoalCheck[];
  rounds: GoalRound[];
  files: TicketAttachment[];
  creator: string | null;
  created: string;
  blocked: string | null;
  void?: string | null;
  revision: number;
  /** Its done tickets of all its tickets, every round, void and deleted ones left out. */
  progress: { done: number; total: number };
}

export interface Ticket {
  id: string;
  parent: string | null;
  title: string;
  text: string;
  requirements: string[];
  /** The parts it bears on, none, one or several; `design`: the design file they are in. */
  parts?: TicketPart[];
  design?: string | null;
  attachments?: TicketAttachment[];
  /** The tickets it waits for: the Assistant cannot take it before they are done; a person is reminded. */
  waits?: string[];
  /** Who works it once it is started. */
  worker?: 'assistant' | 'person' | null;
  /** Deleted by a person: listed with the void ones, restorable, its record kept. */
  deleted?: boolean;
  /** The parent it was deleted together with; restoring that parent brings it back. */
  deletedWith?: string | null;
  /** The store's reasons, so the page never decides them itself: why it cannot be finished now, the tickets it still waits for. */
  whyNotDone?: { kind: 'subs'; ids: string[] } | null;
  openWaits?: string[];
  /** The goal and round it belongs to. */
  goal?: string | null;
  round?: number | null;
  /** Who made it, who it is assigned to, who works it and, once done, who did it: names as a person reads them. */
  creatorName?: string | null;
  assigneeName?: string | null;
  workerName?: string | null;
  doneBy?: string | null;
  state: TicketStateName;
  blocked: string | null;
  /** Why it was voided, while it is void. */
  void?: string | null;
  revision: number;
  created: string;
  updated: string;
}

/** One line of a ticket's or a goal's record; `at` is RFC 3339 in UTC. A `comment` line's text is its `note`. */
export interface TicketEvent {
  at: string;
  actor: 'person' | 'agent' | 'app';
  /** Who made it, by name: the person's, 「<name> 的助手」, or the app's. */
  who?: string;
  ticket: string;
  action: string;
  from?: TicketStateName;
  to?: TicketStateName;
  /** A goal's state after the step. */
  goal_to?: GoalStateName;
  note?: string;
  /** A comment's files, or the files the Assistant attached when it said it had finished. */
  attachments?: TicketAttachment[];
  revision: number;
}

/** The names of the tickets view's words: the list `page_strings` sends in crates/ui-egui/src/tickets.rs. */
// prettier-ignore
export type TicketStringKey =
  | 'ticketsSignInToChange' | 'ticketsSignInAction' | 'ticketsProjectChanged' | 'workItemsRecoverySignInWait'
  | 'title' | 'newTicket' | 'empty' | 'noProject' | 'previous' | 'next' | 'more'
  | 'stateDraft' | 'stateConfirmed' | 'stateInProgress' | 'stateWaiting' | 'stateDone' | 'stateBlocked'
  | 'properties' | 'part' | 'noPart'
  | 'requirements' | 'activity' | 'actorPerson' | 'actorAgent' | 'actorApp'
  | 'didDrafted' | 'didCreated' | 'didEdited' | 'didConfirmed' | 'didStarted'
  | 'didBlocked' | 'didUnblocked' | 'didDone'
  | 'confirm' | 'start' | 'done' | 'delete' | 'cancel' | 'create'
  | 'fieldTitle' | 'fieldText' | 'fieldLines'
  | 'decline' | 'proposed' | 'state' | 'waitsFor' | 'setWaits' | 'worker' | 'workerNone' | 'workMyself'
  | 'whyOffline' | 'whyBusy' | 'whyWaits' | 'stillWaits' | 'whySubs'
  | 'attachments' | 'attach' | 'subTickets' | 'addSub' | 'parent' | 'assign' | 'useSelection' | 'selectFirst'
  | 'filterPart' | 'clear' | 'askDraft' | 'deleted' | 'noDeleted' | 'restore' | 'deletedToast' | 'undo'
  | 'expand' | 'collapse' | 'addText'
  | 'didDeclined' | 'didDeleted' | 'didRestored' | 'didTaken' | 'didMoved' | 'didFinished' | 'didViewAttached'
  | 'deleteWithSubs' | 'confirmWithSubs' | 'together' | 'onlyThis' | 'withTicket'
  | 'whyStale'
  | 'comment' | 'commentPlaceholder' | 'backTitle' | 'backWhy' | 'backConfirm'
  | 'attachFile' | 'attachViewNow' | 'removeFile'
  | 'goals' | 'standalone' | 'round' | 'progress' | 'nextUp' | 'checks' | 'pass' | 'fail' | 'notMeasured'
  | 'rounds' | 'roundOpen' | 'roundClosed' | 'version' | 'files' | 'missing' | 'linkFile'
  | 'assignee' | 'creator' | 'goal' | 'inDesign' | 'doneBy' | 'request' | 'requestOf' | 'changeTickets'
  | 'voidIt' | 'voidTitle' | 'voidWhy' | 'voided' | 'deleteForever' | 'purgeTitle' | 'purgeWithSubs' | 'purgeBody'
  | 'setAside' | 'noSetAside' | 'runAll' | 'nextRound' | 'roundWords'
  | 'didVoided' | 'didParts' | 'didGoalCreated' | 'didRound' | 'didClosed' | 'didRoundPicture'
  | 'workItemsTitle' | 'workItemsRefresh' | 'workItemsReadOnly' | 'workItemsEmpty' | 'workItemsNoProject'
  | 'workItemsFieldTitle' | 'workItemsActivity' | 'workItemsComment' | 'workItemsCancel'
  | 'workItemsHandoffIntent' | 'workItemsHandoffDesign' | 'workItemsHandoffRequirements' | 'workItemsHandoffExtract'
  | 'workItemsHandoffSubmit' | 'workItemsHandoffRecording' | 'workItemsHandoffRecorded' | 'workItemsHandoffOpen'
  | 'workItemsHandoffOpenConnections'
  | 'workItemsHandoffBound' | 'workItemsHandoffUnverified' | 'workItemsHandoffUnlinked' | 'workItemsHandoffRecheck'
  | 'workItemsHandoffPartial' | 'workItemsHandoffFinish'
  | 'workItemsHandoffChecks' | 'workItemsHandoffChecksHint' | 'workItemsHandoffVolumeInvalid'
  | 'workItemsHandoffEnvelopeInvalid' | 'workItemsHandoffLimitTooLarge' | 'workItemsHandoffLimitsCleared'
  | 'workItemsSetupAction' | 'workItemsSetupHint'
  | 'workItemsRecordRecording' | 'workItemsRecordRecorded' | 'workItemsRecordNoChange' | 'workItemsRecordSuperseded'
  | 'workItemsRecordSupersededSaveAgain'
  | 'workItemsRecordNotRecorded' | 'workItemsRecordRetry' | 'workItemsRecordIdentity'
  | 'workItemsRecordUnrecordedTitle' | 'workItemsRecordUnrecordedHint' | 'workItemsRecordNow'
  | 'workItemsRecordInspect' | 'workItemsRecordInspectClose' | 'workItemsRecordBase' | 'workItemsRecordCurrent' | 'workItemsRecordCheckSettled'
  | 'workItemsRecordManual' | 'workItemsRecordRecoveryError' | 'workItemsRecordSignIn' | 'workItemsRecordSignInSummary' | 'workItemsRecordSignInNext'
  | 'workItemsSignInUnavailable'
  | 'workItemsRecoveryCompleted' | 'workItemsRecoveryUndone' | 'workItemsRecoveryNotApplied' | 'workItemsRecoveryRunning'
  | 'workItemsRecoveryWaiting' | 'workItemsRecoveryForce' | 'workItemsRecoveryForceWarning'
  | 'workItemsRecoveryRestore' | 'workItemsRecoveryKeep' | 'workItemsRecoveryKept' | 'workItemsPublishOpenTask'
  | 'workItemsRecoveryReplace' | 'workItemsRecoveryDiffer' | 'workItemsRecoveryManualOnly'
  | 'workItemsLockNotice' | 'workItemsLockRecover' | 'workItemsTechnicalDetails' | 'workItemsTechnicalCopy' | 'workItemsErrorIncomplete' | 'workItemsErrorIncompleteNext' | 'workItemsErrorLegacyWrite' | 'workItemsErrorLegacyWriteNext' | 'workItemsRetryRead'
  | 'workItemsRecordFileSaved' | 'workItemsRecordVersionMissing' | 'workItemsRecordVersionUnverified'
  | 'workItemsRecordInspectChanges' | 'workItemsRecordCloseInspection'
  | 'workItemsGoalHomeEmpty' | 'workItemsGoalHomeLoading' | 'workItemsGoalNew' | 'workItemsGoalManual'
  | 'workItemsManualDescription' | 'workItemsManualBack' | 'workItemsManualDestination'
  | 'workItemsManualMerge' | 'workItemsManualMergeCopy' | 'workItemsManualCopyNumber' | 'workItemsManualOtherNumber'
  | 'workItemsManualUpdate' | 'workItemsManualSaved' | 'workItemsManualResume' | 'workItemsManualAbandon'
  | 'workItemsManualHandBack' | 'workItemsAcceptDestinationChanged' | 'workItemsAcceptAskAssistant'
  | 'workItemsGoalCompleted' | 'workItemsGoalHere' | 'workItemsGoalLegacy' | 'workItemsGoalStopped'
  | 'workItemsGoalContinue' | 'workItemsGoalContinueMissed' | 'workItemsGoalContinueUnavailable' | 'workItemsGoalWorking' | 'workItemsGoalWaiting' | 'workItemsGoalProgress' | 'workItemsGoalConfirmRequirements'
  | 'workItemsGoalDecide' | 'workItemsGoalReviewWork' | 'workItemsGoalViewResult' | 'workItemsGoalDelivered'
  | 'workItemsOpenStale'
  | 'workItemsAcceptReview' | 'workItemsAcceptReviewBlocked' | 'workItemsAcceptDeliver' | 'workItemsAcceptLater' | 'workItemsAcceptDecline'
  | 'workItemsAcceptAppChecks' | 'workItemsAcceptManualChecks' | 'workItemsAcceptMain'
  | 'workItemsAcceptRedirected' | 'workItemsAcceptUpdate' | 'workItemsAcceptBlocked' | 'workItemsAcceptReason'
  | 'workItemsAcceptReturn' | 'workItemsAcceptStopped' | 'workItemsAcceptSent' | 'workItemsAcceptLaterRecorded' | 'workItemsAcceptMenu'
  | 'workItemsAcceptDestinationAmbiguous' | 'workItemsAcceptFeedbackRecorded'
  | 'workItemsDeliveryViewModel' | 'workItemsDeliveryUndoThis' | 'workItemsDeliveryEvidenceUnavailable'
  | 'workItemsDeliveryAccepted' | 'workItemsDeliveryUnchecked' | 'workItemsDeliveryWaivedBy' | 'workItemsDeliveryWaiverUnavailable'
  | 'workItemsDeliveryContinue' | 'workItemsDeliveryReviewAgain' | 'workItemsDeliveryPreviousVersion'
  | 'workItemsDeliveryReviewLaterWork'
  | 'workItemsDecisionBack' | 'workItemsDecisionCamera' | 'workItemsDecisionCheckChanged' | 'workItemsDecisionChoose'
  | 'workItemsDecisionLater' | 'workItemsDecisionNone' | 'workItemsDecisionNoPicture' | 'workItemsDecisionOrbit'
  | 'workItemsDecisionPreview' | 'workItemsDecisionReason' | 'workItemsDecisionRecording'
  | 'workItemsDecisionRequirementChanged' | 'workItemsDecisionResetView' | 'workItemsDecisionUnverified' | 'workItemsDecisionWaiver'
  | 'workItemsGoalUndone' | 'workItemsGoalProblem' | 'workItemsGoalReviewReady' | 'workItemsGoalReadyToClose'
  | 'workItemsGoalFetched' | 'workItemsGoalDestinationMissing' | 'workItemsGoalChooseDestination' | 'workItemsGoalDestinationUnverified'
  | 'workItemsGoalNoAvailableDestination' | 'workItemsInboxIncomplete'
  | 'workItemsGoalRequirementsStep' | 'workItemsGoalTasksStep' | 'workItemsGoalChecksStep' | 'workItemsGoalDeliveryStep'
  | 'workItemsGoalRequirementsLater' | 'workItemsGoalTasksLater' | 'workItemsGoalChecksLater' | 'workItemsGoalDeliveryLater'
  | 'workItemsGoalRequirementsMet' | 'workItemsGoalTaskCount' | 'workItemsGoalWaiverCount'
  | 'workItemsGoalCheckPending' | 'workItemsGoalCheckPass' | 'workItemsGoalCheckMiss' | 'workItemsGoalCheckWaived'
  | 'workItemsGoalCheckUncovered' | 'workItemsGoalCheckUnknown' | 'workItemsGoalNoDestination'
  | 'workItemsGoalRecordedClosure' | 'workItemsGoalActivityChecked' | 'workItemsGoalActivityDecided'
  | 'workItemsCopyEditingGoal' | 'workItemsCopyEditing' | 'workItemsCopyReturnMain' | 'workItemsCopyMainUnavailable' | 'workItemsCreateProjectForDesign'
  | 'workItemsNew' | 'workItemsEdit' | 'workItemsCreate' | 'workItemsSave' | 'workItemsDescription'
  | 'workItemsKind' | 'workItemsKindGoal' | 'workItemsKindTicket' | 'workItemsKindRequirement' | 'workItemsKindDecision'
  | 'workItemsBase' | 'workItemsEditTarget' | 'workItemsUpdatedPin' | 'workItemsUseUpdated'
  | 'workItemsDefStale' | 'workItemsDefExclusive' | 'workItemsDefRecording' | 'workItemsDefRecorded'
  | 'workItemsDefAdmission' | 'workItemsDefRefused' | 'workItemsDefUncertain' | 'workItemsDefMissingReceipt'
  | 'workItemsDefNativeDetail' | 'workItemsDefRetainedDraft'
  | 'workItemsRequirementAdd' | 'workItemsRequirementHeading' | 'workItemsRequirementTitle'
  | 'workItemsStandaloneRequirement' | 'workItemsRequirementEdit' | 'workItemsRequirementCarry'
  | 'workItemsRequirementCarryNeeded' | 'workItemsRequirementSaved' | 'workItemsRequirementVolume'
  | 'workItemsRequirementPath' | 'workItemsRequirementPathHint' | 'workItemsRequirementMaximum'
  | 'workItemsRequirementMaximumHint' | 'workItemsRequirementCreate' | 'workItemsRequirementCancel'
  | 'workItemsRequirementRecording' | 'workItemsRequirementRecorded' | 'workItemsRequirementStale'
  | 'workItemsRequirementRefused' | 'workItemsRequirementUncertain' | 'workItemsRequirementRequires'
  | 'workItemsRequirementUnavailable'
  | 'workItemsRepair' | 'workItemsDivergent' | 'workItemsLocations' | 'workItemsRelationParent'
  | 'workItemsRelationRequires' | 'workItemsRelationResolves' | 'workItemsRelationOther' | 'workItemsUnverified'
  | 'workItemsSubmitComment' | 'workItemsCommentStale' | 'workItemsCommentRecorded' | 'workItemsCommentRecording'
  | 'workItemsCommentRecovery' | 'workItemsCommentUncertain' | 'workItemsOrphanDraft' | 'workItemsCopyDraft'
  | 'workItemsCompare' | 'workItemsAncestor' | 'workItemsCurrent' | 'workItemsIncoming'
  | 'workItemsKeepCurrent' | 'workItemsTakeIncoming' | 'workItemsUnresolved' | 'workItemsFileAbsent'
  | 'workItemsPrepare' | 'workItemsCandidate' | 'workItemsNoConflicts' | 'workItemsPreviewGeometry'
  | 'workItemsPublishTask' | 'workItemsTaskPublished' | 'workItemsPublishScope' | 'workItemsCloseComparison'
  | 'workItemsDeliveryTarget' | 'workItemsDeliveryOpenInWindow' | 'workItemsDeliveryWindowUpdate'
  | 'workItemsDeliverySource' | 'workItemsDeliveryOpen' | 'workItemsDeliveryHeading' | 'workItemsDeliveryPrepare'
  | 'workItemsDeliveryFrozen' | 'workItemsDeliveryScope' | 'workItemsDeliveryConfirm' | 'workItemsDeliveryConfirmTo' | 'workItemsDeliveryRecorded'
  | 'workItemsActorYou' | 'workItemsActorAssistantForYou' | 'workItemsActorAnother' | 'workItemsActorAnAccount' | 'workItemsActorNotRecorded'
  | 'workItemsDeliveryBlocked' | 'workItemsDeliveryNoChanges'
  | 'workItemsDeliveryModels' | 'workItemsDeliveryValidated'
  | 'workItemsHistoryOpen' | 'workItemsHistoryClose' | 'workItemsHistoryScope'
  | 'workItemsHistoryBranch' | 'workItemsHistoryChoose' | 'workItemsHistoryReload' | 'workItemsHistoryInspect'
  | 'workItemsHistoryTargetsPending' | 'workItemsHistoryTargetsLimited' | 'workItemsHistoryTargetsUnavailable' | 'workItemsHistoryTargetsEmpty'
  | 'workItemsHistoryPending' | 'workItemsHistoryStale' | 'workItemsHistoryLimited' | 'workItemsHistoryIncomplete' | 'workItemsHistoryEmpty'
  | 'workItemsHistoryCommit' | 'workItemsHistoryPath' | 'workItemsHistoryActor' | 'workItemsHistoryTarget'
  | 'workItemsHistorySource' | 'workItemsHistoryCandidate' | 'workItemsHistoryDecision'
  | 'workItemsHistoryPresent' | 'workItemsHistoryAbsent' | 'workItemsHistoryUndone' | 'workItemsHistoryNotUndone'
  | 'workItemsPreviewUnavailable' | 'workItemsPreviewPending'
  | 'workItemsThirdOpen' | 'workItemsThirdImport' | 'workItemsThirdCancel' | 'workItemsThirdRunning'
  | 'workItemsThirdReady' | 'workItemsThirdFailed' | 'workItemsThirdRetained' | 'workItemsThirdChoice'
  | WorkItemsGoalString | WorkItemsDeliveryChangeString | WorkItemsSnapshotString | WorkItemsResultString
  | WorkItemsCopyString | WorkItemsContributionString | WorkItemsContributionFormString;

type WorkItemsSnapshotString = `workItemsSnapshot${'Open' | 'Heading' | 'Close' | 'Scope' | 'Commit' | 'Model' | 'Choose'
  | 'Path' | 'Picture' | 'Reading' | 'Building' | 'Ready' | 'Empty' | 'Stale' | 'Busy' | 'Limited' | 'Incomplete'
  | 'Unsupported' | 'Refused' | 'RequestLimit' | 'RenderFailed' | 'Definition' | 'Activity' | 'NoActivity' | 'Notices' | 'NoticesOverflow'
  | 'JsonBlobSize' | 'JsonParserLimit' | 'JsonUnreadable'}`;

type WorkItemsCopyString = `workItemsCopy${'Region' | 'EditingContribution' | 'EditingUnnamed' | 'EditingResult'
  | 'Detached' | 'Reading'}`;

type WorkItemsContributionString = `workItemsContribution${'Unnamed' | 'By' | 'InWindow' | 'Reading'}`;

type WorkItemsContributionFormString = `workItemsContribution${'Start' | 'Heading' | 'Label' | 'LabelHint'
  | 'Folder' | 'FolderHint' | 'Create' | 'Check' | 'Cancel' | 'Planning' | 'Starting' | 'Started' | 'Open' | 'Stale' | 'Refused'}`;

type WorkItemsDeliveryChangeString = `workItemsChange${'Undo' | 'Restore' | 'Close' | 'PreviewRestore' | 'ConfirmUndo'
  | 'ConfirmRestore' | 'UndoScope' | 'RestoreScope' | 'RestoreWriteScope' | 'Version' | 'ChooseVersion' | 'DeliveryVersion' | 'ParentVersion'
  | 'Path' | 'PathTooLong' | 'Tip' | 'Parents' | 'Parent' | 'Mainline' | 'ChooseMainline' | 'Exclusive' | 'Reading' | 'Ready' | 'Preparing'
  | 'Recorded' | 'Commit' | 'NoChange' | 'Conflict' | 'Stale' | 'Limited' | 'Refused' | 'Uncertain' | 'Checkout' | 'Detached'
  | 'CheckoutTip' | 'Paths' | 'Before' | 'After' | 'ActualSource' | 'WindowUpdate'}`;

type WorkItemsResultString = `workItemsResult${'Inspect' | 'Heading' | 'Close' | 'Scope' | 'Operation' | 'Undo' | 'Partial'
  | 'RestorePath' | 'RestoreVersion' | 'VersionDelivery' | 'VersionParent' | 'Parent' | 'Commit' | 'ChangedPaths'
  | 'Evidence' | 'EvidenceOverflow' | 'NoEvidence' | 'ActorNote' | 'DefinitionAbsent' | 'DefinitionAbsentRestore' | 'Definition' | 'Activity' | 'NoActivity'
  | 'CheckClaim' | 'ClosureClaim' | 'RecomputedPass' | 'RecomputedMiss' | 'RecomputedUnmeasured' | 'EvidenceStale' | 'EvidenceUnverified'
  | 'Reading' | 'Building' | 'Ready' | 'Empty' | 'Stale' | 'Busy' | 'Limited' | 'Incomplete' | 'Unsupported'
  | 'Refused' | 'RequestLimit' | 'RenderFailed' | 'Model' | 'Choose' | 'Path'}`;

type WorkItemsGoalString = `workItemsGoal${'Review' | 'Heading' | 'Close' | 'Confirm' | 'History' | 'HistoryHeading'
  | 'HistoryClose' | 'HistoryStale' | 'Reading' | 'Confirming' | 'HistoryReading' | 'Pass' | 'Miss' | 'Uncovered' | 'Stale' | 'Refused' | 'Recorded'
  | 'Uncertain' | 'HistoryEmpty' | 'HistoryFailed' | 'Scope' | 'Procedure' | 'Reference' | 'Tip' | 'Tree' | 'Actor'
  | 'ActorUnverified' | 'Model' | 'Requirement' | 'Blob' | 'Selection' | 'Method' | 'Version' | 'Units' | 'Measured'
  | 'Maximum' | 'Commit' | 'CheckPath' | 'ClosurePath' | 'HistoricalCheck' | 'Applicable' | 'NotApplicable'
  | 'Present' | 'Absent' | 'Refresh' | 'CurrentTip'}`;

export type WorkItemsThirdEditor = 'running' | 'ready' | 'failed';

/** One Work Items page error: the typed situation, the plain summary and next step, and the
 * original technical text behind the disclosure. */
export interface WorkItemsError {
  situation: 'busy' | 'foreign_changes' | 'git_missing' | 'git_too_old' | 'git_version_unknown' | 'not_recorded' | 'unrecorded_changes'
    | 'other_project_changes' | 'unfinished_project' | 'delivery_undone' | 'changed' | 'checkout_read'
    | 'project_unusable' | 'identity' | 'slow' | 'interrupted' | 'incomplete' | 'refused' | 'unknown';
  action: 'recover' | 'retry' | 'retry_read' | 'refresh' | 'record_now' | 'sign_in' | 'identity' | 'none';
  summary: string;
  next: string;
  details: string;
  refusal?: string;
}

/** The Work Items page's record status: the latest save adoption attempt for the open checkout. */
export type WorkItemsRecord = {
  fileOutcome?: 'saved' | 'unverified' | 'notSaved';
  versionOutcome?: 'notAttempted';
  fileSummary?: string;
  versionSummary?: string;
  /** Who recorded this result: the account id, or `agent … for …` for the Assistant. */
  actor?: string | null;
} & (
  | { status: 'recording'; path?: string | null }
  | { status: 'recorded'; path?: string | null; commit: string; shortCommit: string; warning?: WorkItemsError | null }
  | { status: 'recordedIncomplete'; path?: string | null; warning: WorkItemsError }
  | { status: 'unverified'; path?: string | null; reason: WorkItemsError }
  | { status: 'noChange' | 'superseded' | 'checkSettled'; path?: string | null }
  | { status: 'notRecorded'; path?: string | null; reason: WorkItemsError; retryable: boolean; identity: boolean }
);

/** The terminal result of one Work Items write, kept by the host across the design reload that
 * destroys the view state. `recorded` is success; the other outcomes keep their retry hold. */
export interface WorkItemsWriteNotice {
  root: string;
  title?: string;
  moreUnverified?: string;
  headline: string;
  summary: string;
  primaryAction: 'history' | 'recover' | null;
  operation: 'delivered' | 'delivery_undone' | 'file_restored';
  outcome: 'recorded' | 'uncertain' | 'needs_recovery';
  item: string;
  itemName?: string | null;
  paths: string[];
  file?: string | null;
  actor?: string | null;
  at: number;
  commit: string;
  receiptPath: string;
  target: string;
  error?: WorkItemsError | null;
}

/** The saved-changes banner: tracked modifications `record_current` may adopt, plus recovery notes. */
export interface WorkItemsUnrecorded {
  paths: string[];
  canRecord?: boolean;
  waitingForWriter?: boolean;
  manual: string[];
  inspect?: { path: string; base: string | null; current: string | null }[] | null;
  error?: WorkItemsError | null;
  /** A live or interrupted writer lock; staleness is decided natively, never by the page. */
  lock?: { pid: number | null; error: WorkItemsError | null } | null;
  /** Checked-out publications an interrupted recovery finished and/or restored. */
  recovered?: { completed: boolean; undone: boolean; notApplied?: boolean } | null;
  /** A recovery scan waiting for this checkout's save, record job or file load. */
  recoveryWait?: { waiting: boolean; canForce: boolean } | null;
  /** The native Recover action is running on a worker. */
  recoveryRunning?: boolean;
  /** Adoption archives a person can restore or keep, and unfinished deliveries to discard. */
  recoveryArchives?: { action: string; kind?: 'adoption' | 'publication'; files: { path: string; sha256: string }[];
    decisions: ('keep' | 'restore' | 'discard')[];
    manualOnly: boolean; manual?: { path: string; reason: string }[] }[] | null;
  keptArchive?: string | null;
  /** A differing current file waiting for explicit replacement confirmation. */
  restoreConfirm?: { action: string; path: string; currentSize: number | null; currentSha256: string | null;
    savedSize: number; savedSha256: string }[] | null;
  /** An unfinished delivery waiting for explicit discard confirmation. */
  discardConfirm?: { action: string; paths: string[] } | null;
}

export interface WorkItemsInbox {
  generation?: number;
  humanControlsReady?: boolean;
  /** A recorded choice's continuation did not start; the bound goal offers to continue. */
  continuationStalled?: boolean;
  /** The Assistant chat's turn, the state its header shows; a goal's `session` says whether it
   * is that goal's own turn. A hand-off's wait for its first turn is `running`. */
  assistantTurn?: 'running' | 'waitingForPerson' | 'idle';
  readOnly?: boolean;
  loaded: boolean;
  refreshing?: boolean;
  readNotice?: string | null;
  goals: WorkItemsGoalProgress[];
  requests: WorkItemsHumanRequest[];
  designs?: WorkItemsDesignChoice[];
  words?: WorkItemsRequestWords;
  lastResponse?: { item: string; goal?: string; operation?: string; submission?: string | null;
    option?: string | null; optionTitle?: string | null;
    error?: 'signIn' | 'changed' | 'busy' | 'unavailable' | 'refused' | null;
    skippedGoals?: string[] } | null;
}

export type WorkItemsRequestWords = Record<
  'confirm' | 'edit' | 'unlink' | 'unlinkConfirm' | 'carry' | 'review' | 'target' | 'open' | 'edited' | 'automatic' | 'manual' |
  'save' | 'cancel' | 'title' | 'description' | 'type' | 'design' | 'volume' | 'envelope' | 'units' |
  'axisX' | 'axisY' | 'axisZ' | 'recorded' | 'partial' | 'changed' | 'signIn' | 'busy' | 'unavailable' | 'refused' | 'uncertain' |
  'workItemsAcceptMain' | 'workItemsAcceptRedirected' | 'workItemsAcceptDestinationAmbiguous', string>;

export type RequestConstraint = { kind: 'manual' } | { kind: 'volume'; design: string; max_mm3: number } |
  { kind: 'envelope'; design: string; max_mm: [number, number, number] };

export interface WorkItemsHumanRequest {
  goal: string; item: string; seen?: string; answerable?: boolean;
  kind: 'confirm' | 'choose' | 'setTarget' | 'carry'; title: string; description?: string;
  source?: { quote?: string; path?: string; locator?: string } | null;
  constraint?: RequestConstraint | null;
  edited?: boolean;
  alternatives?: { id: string; title: string; note: string }[];
}

export interface WorkItemsDecision {
  id: string;
  goal: string;
  title: string;
  description: string;
  loading?: boolean;
  busy?: boolean;
  choosing?: boolean;
  current?: boolean;
  readOnly?: boolean;
  error?: string | null;
  options: {
    id: string;
    title: string;
    note?: string;
    ready: boolean;
    requirementChanged?: boolean;
    canPreview: boolean;
    picture?: string | null;
    checks: { title?: string | null; verdict: GoalVerdict | 'requirement_changed'; waiver: boolean; measured?: number | null; extents?: number[] | null }[];
  }[];
  preview?: { option: string; title: string; picture?: string | null } | null;
}

export type WorkItemsHumanAnswer =
  | { kind: 'confirm' | 'carry' }
  | { kind: 'edit'; title: string; constraint: RequestConstraint }
  | { kind: 'unlink'; goalSeen: string }
  | { kind: 'choose'; alternative: string; reason: string }
  | { kind: 'setTarget'; name: string };

type GoalVerdict = 'pending' | 'pass' | 'miss' | 'waived' | 'uncovered' | 'unknown';

export type WorkItemsDestination = {
  main?: boolean; designName?: string | null; updatedAt?: string | null; updatedBy?: string | null;
};

export type WorkItemsDelivered = {
  commit: string; path: string; target: string; tip: string; designName?: string | null;
  designPath?: string | null;
  evidence?: { reviewer: string; rows: {
    title: string; kind: 'measured' | 'waived' | 'accepted' | 'unchecked' | 'unavailable';
    measured?: number | null; extents?: number[] | null; actor?: string | null; reason?: string | null;
  }[] } | null;
};

export interface WorkItemsGoalProgress {
  goal: string;
  seen?: string;
  title: string;
  description: string;
  designName?: string | null;
  designPath?: string | null;
  session?: number | null;
  assistantAvailable?: boolean;
  currentTicket?: string | null;
  editingHere?: boolean;
  legacy?: boolean;
  readOnly?: boolean;
  scanLayout?: { outcome?: 'closed' | 'delivered' | 'undone' | 'returned' | null; allTasksIntegrated: boolean;
    passed?: number; waived?: number; integrated?: number; acceptanceReady?: boolean; assistantClosureReady?: boolean };
  unknown?: boolean;
  satisfied: boolean;
  acceptanceReady: boolean;
  assistantClosureReady: boolean;
  requirements: {
    item: string; seen?: string | null; title: string; description?: string; verdict: GoalVerdict; confirmed?: boolean | null;
    measured?: number | null; extentsMm?: number[] | null;
    constraint?: RequestConstraint | null;
    source?: { quote?: string } | null;
  }[];
  tasks: { item: string; title: string; integrated: boolean }[];
  target?: { name: string; tip?: string; destination?: WorkItemsDestination } | null;
  targetChoices?: { name: string; main?: boolean; destination?: WorkItemsDestination }[];
  outcome?: { kind: 'closed' | 'delivered' | 'undone' | 'returned'; actor?: string | null; at?: string | null;
    destination?: string | null; delivery?: WorkItemsDelivered | null } | null;
}

interface WorkItemLocation { reference: string; tip: string; error: WorkItemsError | null }

export interface WorkItemDefinitionPin { reference: string; tip: string }
export interface WorkItemsGoalCheck {
  inputs: { paths: { path: string; blob: string }[]; requirements: { id: string; blob: string }[];
    selection: unknown; method: string; version: string; units: string };
  measured?: number;
  uncovered: string[];
  result: 'pass' | 'miss' | 'not_checked' | 'manual';
}
export interface WorkItemsGoalReview extends WorkItemDefinitionPin {
  id: string; context: string; item: string; actor: string; tree: string;
  check: WorkItemsGoalCheck | null; maxMm3: number | null; canConfirm: boolean; reasons: string[];
}
export interface WorkItemsGoalReceipt { reference: string; commit: string; checkPath: string; closurePath: string }
export interface WorkItemsGoalUncertain { receipt: WorkItemsGoalReceipt; error: WorkItemsError }
export interface WorkItemsGoalClosure extends Omit<WorkItemsGoalReceipt, 'reference'> {
  candidate: string; tree: string; actor: string; actorProvenance: 'reported_unverified';
  check: WorkItemsGoalCheck; maxMm3: number; present: boolean; applicable: boolean;
}
type WorkItemsGoalRequest = { request: string; context: string; item: string; tip: string };
export type WorkItemsAcceptanceReview = {
  id: string; item: string; tip: string; title: string; designName?: string; mainDestination?: boolean;
  destination?: WorkItemsDestination;
  destinationTip?: string; picture?: string; canAccept: boolean;
  rows: { id: string; title: string; description?: string; sourceQuote?: string; verdict: string; manual: boolean;
    measured?: number; units?: string; extents?: number[] }[];
};
export type WorkItemsGoalReply = WorkItemsGoalRequest & {
  operation: 'review' | 'confirm' | 'history' | 'accept_review' | 'accept_deliver' | 'accept_later' | 'accept_decline';
} & (
  | { status: 'pending' | 'stale' }
  | { status: 'failed'; error: WorkItemsError }
  | { status: 'ready'; review: WorkItemsGoalReview; stale?: boolean }
  | { status: 'history'; closures: WorkItemsGoalClosure[] }
  | { status: 'acceptance_ready'; review: WorkItemsAcceptanceReview }
  | { status: 'acceptance_result'; result: WorkItemsDeliveryResult; handed_back?: boolean }
  | { status: 'publication'; publication: { status: 'recorded'; receipt: WorkItemsGoalReceipt }
      | ({ status: 'uncertain' } & WorkItemsGoalUncertain)
      | { status: 'refused'; error: WorkItemsError; identity: boolean } | { status: 'stale' } }
);
export type WorkItemsCameraMotion = { mode: 'orbit' | 'pan' | 'zoom' | 'reset'; dx: number; dy: number };

type WorkItemsGoalAction = WorkItemsGoalRequest & { page: string } & (
  | { type: 'ticket_work_items_goal_review' | 'ticket_work_items_goal_history' | 'ticket_work_items_goal_close'
      | 'ticket_work_items_goal_accept_review' }
  | { type: 'ticket_work_items_goal_confirm'; tree: string; review: string }
  | { type: 'ticket_work_items_accept_deliver' | 'ticket_work_items_accept_later'; review: string; checked: string[] }
  | { type: 'ticket_work_items_accept_decline'; review: string; reason: string }
  | { type: 'ticket_work_items_goal_acceptance_camera'; review: string; motion: WorkItemsCameraMotion }
);

export type WorkItemsDeliveryChange =
  | { operation: 'undo' }
  | { operation: 'restore'; version: 'delivery' | 'target_parent'; path: string };
interface WorkItemsDeliveryFile { mode: string; object: string }
export type WorkItemsDeliveryPreview = WorkItemsDeliveryChange & {
  id: string; context: string; item: string; generation: string; target: string; tip: string; commit: string;
  receiptPath: string; actor: string; parents: { number: number; commit: string }[]; sourceCommit: string | null;
  checkoutRef: string | null; checkoutTip: string;
  paths: { path: string; before: WorkItemsDeliveryFile | null; after: WorkItemsDeliveryFile | null }[];
};
export type WorkItemsDeliveryHold = { target: string; commit: string; error: WorkItemsError };
export type WorkItemsDeliveryResult =
  | { status: 'recorded'; target: string; commit: string }
  | { status: 'no_change' | 'stale' | 'limited' }
  | { status: 'conflict'; paths: string[] }
  | { status: 'refused'; error: WorkItemsError; identity: boolean }
  | ({ status: 'uncertain' } & WorkItemsDeliveryHold)
  | ({ status: 'recorded_needs_recovery'; error: WorkItemsError } & WorkItemsDeliveryHold);
export type WorkItemsDeliveryChangeReply = WorkItemsGoalRequest & { operation: 'delivery_preview' | 'delivery_confirm' } & (
  | { status: 'pending' }
  | { status: 'failed'; error: WorkItemsError }
  | { status: 'delivery_ready'; review: WorkItemsDeliveryPreview }
  | { status: 'delivery_result'; result: WorkItemsDeliveryResult }
);
type WorkItemsDeliveryChangeAction = WorkItemsGoalRequest & { page: string } & (
  | { type: 'ticket_work_items_delivery_change_preview'; generation: string; target: string; commit: string;
      receiptPath: string; change: WorkItemsDeliveryChange }
  | { type: 'ticket_work_items_delivery_change_confirm'; review: string; mainline?: 1; exclusive: true }
  | { type: 'ticket_work_items_delivery_change_close' }
);
export type DeliveredSnapshotPin = { id: string; context: string; generation: string; item: string; commit: string; receiptPath: string };
export type DeliveredResultRequest = {
  id: string; context: string; generation: string; item: string; target: string; receiptPath: string;
  parent: string; commit: string;
} & ({ operation: 'undo' } | { operation: 'restore'; version: 'delivery' | 'target_parent'; path: string });
export type DeliveredModel = { path: string; mode: string; object: string };
type DeliveredSnapshotError = { status: 'stale' | 'busy' } |
  { status: 'limited' | 'incomplete' | 'unsupported' | 'refused'; error: WorkItemsError };
export type DeliveredSnapshotRefusal = { page: string; request: string; kind?: 'snapshot' | 'result'; snapshot: string | null } &
  (DeliveredSnapshotError | { status: 'request_limit' });
type DeliveredModelPin = { id: string; model: DeliveredModel } & (
  { snapshot: DeliveredSnapshotPin } | { result: DeliveredResultRequest });
type DeliveredModelReply = { request: string; pin: DeliveredModelPin } & (
  | { status: 'pending' }
  | { status: 'ready'; png: string }
  | { status: 'render_failed'; error: WorkItemsError }
  | DeliveredSnapshotError
);
interface DeliveredSnapshotView {
  request: DeliveredSnapshotPin;
  definition: NonNullable<NonNullable<WorkItemsSnapshot['detail']>['definition']>;
  activity: { path: string; event: { type: string; actor: string; text?: string } }[];
  models: DeliveredModel[];
  notices: { path: string; status: 'limited' | 'unclassified'; reason: 'json_blob_size' | 'json_parser_limit' | 'json_unreadable' }[];
  noticesOverflow: boolean;
}
export type DeliveredResultApplicability =
  | { status: 'locally_recomputed'; check: WorkItemsGoalCheck }
  | { status: 'stale'; reasons: string[] }
  | { status: 'reported_unverified'; reasons: string[] };
export interface DeliveredResultEvidence {
  path: string;
  kind: string;
  actor: string;
  actorProvenance: 'reported_unverified';
  candidate: string | null;
  requirement: string | null;
  applicability: DeliveredResultApplicability;
}
export type DeliveredResultHeader = ({ operation: 'undo' } | { operation: 'restore'; version: 'delivery' | 'target_parent'; path: string })
  & { partial: boolean; parent: string; commit: string; paths: string[] };
export interface DeliveredResultView {
  request: DeliveredResultRequest;
  header: DeliveredResultHeader;
  definition: DeliveredSnapshotView['definition'] | null;
  activity: DeliveredSnapshotView['activity'];
  models: DeliveredModel[];
  notices: DeliveredSnapshotView['notices'];
  noticesOverflow: boolean;
  evidence: DeliveredResultEvidence[];
  evidenceOverflow: boolean;
}
export type DeliveredSnapshotReply = { page: string; request: string; kind?: 'snapshot'; model?: DeliveredModelReply | null } & (
  | { status: 'pending'; pin: DeliveredSnapshotPin }
  | { status: 'ready'; view: DeliveredSnapshotView }
  | DeliveredSnapshotError
);
export type DeliveredResultReply = { page: string; request: string; kind: 'result'; model?: DeliveredModelReply | null } & (
  | { status: 'pending'; pin: DeliveredResultRequest }
  | { status: 'ready'; view: DeliveredResultView }
  | DeliveredSnapshotError
);
export type DeliveredViewReply = DeliveredSnapshotReply | DeliveredResultReply;
type DeliveredSnapshotAction = { page: string; context: string } & (
  | ({ type: 'ticket_work_items_snapshot_open'; request: string } & Omit<DeliveredSnapshotPin, 'id' | 'context'>)
  | { type: 'ticket_work_items_snapshot_model'; request: string; snapshot: string; path: string }
  | { type: 'ticket_work_items_snapshot_close'; snapshot: string }
  | { type: 'ticket_work_items_snapshot_camera'; snapshot: string; model: string; motion: WorkItemsCameraMotion }
);
type DeliveredResultAction = { page: string; context: string } & (
  | { type: 'ticket_work_items_result_open'; request: string; generation: string; commit: string }
  | { type: 'ticket_work_items_result_model'; request: string; result: string; path: string }
  | { type: 'ticket_work_items_result_close'; result: string }
);
type WorkItemsHistoryRequest = { context: string; item: string; generation: string };
export type WorkItemsHistoryTargets =
  | { status: 'idle' | 'empty' | 'limited' | 'unavailable' }
  | ({ status: 'pending' } & WorkItemsHistoryRequest)
  | { status: 'ready'; branches: WorkItemDefinitionPin[] };
export interface WorkItemsHistoryReceipt {
  commit: string;
  path: string;
  actor: string;
  recordedAt?: string | null;
  actorProvenance: 'reported_unverified';
  target: string;
  source: string;
  candidate: string;
  decision: string | null;
  present: boolean;
  undone: boolean;
  /** Who undid this delivery and when, read from the recorded undo commit. */
  undoneActor?: string | null;
  undoneAt?: string | null;
}
export type WorkItemsHistory = WorkItemsHistoryRequest & { target: string; tip: string } & (
  | { status: 'pending' | 'stale' | 'limited' | 'incomplete' | 'empty' }
  | { status: 'receipts'; receipts: WorkItemsHistoryReceipt[] }
);
export type WorkItemDefinitionKind = 'goal' | 'ticket' | 'requirement' | 'decision';
interface WorkItemDefinitionText { title: string; description: string }
interface WorkItemPublication { item: string; reference: string; commit: string; actor?: string | null }
export type WorkItemDefinitionReceipt = { request: string; operation: 'create' | 'edit' } & (
  | { status: 'unverified'; error: WorkItemsError }
  | { status: 'absent' }
  | { status: 'partial'; recorded: string[] }
  | ({ status: 'recorded' } & WorkItemPublication)
  | ({ status: 'uncertain'; error: WorkItemsError } & WorkItemPublication)
  | { status: 'stale' }
  | { status: 'refused'; error: WorkItemsError; identity: boolean }
);

/** One goal's typed volume requirement write: the same receipt protocol as a definition. */
export type WorkItemRequirementReceipt = { request: string } & (
  | { status: 'recorded'; item: string; requirement: string; reference: string; commit: string }
  | { status: 'uncertain'; item: string; requirement: string; reference: string; commit: string; error: WorkItemsError }
  | { status: 'stale' }
  | { status: 'refused'; error: WorkItemsError; identity: boolean }
);

/** A contribution row: the person label and latest author travel with the branch. */
export interface WorkItemsContribution {
  reference: string;
  tip: string;
  label: string | null;
  author: string | null;
  /** Git registers a worktree for this branch whose folder and design exist. */
  open: boolean;
}

/** The copy this window has open, independent of the selected Work Item. */
export interface WorkItemsCheckout {
  root: string;
  branch: string | null;
  head: string;
  kind: 'contribution' | 'task' | 'other' | 'detached';
  item: string | null;
  key: string | null;
  contribution: string | null;
  label: string | null;
}

/** A validated, read-only contribution proposal. */
export interface WorkItemsContributionPlan {
  item: string;
  key: string | null;
  taskRef: string;
  taskTip: string;
  label: string;
  directory: string;
  reference: string;
}

export type WorkItemsContributionPlanReply = { request: string; item: string } & (
  | { status: 'pending' }
  | { status: 'ready'; plan: WorkItemsContributionPlan }
  | { status: 'stale' }
  | { status: 'refused'; error: WorkItemsError; identity: boolean }
);

/** The branch, start commit and normal project checkout a start created. */
export interface WorkItemsContributionStarted {
  reference: string;
  startCommit: string;
  directory: string;
  design: string;
}

export type WorkItemsContributionReply = { request: string; item: string } & (
  | { status: 'pending' }
  | { status: 'started' } & WorkItemsContributionStarted
  | { status: 'stale' }
  | { status: 'refused'; error: WorkItemsError; identity: boolean }
);

export interface WorkItemsSnapshot {
  readVersion?: number;
  context: string;
  /** The project is a Git repository without a commit yet: its baseline is missing. */
  baselineMissing?: boolean;
  items: { id: string; key: string | null; title: string | null; kind: string | null; divergent: boolean; locations: WorkItemLocation[] }[];
  detail: {
    id: string;
    editTarget?: WorkItemDefinitionPin | null;
    requirementModels?: string[];
    requirementError?: WorkItemsError | null;
    volumeRequirement?: { id: string; title: string; path: string; maxMm3: number } | null;
    definition: { id: string; key?: string; title: string; description?: string; kind: string; links?: { rel: string; id: string }[];
      volume_limit?: { path: string; max_mm3: number } } | null;
    events: { type: string; actor: string; text?: string; provenance?: string; recordedAt?: string }[];
    locations: WorkItemLocation[];
    contributions?: WorkItemsContribution[];
    integrations?: { id: string; source: string; sourceTip: string; target: string; targetTip: string; current: boolean; snapshot: string }[];
    /** Why the saved-comparison scan failed; the page shows a read-only retry notice. */
    integrationsError?: WorkItemsError | null;
    /** The contribution scan is still on a worker; known rows may stay but are not current. */
    contributionsPending?: boolean;
    /** Why the scan failed or reached its read budget; the page shows a read-only retry notice. */
    contributionsError?: WorkItemsError | null;
    deliveryTargets?: { reference: string; tip: string; open?: boolean; destination?: WorkItemsDestination | null }[];
    historyTargets?: WorkItemsHistoryTargets;
    /** A failed optional probe; the definition, pin and locations stay usable. */
    probeError?: WorkItemsError | null;
    error: WorkItemsError | null;
  } | null;
  error: WorkItemsError | null;
  createBase?: WorkItemDefinitionPin | null;
  definitionAdmissionError?: WorkItemsError | null;
  definitionReceipt?: WorkItemDefinitionReceipt | null;
  requirementReceipt?: WorkItemRequirementReceipt | null;
  comparison?: WorkItemsComparison | null;
  comparisonError?: WorkItemsError | null;
  /** The same refusal is a missing Git author identity; the page offers the one identity form. */
  comparisonIdentity?: boolean;
  history?: WorkItemsHistory | null;
  checkout?: WorkItemsCheckout | null;
  /** The open copy's header read is still on a worker. */
  checkoutPending?: boolean;
  /** Why the header read failed or reached its read budget. */
  checkoutError?: WorkItemsError | null;
  comment?: ({ request: string; item?: string } & (
    | { status: 'recorded'; commit: string; needs_recovery: boolean }
    | { status: 'stale' }
    | { status: 'refused'; error: WorkItemsError; identity: boolean }
    | { status: 'uncertain'; error: WorkItemsError }
  )) | null;
}

export interface WorkItemsComparison {
  id: string;
  sourceRef: string;
  sourceTip: string;
  sourceAuthor: string | null;
  targetRef: string;
  targetTip: string;
  targetAuthor: string | null;
  base: string;
  conflicts: { path: string; stages: { stage: number; mode: string; object: string; canPreview: boolean | null }[]; choice: 'current' | 'incoming' | 'third' | null }[];
  choicesLocked: boolean;
  preview?: { path: string; stage: number; revision: string; object: string; png: string } | null;
  previewPending?: boolean;
  previewError?: WorkItemsError | null;
  candidate: { commit: string; tree: string; files?: WorkItemsReviewFile[] | null; models?: WorkItemsReviewFile[] | null } | null;
  published?: boolean;
  formalDelivery?: boolean;
  delivery?: { commit: string; receipt: string } | null;
  deliveryBlocked?: boolean;
}

interface WorkItemsReviewFile { path: string; mode: string; object: string | null; canPreview: boolean }

type WorkItemsHistoryAsk =
  | { type: 'ticket_work_items_history_targets'; context: string; item: string }
  | { type: 'ticket_work_items_history_read'; context: string; item: string; target: string; tip: string };

export type WorkItemsComparisonOpen =
  | { type: 'ticket_work_items_compare'; context: string; source: string; tip: string; updateGoal?: boolean }
  | { type: 'ticket_work_items_compare'; context: string; checkpoint: string; abandon?: boolean }
  | { type: 'ticket_work_items_delivery_open'; context: string; target: string; targetTip: string };

type WorkItemsNavigation =
  | { type: 'ticket_work_items_create_project' }
  | { type: 'ticket_work_items_return_to_main'; context: string };

type WorkItemsSetDestination = { type: 'ticket_work_items_set_destination'; context: string; generation: number; goal: string; seen: string; name: string; redirect?: boolean };

export type WorkItemsDesignChoice = { path: string; name: string };
/** A stopped handoff whose request still exists: the page can reopen the form and finish it. */
/** One requirement of a hand-off: plain text a person checks, or text with the limit the app measures. */
export type WorkItemsHandoffRequirement = string | { text: string; constraint: RequestConstraint };
export type WorkItemsPendingHandoff = {
  request: string; partial: boolean; description: string; design: string;
  requirements: WorkItemsHandoffRequirement[]; extract: boolean;
};
export type WorkItemsRequirementWriteReceipt = {
  request: string; status: 'saved' | 'carryNeeded' | 'uncertain'; details?: string | null;
};
type WorkItemsRequirementConstraint = { kind: 'manual' } | { kind: 'volume'; path: string; max_mm3: number };
export type WorkItemsRequirementChange =
  | { operation: 'create'; goal: string; seen: string; title: string; constraint: WorkItemsRequirementConstraint }
  | { operation: 'edit'; item: string; seen: string; title: string; constraint?: WorkItemsRequirementConstraint };
type WorkItemsPanelRecord = (
  | { type: 'ticket_work_items_delegate_goal_check'; context: string; request: string }
  | { type: 'ticket_work_items_delegate_goal'; draft: { description: string; design: string; requirements: WorkItemsHandoffRequirement[]; extract: boolean } }
  | { type: 'ticket_work_items_requirement_write'; draft: WorkItemsRequirementChange }
) & { request: string; context: string };
type WorkItemsOpenAssistant = { type: 'ticket_work_items_resume_goal'; context: string; generation: number; goal: string; seen: string; afterUndo?: true };
type WorkItemsContinueGoal = { type: 'ticket_work_items_continue_goal'; context: string; goal: string; open?: boolean; conflict?: boolean };
type WorkItemsRequestAction = (
  | { type: 'ticket_work_items_request_open' }
  | { type: 'ticket_work_items_request_respond'; response: WorkItemsHumanAnswer }
) & { context?: string; activation?: string; submission?: string; generation: number; goal: string; item: string; seen: string };
type WorkItemsDecisionAction = (
  | { type: 'ticket_work_items_decision_close' }
  | { type: 'ticket_work_items_decision_choose'; option: string; reason: string }
  | { type: 'ticket_work_items_decision_choose'; none: true; reason: string }
  | { type: 'ticket_work_items_preview_open' | 'ticket_work_items_preview_close' | 'ticket_work_items_preview_reset'; option: string }
  | { type: 'ticket_work_items_preview_orbit' | 'ticket_work_items_preview_pan'; option: string; dx: number; dy: number }
  | { type: 'ticket_work_items_preview_zoom'; option: string; dy: number }
) & { context: string; review: string };

type WorkItemsReviewOpen = { type: 'ticket_work_items_review_open'; open: boolean };
type WorkItemsPanelAction = (
  | WorkItemsHistoryAsk | WorkItemsComparisonOpen | WorkItemsGoalAction | WorkItemsDeliveryChangeAction | WorkItemsNavigation
  | WorkItemsSetDestination | WorkItemsPanelRecord | WorkItemsOpenAssistant | WorkItemsContinueGoal | WorkItemsReviewOpen | WorkItemsRequestAction | WorkItemsDecisionAction
  | { type: 'ticket_work_items_open_connections' }
  | DeliveredSnapshotAction | DeliveredResultAction
  | { type: 'ticket_work_items_history_close'; context: string }
  | { type: 'ticket_work_items_open'; context: string; id: string }
  | { type: 'ticket_work_items_refresh' | 'ticket_work_items_close'; context: string }
  | { type: 'ticket_work_items_read_retry'; context: string; comparison: string }
  | { type: 'ticket_work_items_create'; context: string; request: string; draft: WorkItemDefinitionText & { base: WorkItemDefinitionPin; kind: WorkItemDefinitionKind } }
  | { type: 'ticket_work_items_edit'; context: string; request: string; draft: WorkItemDefinitionText & { item: string; target: WorkItemDefinitionPin } }
  | { type: 'ticket_work_items_comment'; context: string; id: string; tip: string; request: string; text: string }
  | { type: 'ticket_work_items_compare_choose'; context: string; comparison: string; path: string; choice: 'current' | 'incoming' }
  | { type: 'ticket_work_items_compare_preview'; context: string; comparison: string; path: string; stage: number }
  | { type: 'ticket_work_items_compare_publish'; context: string; comparison: string; candidate: string }
  | { type: 'ticket_work_items_delivery_confirm'; context: string; comparison: string; targetTip: string; tree: string }
  | { type: 'ticket_work_items_third_open'; context: string; comparison: string; path: string; stage: number }
  | { type: 'ticket_work_items_third_import' | 'ticket_work_items_third_cancel'; context: string; comparison: string }
  | { type: 'ticket_work_items_compare_prepare'; context: string; comparison: string }
  | { type: 'ticket_work_items_compare_cancel'; context: string; comparison: string; keepSaved?: boolean }
  | { type: 'ticket_work_items_contribution_plan'; context: string; item: string; label: string; directory?: string; request: string; page: string }
  | { type: 'ticket_work_items_contribution_start'; context: string; item: string; label: string; directory: string; tip: string; request: string; page: string }
  | { type: 'ticket_work_items_contribution_open'; context: string; item: string; request?: string; reference?: string; page: string }
  /** Record routes accept only the signed-in native host (the `workItemsCanComment` rule); they are IPC names, never Engine commands. */
  | { type: 'ticket_work_items_record_retry' | 'ticket_work_items_record_now' | 'ticket_work_items_record_inspect'
      | 'ticket_work_items_lock_recover' | 'ticket_work_items_identity'; context: string }
  /** Local dismissal of the open project's terminal write result; it is not a write or a recovery. */
  | { type: 'ticket_work_items_notice_dismiss'; context: string; root: string; commit: string; at: number }
) & { ask?: number };

export interface TicketsState {
  workItemsInbox?: WorkItemsInbox;
  workItemsDelegationDesigns?: WorkItemsDesignChoice[];
  workItemsRequirementWrite?: WorkItemsRequirementWriteReceipt | null;
  workItemsHandoffNotice?: string | null;
  /** The one action the hand-off notice offers: opening the Assistant's Connections view. */
  workItemsHandoffAction?: 'open_connections' | null;
  /** The live hand-off attempt the page's auto-open must name, if one is running. */
  workItemsHandoffAttempt?: string | null;
  workItemsDelegatedDefinitionPending?: WorkItemsPendingHandoff | null;
  workItemsDecision?: WorkItemsDecision | null;
  workItemsCanReturnToMain?: boolean;
  view: 'tickets';
  dark: boolean;
  /** The app's language, for dates and times in the person's own form. */
  language: string;
  strings: Record<TicketStringKey, string>;
  /** The open design is in a project folder: without one there is nowhere to keep tickets. */
  project: boolean;
  /** The project is known but has no repository at its root yet. */
  workItemsSetup?: boolean;
  workItemsSetupError?: WorkItemsError | null;
  workItems?: WorkItemsSnapshot;
  workItemsContext?: string;
  workItemsCanComment?: boolean;
  workItemsOwned?: boolean;
  workItemsOwnerReason?: string | null;
  /** The app's own actor labels for the signed-in account, or null signed out: recorded
   * actors are opaque account ids and are only ever shown through these labels. */
  workItemsSelfActor?: { human: string; agent: string | null } | null;
  /** Live host account state, shared by both Tickets surfaces. */
  ticketPanelReadOnly?: boolean;
  ticketActivation?: string;
  ticketWriteRefusals?: TicketWriteRefusal[];
  /** This build shows the title-bar account entry, so a page Sign in action can lead there. */
  workItemsAccountEntry?: boolean;
  /** The last saved-design record job, when it belongs to the open checkout. */
  workItemsRecord?: WorkItemsRecord | null;
  /** Saved tracked changes left in the checkout without a record. */
  workItemsUnrecorded?: WorkItemsUnrecorded | null;
  /** The open project's last terminal write result, above the list/detail until dismissed or
   * replaced. A project never shows another project's result. */
  workItemsNotice?: WorkItemsWriteNotice | null;
  workItemsAdditionalNotices?: WorkItemsWriteNotice[];
  workItemsRecordedNotice?: WorkItemsWriteNotice | null;
  workItemsHistoryBusy?: boolean;
  workItemsGoalPage?: string | null;
  workItemsGoalBusy?: boolean;
  workItemsGoal?: WorkItemsGoalReply | null;
  workItemsMainDeliveryTarget?: string | null;
  workItemsGoalUncertain?: WorkItemsGoalUncertain | null;
  /** The page generation for contribution plan/start/open. */
  workItemsContributionPage?: string | null;
  workItemsContributionPlan?: WorkItemsContributionPlanReply | null;
  workItemsContribution?: WorkItemsContributionReply | null;
  workItemsContributionOpenError?: WorkItemsError | null;
  workItemsDeliveryChange?: WorkItemsDeliveryChangeReply | null;
  workItemsDeliveryHold?: WorkItemsDeliveryHold | null;
  workItemsSnapshot?: DeliveredViewReply | null;
  workItemsSnapshotRefusals?: DeliveredSnapshotRefusal[];
  workItemsSnapshotRefusalOverflow?: boolean;
  workItemsSnapshotBusy?: boolean;
  workItemsThirdEditor?: WorkItemsThirdEditor | null;
  workItemsThirdBusy?: boolean;
  workItemsThirdRetained?: string | null;
  tickets: Ticket[];
  /** The ticket whose page is open, and its record, oldest first. */
  selected: string | null;
  record: TicketEvent[];
  /** The project's goals; the goal whose page is open (never with a ticket's) and its record. */
  goals?: Goal[];
  goal?: string | null;
  goalRecord?: TicketEvent[];
  /** The ticket the Assistant takes next, while it works one. */
  next?: string | null;
  /** Why a step was refused, in the store's words. */
  error: string | null;
  /** The same refusal as a kind the page says in the person's words; absent for any other. */
  refusal?:
    | { kind: 'stale'; id: string }
    | { kind: 'subs'; ids: string[] }
    | { kind: 'waits'; ids: string[] }
    | { kind: 'busy'; id: string }
    | { kind: 'offline' }
    | { kind: 'sign_in_to_make_changes' }
    | null;
  /** The open ticket or goal is shown large over the window: the app has widened this view to the window. */
  expanded?: boolean;
  /** A part picked in the 3D view or the tree: the list shows only the tickets that bear on it. */
  filter?: TicketPart | null;
  /** The parts selected in the model now: a new ticket starts with them. */
  selection?: TicketPart[];
  /** Files the app has taken into the project's `attachments/` for the ticket being created. */
  adding?: TicketAttachment[];
  /** Files taken in for the comment being written on the open ticket; they go with it when it is sent. */
  commenting?: TicketAttachment[];
  /** An agent is connected, so the Assistant can take a ticket. */
  assistant?: boolean;
  /** The view's latest requests as the host answered them: the host's count, the page's own number (`ask`) and whether the step was taken. Several: the page may send more than one between two states. */
  answered?: { n: number; ask: number | null; ok: boolean }[];
}

export interface TicketWriteRefusal {
  type: 'ticket_work_items_comment' | 'ticket_work_items_create' | 'ticket_work_items_edit' | 'ticket_work_items_requirement_add';
  context: string;
  request: string;
  code: 'sign_in_to_make_changes' | 'stale_session';
}

export function ticketWriteRefusal(refusals: TicketWriteRefusal[] | undefined, type: TicketWriteRefusal['type'],
  context: string, request: string | null, words: TicketsState['strings']): WorkItemsError | null {
  const refusal = refusals?.find(reply => reply.context === context && reply.type === type && reply.request === request);
  if (!refusal) return null;
  const summary = refusal.code === 'stale_session' ? words.ticketsProjectChanged : words.ticketsSignInToChange;
  return { situation: 'refused', action: 'none', summary, next: '', details: '' };
}

/** What the host pushes: the Assistant's state, or the tickets view's. */
export type PageState = AssistantState | TicketsState;

/**
 * The tickets view's requests; the host (crates/ui-egui/src/tickets.rs, `act`) has an arm for each
 * name, a test keeps the two equal, and the store checks each step against the ticket's state and
 * `revision`. `ticket_confirm` accepts a draft (`with_subs`: its draft sub-tickets too, the
 * default), `ticket_start` hands a ticket to the Assistant. `ask`: the page's own number, which the
 * host answers in `answered`.
 */
export type TicketAction = (
  | { type: 'ticket_open' | 'ticket_goal_open'; id: string }
  | { type: 'ticket_close' }
  | { type: 'ticket_start' | 'ticket_done' | 'ticket_delete' | 'ticket_purge'; id: string; revision: number }
  | { type: 'ticket_confirm'; id: string; revision: number; with_subs?: boolean }
  /** Only the fields that change; the others stay as they are. */
  | { type: 'ticket_edit'; id: string; revision: number; title?: string; text?: string; requirements?: string[] }
  | { type: 'ticket_create'; title: string; text: string; requirements: string[]; parts: TicketPart[]; attachments: string[]; parent: string | null }
  | { type: 'ticket_decline' | 'ticket_work_myself' | 'ticket_assign_parts'; id: string; revision: number }
  /** `reason`: why, when a person moves it back; optional. */
  | { type: 'ticket_set_state'; id: string; revision: number; to: TicketStateName; reason?: string }
  /** Set aside as no longer needed, with the reason (required); restorable. */
  | { type: 'ticket_void'; id: string; revision: number; reason: string }
  /** A comment: a person's text on the ticket, and the files taken in for it, in its record; it cannot be changed once sent. */
  | { type: 'ticket_comment'; id: string; text: string; attachments: string[] }
  /** A file for the comment being written: the app asks for one, or (`view`) takes a picture of the 3D view as it is now. */
  | { type: 'ticket_comment_attach'; id: string; view: boolean }
  | { type: 'ticket_waits'; id: string; revision: number; waits: string[] }
  /** `ticket_restore` brings back a void or a deleted ticket; `ticket_expand` opens a ticket or a goal large. */
  | { type: 'ticket_restore' | 'ticket_expand' | 'ticket_show_parts'; id: string }
  /** `id`: the ticket a file goes to, null for the one being created; the app asks for the file. */
  | { type: 'ticket_attach'; id: string | null }
  /** A picture opens in the app's viewer, any other file in the system's program for it. */
  | { type: 'ticket_attachment'; path: string }
  | { type: 'ticket_collapse' | 'ticket_filter_clear' | 'ticket_ask_draft' | 'ticket_run_all' }
  /** A goal set aside with the reason, or brought back. */
  | { type: 'ticket_goal_void'; id: string; reason: string }
  | { type: 'ticket_goal_restore'; id: string }
  /** The person's words for a closed goal's next round: the app asks the Assistant to open it and work it. */
  | { type: 'ticket_goal_round'; id: string; words: string }
) & { ask?: number };

declare global {
  interface Window {
    ipc?: { postMessage(message: string): void };
    __assistantHost?: { state(next: PageState): void };
    /** The Tickets page generation the host gave this page instance; its `ready` echoes it. */
    __ticketsPageGeneration?: string;
  }
}

/** Where the app serves one of the conversation's pictures. */
export function pictureUrl(key: string) {
  return `picture/${encodeURIComponent(key)}`;
}

export function post(action: Action | TicketAction | WorkItemsPanelAction) {
  const activation = 'activation' in action && action.activation !== undefined ? action.activation
    : action.type.startsWith('ticket_') ? latest?.ticketActivation : undefined;
  window.ipc?.postMessage(JSON.stringify(activation === undefined ? action : { ...action, activation }));
}

export type TicketRequest = { ask: number; after: number };
type TicketAnswer = NonNullable<TicketsState['answered']>[number];

function answersRequest(answer: TicketAnswer, request: TicketRequest) {
  return answer.ask === request.ask && answer.n > request.after;
}

export function ticketAnswer(answers: TicketsState['answered'], request: TicketRequest) {
  return answers?.find(answer => answersRequest(answer, request));
}

let asked = 0;
const waiting = new Map<number, { request: TicketRequest; then: (ok: boolean) => void }>();
let latest: TicketsState | null = null;

/** How long a request waits for its answer before it counts as not taken (a host that never answers must not hold the next save forever). */
const ANSWER_WAIT_MS = 10_000;

/** Send a tickets view request with a number of its own; `then` hears once whether the host took it. */
export function ask(action: TicketAction | WorkItemsHistoryAsk | WorkItemsComparisonOpen | WorkItemsNavigation | WorkItemsSetDestination | WorkItemsPanelRecord | WorkItemsOpenAssistant | WorkItemsContinueGoal | WorkItemsDecisionAction
  | WorkItemsGoalAction
  | Extract<WorkItemsPanelAction, { type: 'ticket_work_items_refresh' | 'ticket_work_items_close' }>, then?: (ok: boolean) => void) {
  // A reloaded WebView starts numbering again, but the native host retains
  // previous answers. Only answers beyond the pre-send host sequence count.
  const after = latest?.answered?.reduce((max, answer) => Math.max(max, answer.n), 0) ?? 0;
  const request: TicketRequest = { ask: ++asked, after };
  if (then) {
    waiting.set(request.ask, { request, then });
    window.setTimeout(() => {
      if (waiting.delete(request.ask)) then(false);
    }, ANSWER_WAIT_MS);
  }
  post({ ...action, ask: request.ask });
  return request;
}

/** The tickets view's state as the host last pushed it. */
export const lastTickets = () => latest;

/** Bind a deferred page callback before it can look up state or post in another activation. */
export function withinTicketActivation<Args extends unknown[]>(run: (...args: Args) => void, stale?: () => void) {
  const activation = latest?.ticketActivation;
  return (...args: Args) => {
    if (latest?.ticketActivation === activation) run(...args);
    else stale?.();
  };
}

/** Each state the host pushes: kept, and each request it answers that still waits is told how it went. */
export function hear(state: TicketsState) {
  latest = state;
  for (const answer of state.answered ?? []) {
    const pending = answer.ask != null ? waiting.get(answer.ask) : undefined;
    if (pending && answersRequest(answer, pending.request)) {
      waiting.delete(pending.request.ask);
      pending.then(answer.ok);
    }
  }
}

/** The state as the app last pushed it (the Assistant's or the tickets view's); `null` until the first push. */
export function useAssistant(): PageState | null {
  const [state, setState] = useState<PageState | null>(null);
  useEffect(() => {
    window.__assistantHost = { state: next => setState(current => {
      if (current && 'view' in current && 'view' in next) {
        const active = current.workItemsContext ?? current.workItems?.context;
        const incoming = next.workItemsContext ?? next.workItems?.context;
        if (active && incoming && BigInt(incoming) < BigInt(active)) return current;
      }
      return next;
    }) };
    post({ type: 'ready', generation: window.__ticketsPageGeneration });
    return () => {
      window.__assistantHost = undefined;
    };
  }, []);
  return state;
}

/** Page-wide behaviour that makes a web view act as a panel of the app, not as a browser. */
export function installHostBehaviour() {
  // Errors and blocked loads go to the app's log: there is no console to look at.
  window.addEventListener('error', event => post({ type: 'log', text: `error: ${event.message}` }));
  window.addEventListener('unhandledrejection', event => post({ type: 'log', text: `rejection: ${String(event.reason)}` }));
  document.addEventListener('securitypolicyviolation', event =>
    post({ type: 'log', text: `blocked ${event.violatedDirective}: ${event.blockedURI}` }),
  );
  // The app decides what the keyboard and the Edit menu do while the page has the focus.
  window.addEventListener('focus', () => post({ type: 'focus', on: true }));
  window.addEventListener('blur', () => post({ type: 'focus', on: false }));
  // No browser menu on right-click; copying is Cmd+C or the copy buttons.
  document.addEventListener('contextmenu', event => event.preventDefault());
  // A link never navigates the panel: web addresses open in the system browser.
  document.addEventListener(
    'click',
    event => {
      const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
      if (!link) return;
      event.preventDefault();
      const url = link.getAttribute('href') ?? '';
      if (/^https?:\/\//i.test(url)) post({ type: 'open_link', url });
    },
    true,
  );
  // Undo and redo in the message box stay in the message box: unhandled, the app's own Undo
  // would take a step off the design.
  document.addEventListener('keydown', event => {
    if (!event.metaKey || event.key.toLowerCase() !== 'z') return;
    event.preventDefault();
    document.execCommand(event.shiftKey ? 'redo' : 'undo');
  });
  // The page is not a secure context for the browser's clipboard: copying goes through the app.
  const clipboard = { writeText: async (text: string) => post({ type: 'copy', text }) };
  try {
    Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  } catch {
    post({ type: 'log', text: 'could not route the clipboard through the app' });
  }
}
