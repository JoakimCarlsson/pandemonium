import { dial } from '../reach.ts';
import { serverUrls, type Server } from '../wire/address.ts';
import { Client, type Connection } from '../wire/client.ts';
import type {
  Accounts,
  AgentEvent,
  Attachment,
  Choice,
  ServerMessage,
  SessionInfo,
  Setting,
} from '../wire/types.ts';
import { accountsOf, chosenSettings, FUSION, usedWords, withChoice } from './agents.ts';
import { Hearing, type Conversation } from './conversation.ts';
import { titleOf } from './listing.ts';

/** What the screens draw. Values are replaced, never changed in place. */
export interface Snapshot {
  connection: Connection;
  /** The sessions that are not closed, or `null` until the server listed them. */
  sessions: SessionInfo[] | null;
  /** The sessions that were archived, whose conversations are kept. */
  closed: SessionInfo[];
  /** The sessions the reader marked as unread on this phone. */
  unread: number[];
  /** The folders of the projects on the computer. */
  projects: string[];
  /** The agents a session can be started with, the one used last first. */
  agents: string[];
  /** What the reader chose for each agent's settings on the computer. */
  choices: Choice[];
  /** The accounts added on the computer. */
  accounts: Accounts;
  /** Who each agent is signed in as by itself, as far as it is known. */
  own: Record<string, string | null>;
  /** What each agent lets the reader change, for those that were asked. */
  offers: Record<string, Setting[]>;
  /** How much of its allowance each account has used, in words, by {@link allowanceKey}. */
  allowances: Record<string, string>;
  /** The mode agents start in when none was chosen for them. */
  mode: string | null;
  /** The conversations of the sessions that were opened, by number. */
  conversations: Record<number, Conversation>;
}

/** How long events are gathered before the screens are told, in milliseconds. */
const GATHER = 50;

/** How many items of a conversation are asked for at a time. */
const PAGE = 40;

/** How long the events of a session may take to arrive, in milliseconds: a server that knows no pages sends all of them. */
const REPLAY = 120_000;

/** How long a session may take to start, in milliseconds: its worktree is made first, with the ignored files copied into it. */
const START = 600_000;

/** How long archiving or deleting a session may take, in milliseconds: its agent is stopped and its worktree removed first. */
const CLOSE = 120_000;

/** The agents looked for besides those the reader has used. */
const USUAL = ['claude-code', 'codex', 'openrouter'];

/**
 * What an account's allowance is held under.
 *
 * @param agent - The agent.
 * @param login - The login, or `null` for the agent's own.
 * @returns The key.
 */
export function allowanceKey(agent: string, login: string | null): string {
  return `${agent}/${login ?? ''}`;
}

/** How long an agent has to say what can be changed about it, in milliseconds: it is started for it. */
const DISCOVER = 90_000;

/** What a session is started with. */
export interface Start {
  /** The folder of its project, or `null` for a chat. */
  project: string | null;
  agent: string;
  /** The branch its own worktree is made from, or `null` to work in the project's folder. */
  base: string | null;
  /** Whether its agent runs in the project's dev container. */
  container: boolean;
  /** The first prompt. */
  text: string;
  /** The pictures that go with it. */
  attachments: Attachment[];
}

/** What keeps things on the phone for the next start of the app. */
export interface Store {
  /** Keeps the sessions marked as unread. */
  unread(unread: number[]): void;
  /** Keeps the server, whose addresses changed. */
  server(server: Server): void;
}

/** What the app holds of one server: its sessions, and the conversations that were opened. */
export class Workbench {
  /** The connection to the server. */
  readonly client: Client;
  private snapshot: Snapshot = {
    connection: { state: 'connecting' },
    sessions: null,
    unread: [],
    projects: [],
    agents: [],
    choices: [],
    accounts: { logins: [], in_use: [], removed_defaults: [] },
    own: {},
    offers: {},
    allowances: {},
    mode: null,
    conversations: {},
    closed: [],
  };
  private readonly listeners = new Set<() => void>();
  private readonly hearings = new Map<number, Hearing>();
  private readonly gathered = new Map<number, { seq: number; event: AgentEvent }[]>();
  /** The sessions whose missed events are still arriving, which are drawn once all of them are here. */
  private readonly replaying = new Set<number>();
  /** The sessions an earlier page of was asked for. */
  private readonly paging = new Set<number>();
  private gathering: ReturnType<typeof setTimeout> | undefined;
  /** The last change to what the computer keeps, which the next one waits for so that neither undoes the other. */
  private keeping: Promise<unknown> = Promise.resolve();

  private server: Server;
  private readonly store: Store;

  /**
   * @param server - The server to connect to.
   * @param unread - The sessions marked as unread before.
   * @param store - Keeps what changes for the next start of the app.
   */
  constructor(server: Server, unread: number[], store: Store) {
    this.snapshot = { ...this.snapshot, unread };
    this.server = server;
    this.store = store;
    this.client = new Client(
      server,
      {
        connection: (connection) => {
          this.change({ connection });
          if (connection.state === 'ready') {
            this.catchUp().catch(() => undefined);
          }
        },
        message: (message) => this.heard(message),
      },
      dial,
    );
  }

  /**
   * Has `listener` called after every change.
   *
   * @param listener - What to call.
   * @returns What stops it being called.
   */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** What there is to draw now; the same value until something changes. */
  readonly current = (): Snapshot => this.snapshot;

  /** Lets go of the server. */
  close(): void {
    clearTimeout(this.gathering);
    this.client.stop();
  }

  /**
   * Opens a session: its events so far are replayed and new ones follow, and it is no longer marked as unread.
   *
   * @param session - The session's number.
   * @throws When the server cannot be asked or does not know the session.
   */
  async open(session: number): Promise<void> {
    this.markUnread(session, false);
    if (!this.hearings.has(session)) {
      this.hearings.set(session, new Hearing());
      await this.attach(session);
    }
  }

  /**
   * Marks a session as unread or read on this phone.
   *
   * @param session - The session's number.
   * @param marked - Whether it is unread.
   */
  markUnread(session: number, marked: boolean): void {
    const { unread } = this.snapshot;
    if (unread.includes(session) !== marked) {
      this.setUnread(marked ? [...unread, session] : unread.filter((held) => held !== session));
    }
  }

  /** Shows and keeps `unread` as the sessions marked as unread. */
  private setUnread(unread: number[]): void {
    this.change({ unread });
    this.store.unread(unread);
  }

  /** Takes in and keeps the addresses the server says it is reached at from now on. */
  private moved(urls: string[]): void {
    if (urls.length > 0 && urls.join() !== this.server.urls.join()) {
      this.server = { ...this.server, urls };
      this.client.move(urls);
      this.store.server(this.server);
    }
  }

  /**
   * Archives a session: its agent is stopped and its worktree removed, and its conversation is kept.
   *
   * @param session - The session's number.
   * @param discard - Whether changes that are not committed are removed with the worktree.
   * @returns Whether it was archived; it is not when it has such changes and `discard` is not set.
   * @throws When the server cannot be asked or could not archive it.
   */
  async archive(session: number, discard: boolean): Promise<boolean> {
    const { response } = await this.client.request(
      { request: 'close_session', session, discard },
      CLOSE,
    );
    if (response === 'uncommitted') {
      return false;
    }
    this.archived(session);
    return true;
  }

  /**
   * Deletes a session for good, with its conversation and its worktree.
   *
   * @param session - The session's number.
   * @returns `true` once it is deleted.
   * @throws When the server cannot be asked or could not delete it.
   */
  async remove(session: number): Promise<boolean> {
    await this.client.request({ request: 'delete_session', session }, CLOSE);
    this.gone(session);
    return true;
  }

  /** Takes a session that was deleted off the lists. */
  private gone(session: number): void {
    this.markUnread(session, false);
    const { sessions, closed } = this.snapshot;
    this.change({
      sessions: (sessions ?? []).filter((info) => info.session !== session),
      closed: closed.filter((info) => info.session !== session),
    });
  }

  /** Moves a session that was archived to the closed ones. */
  private archived(session: number): void {
    const info = this.snapshot.sessions?.find((held) => held.session === session);
    if (info) {
      this.gone(session);
      this.change({ closed: [...this.snapshot.closed, { ...info, closed: true }] });
    }
  }

  /**
   * Asks the server for its sessions, projects and agents again.
   *
   * @throws When the server cannot be asked.
   */
  async refresh(): Promise<void> {
    const [
      { sessions },
      { paths },
      { choices },
      { settings },
      { logins, in_use, removed_defaults },
    ] = await Promise.all([
      this.client.request({ request: 'sessions' }),
      this.client.request({ request: 'projects' }),
      this.client.request({ request: 'choices' }),
      this.client.request({ request: 'machine_settings' }),
      this.client.request({ request: 'accounts' }),
    ]);
    this.change({
      sessions: sessions.filter((info) => !info.closed),
      closed: sessions.filter((info) => info.closed),
      projects: paths,
      choices,
      accounts: { logins, in_use, removed_defaults },
      mode: settings.agents?.permission_mode ?? null,
    });
    const latest = [...sessions].sort((one, other) => other.updated - one.updated);
    const known = new Set([
      ...latest.map(({ agent }) => agent),
      ...choices.map(([agent]) => agent),
      ...logins.map(({ agent }) => agent),
      ...USUAL,
    ]);
    const hidden = settings.agents?.hidden ?? [];
    await this.findAgents([...known].filter((agent) => !hidden.includes(agent)));
  }

  /** Finds out which of `agents` are signed in, which are the ones offered; all that were used are while none is. */
  private async findAgents(agents: string[]): Promise<void> {
    const found = await Promise.all(
      agents.map((agent) =>
        this.client.request({ request: 'identity', agent }).then(
          (identity) => [[agent, identity.default] as const],
          () => [],
        ),
      ),
    );
    const own = Object.fromEntries(found.flat());
    const ready = agents.filter(
      (agent) =>
        agent in own && accountsOf(agent, this.snapshot.accounts, own[agent] ?? null).length > 0,
    );
    this.change({ own, agents: ready.length > 0 ? ready : agents.filter((agent) => agent in own) });
  }

  /**
   * Asks an agent what it lets the reader change, unless it was asked before.
   *
   * @param agent - The agent.
   * @throws When the server cannot be asked or the agent does not answer.
   */
  async discover(agent: string): Promise<void> {
    if (!this.snapshot.offers[agent]) {
      const { settings } = await this.client.request({ request: 'discover', agent }, DISCOVER);
      this.change({ offers: { ...this.snapshot.offers, [agent]: settings } });
    }
  }

  /**
   * Asks how much of its allowance each account of an agent has used.
   *
   * @param agent - The agent.
   */
  async askAllowances(agent: string): Promise<void> {
    const { accounts, own } = this.snapshot;
    await Promise.all(
      accountsOf(agent, accounts, own[agent] ?? null).map(async ({ login }) => {
        const { limits } = await this.client
          .request({ request: 'allowance', agent, login })
          .catch(() => ({ limits: null }));
        const words = usedWords(limits?.limits ?? []);
        this.change({
          allowances: { ...this.snapshot.allowances, [allowanceKey(agent, login)]: words },
        });
      }),
    );
  }

  /**
   * Chooses a setting for the next sessions of an agent, and for one at work
   * when it is given. Choosing a model turns fusion off.
   *
   * @param agent - The agent.
   * @param setting - The setting's id.
   * @param value - Its new value.
   * @param session - The session to change it in at once, or `null` for none.
   * @throws When the server cannot be asked.
   */
  async choose(
    agent: string,
    setting: string,
    value: string,
    session: number | null,
  ): Promise<void> {
    const changes: Choice[] = [[agent, setting, value]];
    if (setting === 'model') {
      changes.unshift([agent, FUSION, 'off']);
    }
    const chosen = (choices: Choice[]) => changes.reduce(withChoice, choices);
    this.change({ choices: chosen(this.snapshot.choices) });
    if (session !== null) {
      for (const [, id, wanted] of changes) {
        await this.client.request({ request: 'set', session, setting: id, value: wanted });
      }
    }
    await this.keep(async () => {
      const { choices } = await this.client.request({ request: 'choices' });
      await this.client.request({ request: 'save_choices', choices: chosen(choices) });
    });
  }

  /**
   * Chooses the account one session runs as, or the one new sessions of an agent start with.
   * What the agent offers new ones is then forgotten, since it can differ by account.
   *
   * @param agent - The agent.
   * @param login - The login, or `null` for the agent's own.
   * @param session - The session, or `null` for new ones.
   * @throws When the server cannot be asked.
   */
  async chooseAccount(agent: string, login: string | null, session: number | null): Promise<void> {
    if (session !== null) {
      await this.client.request({ request: 'set_session_account', session, login });
      this.change({
        sessions: (this.snapshot.sessions ?? []).map((info) =>
          info.session === session ? { ...info, login } : info,
        ),
      });
      return;
    }
    await this.keep(async () => {
      const { logins, in_use, removed_defaults } = await this.client.request({
        request: 'accounts',
      });
      const others = in_use.filter(([owner]) => owner !== agent);
      const accounts: Accounts = {
        logins,
        in_use: login === null ? others : [...others, [agent, login]],
        removed_defaults,
      };
      await this.client.request({ request: 'set_accounts', ...accounts });
      const offers = Object.entries(this.snapshot.offers).filter(([owner]) => owner !== agent);
      this.change({ accounts, offers: Object.fromEntries(offers) });
    });
  }

  /** Runs `work`, which reads and replaces a list the computer keeps, once the work before it is done. */
  private keep(work: () => Promise<void>): Promise<void> {
    const next = this.keeping.then(work);
    this.keeping = next.catch(() => undefined);
    return next;
  }

  /**
   * Starts a session with the settings the reader last chose for its agent.
   *
   * @param start - What to start it with.
   * @returns The session's number.
   * @throws When the server cannot be asked or could not start it.
   */
  async start({ project, agent, base, container, text, attachments }: Start): Promise<number> {
    await this.keeping;
    const { offers, choices, mode } = this.snapshot;
    const chosen = choices.filter(([owner]) => owner === agent).map(([, setting]) => setting);
    const settings = chosenSettings(offers[agent] ?? [], agent, choices, mode)
      .filter(({ id }) => id === 'mode' || chosen.includes(id))
      .map(({ id, current }): [string, string] => [id, current]);
    const { session } = await this.client.request(
      {
        request: 'start_session',
        agent,
        repository: project ?? '',
        directory: project ?? '',
        title: titleOf(text) || (attachments[0]?.name ?? ''),
        base,
        settings,
        text,
        attachments,
        container,
        scratch: project === null,
      },
      START,
    );
    this.refresh().catch(() => undefined);
    return session;
  }

  /**
   * Adds a project on the computer, unless it is there already.
   *
   * @param path - Its folder.
   * @throws When the server cannot be asked or could not keep it.
   */
  async addProject(path: string): Promise<void> {
    const { paths } = await this.client.request({ request: 'projects' });
    const projects = paths.includes(path) ? paths : [...paths, path];
    if (projects !== paths) {
      await this.client.request({ request: 'save_projects', paths: projects });
    }
    this.change({ projects });
  }

  /**
   * Stops showing a question once the server took its answer, for a server that does not say so itself.
   *
   * @param session - The session that asked.
   * @param ticket - The ticket of the question.
   */
  settle(session: number, ticket: number): void {
    const hearing = this.hearings.get(session);
    if (hearing) {
      hearing.settle(ticket);
      this.show([session]);
    }
  }

  /** Lists the sessions after connecting and asks for what was missed of the ones that are open. */
  private async catchUp(): Promise<void> {
    await this.refresh();
    const listed = [...(this.snapshot.sessions ?? []), ...this.snapshot.closed];
    for (const [session, hearing] of this.hearings) {
      const info = listed.find((known) => known.session === session);
      if (info && info.last_seq < hearing.conversation.seq) {
        this.hearings.set(session, new Hearing());
        this.gathered.delete(session);
      }
      this.attach(session).catch(() => undefined);
    }
  }

  /**
   * Asks for the events of `session` after the last one held, or for its newest
   * page when none is, and shows them together: the server answers after the
   * last of them. A page that did not arrive whole is dropped.
   */
  private async attach(session: number): Promise<void> {
    this.flush();
    const after = this.hearings.get(session)?.conversation.seq ?? 0;
    this.replaying.add(session);
    try {
      const answer = await this.client.request(
        { request: 'attach', session, after, recent: PAGE },
        REPLAY,
      );
      const hearing = this.hearings.get(session);
      if (answer.response === 'attached' && hearing?.conversation.seq === 0) {
        hearing.begin(answer, this.gathered.get(session) ?? []);
        this.gathered.delete(session);
      }
    } catch (error) {
      if (after === 0) {
        this.gathered.delete(session);
      }
      throw error;
    } finally {
      this.replaying.delete(session);
      this.flush();
      this.show([session]);
    }
  }

  /**
   * Asks for the page before what is held of a session's conversation, and for
   * the ones before it while they add nothing to see. Does nothing when the
   * conversation is held whole or a page is on its way.
   *
   * @param session - The session's number.
   * @throws When the server cannot be asked.
   */
  async earlier(session: number): Promise<void> {
    const hearing = this.hearings.get(session);
    if (!hearing || this.paging.has(session)) {
      return;
    }
    this.paging.add(session);
    try {
      const shown = hearing.conversation.items.length;
      while (hearing.start !== null && hearing.conversation.items.length <= shown) {
        const { events, ...page } = await this.client.request({
          request: 'earlier',
          session,
          before: hearing.start,
          items: PAGE,
        });
        hearing.precede(
          page,
          events.map(([seq, event]) => ({ seq, event })),
        );
      }
      this.show([session]);
    } finally {
      this.paging.delete(session);
    }
  }

  /** Takes in a message of the server. */
  private heard(message: ServerMessage): void {
    const sessions = this.snapshot.sessions ?? [];
    switch (message.type) {
      case 'event':
        this.gather(message.session, message.seq, message.event);
        break;
      case 'session_added':
        this.change({
          sessions: [
            ...sessions.filter((info) => info.session !== message.info.session),
            message.info,
          ],
        });
        break;
      case 'session_closed':
        this.archived(message.session);
        break;
      case 'session_deleted':
        this.gone(message.session);
        break;
      case 'phone_ways':
        this.moved(serverUrls(message.addresses, message.key, message.relay));
        break;
      case 'projects_changed':
        this.change({ projects: message.paths });
        break;
      case 'session_stands':
        this.stands(message);
        break;
    }
  }

  /** Notes how a session stands now, listing the sessions again when it is one not listed, such as one opened again. */
  private stands(message: Extract<ServerMessage, { type: 'session_stands' }>): void {
    const { sessions } = this.snapshot;
    if (!sessions?.some((info) => info.session === message.session)) {
      this.refresh().catch(() => undefined);
      return;
    }
    const { standing, title, updated } = message;
    this.change({
      sessions: sessions.map((info) =>
        info.session === message.session ? { ...info, standing, title, updated } : info,
      ),
    });
  }

  /** Keeps an event until the ones coming with it have arrived, so a long replay is drawn a few times and not thousands. */
  private gather(session: number, seq: number, event: AgentEvent): void {
    const held = this.gathered.get(session);
    if (held) {
      held.push({ seq, event });
    } else {
      this.gathered.set(session, [{ seq, event }]);
    }
    this.gathering ??= setTimeout(() => this.flush(), GATHER);
    if (typeof event === 'object' && typeof event.Titled === 'string') {
      const title = event.Titled;
      const sessions = this.snapshot.sessions ?? [];
      this.change({
        sessions: sessions.map((info) => (info.session === session ? { ...info, title } : info)),
      });
    }
  }

  /** Takes the gathered events into their conversations, but for those still replaying. A session started here is heard from its first event without being opened. */
  private flush(): void {
    clearTimeout(this.gathering);
    this.gathering = undefined;
    const heard = [...this.gathered].filter(([session]) => !this.replaying.has(session));
    for (const [session, events] of heard) {
      const hearing = this.hearings.get(session) ?? new Hearing();
      this.hearings.set(session, hearing);
      hearing.hear(events);
      this.gathered.delete(session);
    }
    if (heard.length > 0) {
      this.show(heard.map(([session]) => session));
    }
  }

  /** Shows the conversations of `sessions` as they are held now. */
  private show(sessions: number[]): void {
    const conversations = { ...this.snapshot.conversations };
    for (const session of sessions) {
      const hearing = this.hearings.get(session);
      if (hearing) {
        conversations[session] = hearing.conversation;
      }
    }
    this.change({ conversations });
  }

  /** Changes what there is to draw and says so. */
  private change(change: Partial<Snapshot>): void {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) {
      listener();
    }
  }
}
