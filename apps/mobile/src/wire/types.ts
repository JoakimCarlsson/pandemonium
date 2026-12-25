/**
 * The part of the server protocol the app speaks, as `docs/protocol.md`
 * describes it. The names are the ones on the wire; what the app does not use
 * is left out, and unknown messages and events are ignored.
 */

/** The protocol version the app speaks. */
export const VERSION = 1;

/** The port a server listens on when it is not told another. */
export const DEFAULT_PORT = 6868;

/** How a session stands: not on a turn, on one, or on one and waiting for an answer. */
export type Standing = 'idle' | 'working' | 'waiting';

/** What the server knows about one session. */
export interface SessionInfo {
  session: number;
  agent: string;
  repository: string;
  directory: string;
  branch: string | null;
  head?: string | null;
  base: string | null;
  title: string;
  /** Milliseconds since the epoch. */
  updated: number;
  last_seq: number;
  closed?: boolean;
  running: boolean;
  chat?: boolean;
  /** The login it runs as, or `null` for the agent's own. */
  login?: string | null;
  /** Missing from a server that predates it. */
  standing?: Standing | null;
}

/** What a tool does. */
export type ToolKind = 'Read' | 'Edit' | 'Search' | 'Execute' | 'Fetch' | 'Other';

/** How far a tool has got. */
export type ToolState = 'Running' | 'Done' | 'Failed';

/** A tool the agent uses, as far as one event says. */
export interface Tool {
  id: string;
  title?: string | null;
  kind?: ToolKind | null;
  state?: ToolState | null;
  target?: string | null;
  diff?: { path: string; old: string | null; new: string } | null;
  output?: string | null;
  parent?: string | null;
  agent?: string | null;
}

/** One step of the agent's plan. */
export interface PlanStep {
  text: string;
  progress: 'Pending' | 'Doing' | 'Done';
}

/** What an answer to a permission or trust request lets the agent do. */
export type Verdict = 'Allow' | 'Always' | 'Reject';

/** A question the agent puts to the reader before it goes on. */
export interface Permission {
  ticket: number;
  title: string;
  command?: string | null;
  plan?: string | null;
  choices: { id: string; name: string; verdict: Verdict }[];
}

/** One question of a form. */
export interface Question {
  header: string;
  text: string;
  multiple: boolean;
  alternatives: { label: string; description: string }[];
}

/** A form of questions the agent waits on. */
export interface Inquiry {
  ticket: number;
  questions: Question[];
}

/** What the reader answered to one question. */
export interface Reply {
  picks: string[];
  other: string;
}

/** What a project brings that is left out until the reader trusts it. */
export interface TrustRequest {
  ticket: number;
  root: string;
  standing: 'Unknown' | 'Changed' | 'Declined';
  skipped: { kind: string; name: string; path: string }[];
}

/** The events the app acts on, each an object with one key naming it. */
export interface EventBodies {
  Settings: Setting[];
  Started: 'Thinking' | 'Text';
  Said: string;
  Thought: string;
  Tool: Tool;
  Background: { id: string; label: string; running: boolean; call?: string | null };
  Subagent: {
    id: string;
    call: string;
    background: boolean;
    state: 'Running' | 'Finished' | 'Failed' | 'Stopped';
  };
  Plan: PlanStep[];
  Ask: Permission;
  Inquire: Inquiry;
  Settled: number;
  Finished: string | null;
  SignedOut: { reason: string; account: string | null };
  Failed: string;
  Container: string;
  Titled: string;
  Prompted: { text: string; files: string[] };
  Queued: { id: number; text: string; files: string[] };
  Unqueued: number;
  Rewound: { turn: number };
  Restored: { turn: number; files: string[] };
  Undone: { turn: number; files: string[] };
  Trust: TrustRequest;
  Trusted: { ticket: number; verdict: Verdict | null };
  Aside: { question: string; answer: string; failed?: boolean };
  HandedOff: { prompt: string; turn: string };
  ModelFallback: { slot: string; from: string; to: string; reason: string };
  ToolSignIn: string;
  Show: { id: string; title: string; kind: 'Diagram' | 'Prototype'; content: string };
}

/** An event with a body, or the bare name of one that has none. */
export type AgentEvent = Partial<EventBodies> | string;

/** A file that differs from the last commit. */
export interface Change {
  path: string;
  diff: string;
  untracked?: boolean;
  conflicted?: boolean;
  from?: string | null;
  added?: number;
  removed?: number;
  /** Whether `diff` is left out, to be asked for with `diffs`. */
  lazy?: boolean;
}

/** One value a setting can have. */
export interface Pick {
  value: string;
  name: string;
  description: string;
}

/** What the reader can change about an agent, such as its model. */
export interface Setting {
  id: string;
  /** What it is, such as `model`, `mode` or `thought_level`. */
  category: string;
  name: string;
  /** The value it has. */
  current: string;
  picks: Pick[];
}

/** An account the reader added for an agent. */
export interface Login {
  agent: string;
  id: string;
  name: string;
}

/** The accounts the reader added, and which one new sessions of each agent run as. */
export interface Accounts {
  logins: Login[];
  in_use: [agent: string, login: string][];
  /** The agents whose own account the reader took off the list. */
  removed_defaults: string[];
}

/** How much of one of an account's allowances is used. */
export interface Limit {
  label: string;
  window?: string | null;
  /** From 0 to 1. */
  used_fraction?: number | null;
  unlimited?: boolean;
}

/** What the reader chose for a setting of an agent on the computer. */
export type Choice = [agent: string, setting: string, value: string];

/** A file sent with a prompt. */
export interface Attachment {
  /** What it is called, without a folder. */
  name: string;
  /** What it holds, in base64. */
  data: string;
}

/** A session whose title or conversation holds what was looked for. */
export interface ChatHit {
  session: number;
  /** Where the best match is: the title, something the reader sent, or something the agent said. */
  field: 'title' | 'prompt' | 'reply';
  /** The words around the match, on one line. */
  preview: string;
}

/** Where a page of a conversation starts. */
export interface PageStart {
  /** The number of the event it starts at, or `null` when nothing came before it. */
  start: number | null;
  /** How many of the reader's turns came before it. */
  turns: number;
  /** Whether the agent was on a turn there. */
  working: boolean;
}

/** What the app asks of the server. */
export type Request =
  | { request: 'sessions' }
  | { request: 'search_chats'; query: string }
  /** Replays the events after `after`, or of an unheard session the `recent` newest items; an older server replays all. */
  | { request: 'attach'; session: number; after: number; recent?: number }
  /** Asks for the page of `items` items before the one that starts at the event `before`. */
  | { request: 'earlier'; session: number; before: number; items: number }
  | { request: 'prompt'; session: number; text: string; attachments: Attachment[] }
  | { request: 'cancel'; session: number }
  /** Archives a session; without `discard` one whose worktree has uncommitted changes stays open. */
  | { request: 'close_session'; session: number; discard: boolean }
  | { request: 'delete_session'; session: number }
  | { request: 'remove_queued'; session: number; queued: number }
  | { request: 'choose'; session: number; ticket: number; option: string }
  | { request: 'answer'; session: number; ticket: number; replies: Reply[] | null }
  | { request: 'trust'; session: number; ticket: number; verdict: Verdict }
  | { request: 'inspect'; directory: string; base: string | null }
  | { request: 'diffs'; directory: string; paths: string[] }
  | { request: 'projects' }
  | { request: 'save_projects'; paths: string[] }
  | { request: 'choices' }
  | { request: 'save_choices'; choices: Choice[] }
  | { request: 'discover'; agent: string }
  | { request: 'identity'; agent: string }
  | { request: 'accounts' }
  | ({ request: 'set_accounts' } & Accounts)
  | { request: 'allowance'; agent: string; login: string | null }
  | { request: 'machine_settings' }
  | { request: 'dev_container'; directory: string }
  | { request: 'set'; session: number; setting: string; value: string }
  | { request: 'set_session_account'; session: number; login: string | null }
  | { request: 'folders'; path: string }
  | { request: 'branches'; directory: string }
  | {
      request: 'start_session';
      agent: string;
      repository: string;
      directory: string;
      title: string;
      /** The branch a worktree of its own is made from, or `null` to work in `directory`. */
      base: string | null;
      settings: [setting: string, value: string][];
      text: string;
      attachments: Attachment[];
      /** Whether its agent runs in the dev container of its folder. */
      container: boolean;
      /** Whether it is a chat, which belongs to no project. */
      scratch: boolean;
    };

/** What the server answers, by the name of the answer. */
export interface Responses {
  done: object;
  attached: PageStart;
  earlier: { events: [seq: number, event: AgentEvent][] } & PageStart;
  uncommitted: object;
  failed: { message: string };
  sessions: { sessions: SessionInfo[] };
  chats_found: { hits: ChatHit[] };
  inspected: {
    changes: Change[];
    commits: string[] | null;
    branch?: string | null;
    head?: string | null;
  };
  diffs: { files: { path: string; diff: string }[] };
  projects: { paths: string[] };
  choices: { choices: Choice[] };
  discovery: { settings: Setting[] };
  identity: { default: string | null };
  accounts: Accounts;
  allowance: { limits: { limits: Limit[] } | null };
  machine_settings: {
    settings: { agents?: { permission_mode?: string | null; hidden?: string[] } };
  };
  dev_container: { configured: boolean };
  folders: { path: string; names: string[] };
  branches: { names: string[] };
  started: { session: number };
}

/** An answer of the server, tagged with its name. */
export type Response = {
  [Name in keyof Responses]: { response: Name } & Responses[Name];
}[keyof Responses];

/** The answer each request gets when it does not fail. */
export interface Answers {
  sessions: 'sessions';
  search_chats: 'chats_found';
  attach: 'done' | 'attached';
  earlier: 'earlier';
  prompt: 'done';
  cancel: 'done';
  close_session: 'done' | 'uncommitted';
  delete_session: 'done';
  remove_queued: 'done';
  choose: 'done';
  answer: 'done';
  trust: 'done';
  inspect: 'inspected';
  diffs: 'diffs';
  projects: 'projects';
  save_projects: 'done';
  choices: 'choices';
  save_choices: 'done';
  discover: 'discovery';
  identity: 'identity';
  accounts: 'accounts';
  set_accounts: 'done';
  allowance: 'allowance';
  machine_settings: 'machine_settings';
  dev_container: 'dev_container';
  set: 'done';
  set_session_account: 'done';
  folders: 'folders';
  branches: 'branches';
  start_session: 'started';
}

/** A message from the server; one of another type is ignored. */
export type ServerMessage =
  | { type: 'ready'; version: number; server: string }
  | { type: 'denied'; reason: string }
  | { type: 'paired'; token: string }
  | { type: 'phone_ways'; addresses: string[]; key: string | null; relay: string | null }
  | { type: 'response'; id: number; response: Response }
  | { type: 'event'; session: number; seq: number; event: AgentEvent }
  | { type: 'session_added'; info: SessionInfo }
  | { type: 'session_closed'; session: number }
  | { type: 'session_deleted'; session: number }
  | { type: 'projects_changed'; paths: string[] }
  | {
      type: 'session_stands';
      session: number;
      standing: Standing;
      title: string;
      updated: number;
    };
