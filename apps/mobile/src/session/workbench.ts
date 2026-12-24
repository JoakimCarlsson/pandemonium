import type { Server } from '../wire/address.ts';
import { Client, type Connection } from '../wire/client.ts';
import type { AgentEvent, Choice, ServerMessage, SessionInfo } from '../wire/types.ts';
import { Hearing, type Conversation } from './conversation.ts';
import { titleOf } from './listing.ts';

/** What the screens draw. Values are replaced, never changed in place. */
export interface Snapshot {
  connection: Connection;
  /** The sessions that are not closed, or `null` until the server listed them. */
  sessions: SessionInfo[] | null;
  /** The folders of the projects on the computer. */
  projects: string[];
  /** The agents sessions were started with, closed ones included, the one used last first. */
  agents: string[];
  /** What the reader chose for each agent's settings on the computer. */
  choices: Choice[];
  /** The conversations of the sessions that were opened, by number. */
  conversations: Record<number, Conversation>;
}

/** How long events are gathered before the screens are told, in milliseconds. */
const GATHER = 50;

/** How long a session may take to start, in milliseconds: its worktree is made first, with the ignored files copied into it. */
const START = 600_000;

/** What a session is started with. */
export interface Start {
  /** The folder of its project, or `null` for a chat. */
  project: string | null;
  agent: string;
  /** The branch its own worktree is made from, or `null` to work in the project's folder. */
  base: string | null;
  /** The first prompt. */
  text: string;
}

/** What the app holds of one server: its sessions, and the conversations that were opened. */
export class Workbench {
  /** The connection to the server. */
  readonly client: Client;
  private snapshot: Snapshot = {
    connection: { state: 'connecting' },
    sessions: null,
    projects: [],
    agents: [],
    choices: [],
    conversations: {},
  };
  private readonly listeners = new Set<() => void>();
  private readonly hearings = new Map<number, Hearing>();
  private readonly gathered = new Map<number, { seq: number; event: AgentEvent }[]>();
  private gathering: ReturnType<typeof setTimeout> | undefined;

  /** @param server - The server to connect to. */
  constructor(server: Server) {
    this.client = new Client(server, {
      connection: (connection) => {
        this.change({ connection });
        if (connection.state === 'ready') {
          this.catchUp().catch(() => undefined);
        }
      },
      message: (message) => this.heard(message),
    });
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
   * Opens a session: its events so far are replayed and new ones follow.
   *
   * @param session - The session's number.
   * @throws When the server cannot be asked or does not know the session.
   */
  async open(session: number): Promise<void> {
    if (!this.hearings.has(session)) {
      this.hearings.set(session, new Hearing());
      await this.attach(session);
    }
  }

  /**
   * Asks the server for its sessions and projects again.
   *
   * @throws When the server cannot be asked.
   */
  async refresh(): Promise<void> {
    const [{ sessions }, { paths }, { choices }] = await Promise.all([
      this.client.request({ request: 'sessions' }),
      this.client.request({ request: 'projects' }),
      this.client.request({ request: 'choices' }),
    ]);
    const latest = [...sessions].sort((one, other) => other.updated - one.updated);
    this.change({
      sessions: sessions.filter((info) => !info.closed),
      projects: paths,
      agents: [...new Set([...latest.map(({ agent }) => agent), ...choices.map(([id]) => id)])],
      choices,
    });
  }

  /**
   * Starts a session with the settings the reader last chose for its agent.
   *
   * @param start - What to start it with.
   * @returns The session's number.
   * @throws When the server cannot be asked or could not start it.
   */
  async start({ project, agent, base, text }: Start): Promise<number> {
    const { session } = await this.client.request(
      {
        request: 'start_session',
        agent,
        repository: project ?? '',
        directory: project ?? '',
        title: titleOf(text),
        base,
        settings: this.snapshot.choices
          .filter(([id]) => id === agent)
          .map(([, setting, value]) => [setting, value]),
        text,
        attachments: [],
        scratch: project === null,
      },
      START,
    );
    await this.refresh().catch(() => undefined);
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
    for (const [session, hearing] of this.hearings) {
      const info = this.snapshot.sessions?.find((known) => known.session === session);
      if (info && info.last_seq < hearing.conversation.seq) {
        this.hearings.set(session, new Hearing());
        this.gathered.delete(session);
      }
      this.attach(session).catch(() => undefined);
    }
  }

  /** Asks for the events of `session` after the last one held. */
  private async attach(session: number): Promise<void> {
    this.flush();
    const after = this.hearings.get(session)?.conversation.seq ?? 0;
    await this.client.request({ request: 'attach', session, after });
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
      case 'session_deleted':
        this.change({ sessions: sessions.filter((info) => info.session !== message.session) });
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

  /** Takes the gathered events into their conversations. A session started here is heard from its first event without being opened. */
  private flush(): void {
    clearTimeout(this.gathering);
    this.gathering = undefined;
    const heard = [...this.gathered.keys()];
    for (const [session, events] of this.gathered) {
      const hearing = this.hearings.get(session) ?? new Hearing();
      this.hearings.set(session, hearing);
      hearing.hear(events);
    }
    this.gathered.clear();
    if (heard.length > 0) {
      this.show(heard);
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
