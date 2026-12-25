import type {
  AgentEvent,
  EventBodies,
  Inquiry,
  PageStart,
  Permission,
  PlanStep,
  Setting,
  Tool,
  ToolKind,
  ToolState,
  TrustRequest,
} from '../wire/types.ts';

/** A tool as the conversation shows it, everything said of it so far put together. */
export interface ToolUse {
  id: string;
  title: string;
  kind: ToolKind;
  state: ToolState;
  target: string | null;
  output: string | null;
  diff: Tool['diff'];
  /** How many calls the subagent this call started has made. */
  nested: number;
}

/** One thing the conversation shows, in the order it happened. */
export type Item = { key: string } & (
  | { kind: 'prompt'; text: string; files: string[] }
  | { kind: 'said'; text: string }
  | { kind: 'thought'; text: string }
  | { kind: 'tool'; tool: ToolUse }
  | { kind: 'plan'; steps: PlanStep[] }
  | { kind: 'note'; text: string; failed: boolean }
);

/** A prompt that waits for the turn to end. */
export interface QueuedPrompt {
  id: number;
  text: string;
  files: string[];
}

/** A session's conversation as its events tell it. Values are replaced, never changed in place. */
export interface Conversation {
  /** The number of the last event taken in. */
  seq: number;
  /** What can be changed about the agent, empty until it says. */
  settings: Setting[];
  items: Item[];
  /** Whether the agent is on a turn. */
  working: boolean;
  /** The questions waiting for an answer, oldest first. */
  asks: Permission[];
  /** The forms waiting for an answer, oldest first. */
  inquiries: Inquiry[];
  trust: TrustRequest | null;
  queued: QueuedPrompt[];
  /** What the dev container of the session is doing while it starts. */
  container: string | null;
  /** The calls and commands that go on when the turn ends. */
  background: string[];
  /** Whether there is more of it before the first item, which the server was not asked for yet. */
  earlier: boolean;
}

/** A conversation nothing was heard of yet. */
export const EMPTY: Conversation = {
  seq: 0,
  settings: [],
  items: [],
  working: false,
  asks: [],
  inquiries: [],
  trust: null,
  queued: [],
  container: null,
  background: [],
  earlier: false,
};

/** An event taken apart into its name and what it carries. */
type Named = {
  [Name in keyof EventBodies]: { name: Name; body: EventBodies[Name] };
}[keyof EventBodies];

/** The name and body of `event`, whose name alone stands for one without a body. */
function named(event: AgentEvent): Named {
  if (typeof event === 'string') {
    return { name: event, body: null } as unknown as Named;
  }
  const [name, body] = Object.entries(event)[0] ?? ['', null];
  return { name, body } as Named;
}

/** An event with its number. */
export interface Heard {
  seq: number;
  event: AgentEvent;
}

/** Where a conversation that is held whole starts. */
const BEGINNING: PageStart = { start: null, turns: 0, working: false };

/** Takes in the events of one session and keeps the conversation they tell. */
export class Hearing {
  private held: Conversation = EMPTY;
  /** The events taken in, for telling the conversation again once those before them arrive. */
  private heard: Heard[] = [];
  /** Where the earliest page taken in starts. */
  private page: PageStart = BEGINNING;
  /** How many of the reader's turns come before the first item. */
  private turns = 0;
  /** The place of each tool's item, by the tool's id. */
  private readonly places = new Map<string, number>();
  /** The call at the top of the conversation each nested call belongs under. */
  private readonly roots = new Map<string, string>();
  /** Whether the next thought starts a new item. */
  private freshThought = true;

  /** The conversation so far. */
  get conversation(): Conversation {
    return this.held;
  }

  /** The number of the event the conversation is held from, or `null` when it is held whole. */
  get start(): number | null {
    return this.page.start;
  }

  /**
   * Starts over with a page.
   *
   * @param page - Where the page starts.
   * @param events - Its events, in order.
   */
  begin(page: PageStart, events: readonly Heard[]): void {
    this.page = page;
    this.turns = page.turns;
    this.heard = [];
    this.places.clear();
    this.roots.clear();
    this.freshThought = true;
    this.held = { ...EMPTY, working: page.working, earlier: page.start !== null };
    this.hear(events);
  }

  /**
   * Puts the page before the conversation held in front of it. What was held
   * from before its start only stood in for that page.
   *
   * @param page - Where the page starts.
   * @param events - Its events, in order.
   */
  precede(page: PageStart, events: readonly Heard[]): void {
    const from = this.page.start ?? 0;
    this.begin(page, [...events, ...this.heard.filter(({ seq }) => seq >= from)]);
  }

  /**
   * Takes in the events that arrived together, dropping those heard before.
   *
   * @param events - The events with their numbers, in order.
   */
  hear(events: readonly Heard[]): void {
    this.held = { ...this.held, items: [...this.held.items] };
    for (const heard of events) {
      if (heard.seq > this.held.seq) {
        this.held.seq = heard.seq;
        this.heard.push(heard);
        this.take(heard.seq, named(heard.event));
      }
    }
  }

  /**
   * Stops showing the question or form under `ticket`, which was answered.
   *
   * @param ticket - The ticket of the question.
   */
  settle(ticket: number): void {
    this.held = {
      ...this.held,
      asks: this.held.asks.filter((ask) => ask.ticket !== ticket),
      inquiries: this.held.inquiries.filter((form) => form.ticket !== ticket),
    };
  }

  /** Takes in one event, numbered `seq`. */
  private take(seq: number, { name, body }: Named): void {
    const held = this.held;
    switch (name) {
      case 'Settings':
        held.settings = body;
        break;
      case 'Started':
        this.freshThought = true;
        break;
      case 'Said':
        this.write('said', seq, body);
        break;
      case 'Thought':
        this.write('thought', seq, body);
        break;
      case 'Tool':
        this.tool(seq, body);
        break;
      case 'Background': {
        const ids = [body.id, ...(body.call ? [body.call] : [])];
        this.carry(ids, body.running);
        break;
      }
      case 'Subagent':
        if (body.background) {
          this.carry([body.call], body.state === 'Running');
        }
        break;
      case 'Plan':
        this.plan(seq, body);
        break;
      case 'Ask':
        held.asks = [...held.asks, body];
        break;
      case 'Inquire':
        held.inquiries = [...held.inquiries, body];
        break;
      case 'Settled':
        this.settle(body);
        break;
      case 'Trust':
        held.trust = body;
        break;
      case 'Trusted':
        if (held.trust?.ticket === body.ticket) {
          held.trust = null;
        }
        break;
      case 'Finished':
        this.finish(seq, body);
        break;
      case 'Failed':
        held.background = [];
        this.finish(seq, body);
        break;
      case 'SignedOut':
        held.background = [];
        this.finish(seq, `Sign in again on the desktop: ${body.reason}`);
        break;
      case 'Container':
        held.container = body;
        break;
      case 'Prompted':
        held.container = null;
        held.working = true;
        this.add({ key: `${seq}`, kind: 'prompt', text: body.text, files: body.files });
        break;
      case 'Queued': {
        const prompt = { id: body.id, text: body.text, files: body.files };
        held.queued = held.queued.some((waiting) => waiting.id === body.id)
          ? held.queued.map((waiting) => (waiting.id === body.id ? prompt : waiting))
          : [...held.queued, prompt];
        break;
      }
      case 'Unqueued':
        held.queued = held.queued.filter((waiting) => waiting.id !== body);
        break;
      case 'Rewound':
        this.rewind(body.turn);
        break;
      case 'Restored':
        this.note(seq, `Files put back as they were before turn ${body.turn + 1}`);
        break;
      case 'Undone':
        this.note(seq, `Changes of turn ${body.turn + 1} undone`);
        break;
      case 'Aside':
        this.note(seq, [body.question, body.answer].filter(Boolean).join('\n\n'), body.failed);
        break;
      case 'HandedOff':
        this.note(seq, 'Handed over to a new conversation');
        break;
      case 'ModelFallback':
        this.note(seq, `${body.from} failed, ${body.to} answers instead: ${body.reason}`);
        break;
      case 'ToolSignIn':
        this.note(seq, `A tool server asks you to sign in on the desktop: ${body}`);
        break;
      case 'Show':
        this.note(seq, `Showed “${body.title}”. Open it on the desktop.`);
        break;
    }
  }

  /** Adds `item` at the end. */
  private add(item: Item): void {
    this.held.items.push(item);
  }

  /** Adds a note saying `text`. */
  private note(seq: number, text: string, failed = false): void {
    this.add({ key: `${seq}`, kind: 'note', text, failed });
  }

  /** Adds `text` to what the agent is saying or thinking, or starts a new item with it. */
  private write(kind: 'said' | 'thought', seq: number, text: string): void {
    if (!text) {
      return;
    }
    const { items } = this.held;
    const last = items.at(-1);
    if (last?.kind === kind && !(kind === 'thought' && this.freshThought)) {
      items[items.length - 1] = { ...last, text: last.text + text };
    } else {
      this.add({ key: `${seq}`, kind, text });
    }
    this.freshThought = kind === 'said';
  }

  /** Takes in what the agent said of a tool. One a subagent uses is counted on the call that started the subagent. */
  private tool(seq: number, said: Tool): void {
    const { items } = this.held;
    if (said.parent) {
      if (!this.roots.has(said.id)) {
        const root = this.roots.get(said.parent) ?? said.parent;
        this.roots.set(said.id, root);
        this.change(root, (tool) => ({ ...tool, nested: tool.nested + 1 }));
      }
      return;
    }
    if (this.roots.has(said.id)) {
      return;
    }
    if (!this.places.has(said.id)) {
      this.places.set(said.id, items.length);
      this.add({
        key: `${seq}`,
        kind: 'tool',
        tool: {
          id: said.id,
          title: said.title ?? 'Working',
          kind: said.kind ?? 'Other',
          state: said.state ?? 'Running',
          target: said.target ?? null,
          output: said.output ?? null,
          diff: said.diff ?? null,
          nested: 0,
        },
      });
      return;
    }
    const carried = this.held.background.includes(said.id);
    this.change(said.id, (tool) => ({
      ...tool,
      title: said.title ?? tool.title,
      kind: said.kind ?? tool.kind,
      state: carried ? tool.state : (said.state ?? tool.state),
      target: said.target ?? tool.target,
      output: said.output ?? tool.output,
      diff: said.diff ?? tool.diff,
    }));
  }

  /** Replaces the tool `id`, when it is shown, with what `change` makes of it. */
  private change(id: string, change: (tool: ToolUse) => ToolUse): void {
    const place = this.places.get(id);
    const item = place === undefined ? undefined : this.held.items[place];
    if (place !== undefined && item?.kind === 'tool') {
      this.held.items[place] = { ...item, tool: change(item.tool) };
    }
  }

  /** Notes that `ids` go on beyond the turn, or that they ended. */
  private carry(ids: string[], running: boolean): void {
    const others = this.held.background.filter((id) => !ids.includes(id));
    this.held.background = running ? [...others, ...ids] : others;
    if (!running) {
      for (const id of ids) {
        this.change(id, (tool) => ({
          ...tool,
          state: tool.state === 'Running' ? 'Done' : tool.state,
        }));
      }
    }
  }

  /** Replaces the plan of the turn under way with `steps`, or shows it when the turn has none. */
  private plan(seq: number, steps: PlanStep[]): void {
    const { items } = this.held;
    const place = items.findLastIndex((item) => item.kind === 'plan' || item.kind === 'prompt');
    const shown = items[place];
    if (shown?.kind === 'plan') {
      items[place] = { ...shown, steps };
    } else {
      this.add({ key: `${seq}`, kind: 'plan', steps });
    }
  }

  /** Ends the turn, for `reason` when it failed: what still ran ends with it, unless it goes on in the background. */
  private finish(seq: number, reason: string | null): void {
    const { held } = this;
    held.working = false;
    held.container = null;
    held.asks = [];
    held.inquiries = [];
    const state = reason === null ? 'Done' : 'Failed';
    held.items = held.items.map((item) =>
      item.kind === 'tool' &&
      item.tool.state === 'Running' &&
      !held.background.includes(item.tool.id)
        ? { ...item, tool: { ...item.tool, state } }
        : item,
    );
    if (reason !== null) {
      this.note(seq, reason, true);
    }
  }

  /** Drops the reader's turn `turn`, counted from nought, and all after it, which is everything when the turn is from before the first item. */
  private rewind(turn: number): void {
    const { held } = this;
    let prompts = this.turns;
    const cut =
      turn < this.turns
        ? 0
        : held.items.findIndex((item) => item.kind === 'prompt' && prompts++ === turn);
    this.turns = Math.min(this.turns, turn);
    if (cut >= 0) {
      held.items = held.items.slice(0, cut);
      for (const [id, place] of this.places) {
        if (place >= cut) {
          this.places.delete(id);
        }
      }
    }
    held.working = false;
    held.asks = [];
    held.inquiries = [];
    held.background = [];
  }
}
