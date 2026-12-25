import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { AgentEvent, Tool } from '../wire/types.ts';
import { Hearing } from './conversation.ts';

/** A hearing that took in `events`, numbered from one. */
function heard(...events: AgentEvent[]): Hearing {
  const hearing = new Hearing();
  hearing.hear(events.map((event, index) => ({ seq: index + 1, event })));
  return hearing;
}

/** What a tool event says of the tool `id`. */
function tool(id: string, said: Partial<Tool> = {}): AgentEvent {
  return { Tool: { id, ...said } };
}

/** The state of each tool shown, by its id. */
function states(hearing: Hearing): Record<string, string> {
  return Object.fromEntries(
    hearing.conversation.items.flatMap((item) =>
      item.kind === 'tool' ? [[item.tool.id, item.tool.state]] : [],
    ),
  );
}

const PROMPT: AgentEvent = { Prompted: { text: 'go', files: [] } };

test('chunks of a reply join, and a replay adds nothing', () => {
  const hearing = heard(PROMPT, { Said: 'Hel' }, { Said: 'lo' });
  hearing.hear([
    { seq: 2, event: { Said: 'Hel' } },
    { seq: 3, event: { Said: 'lo' } },
    { seq: 4, event: { Said: '!' } },
  ]);
  assert.deepEqual(
    hearing.conversation.items.map((item) => 'text' in item && item.text),
    ['go', 'Hello!'],
  );
});

test('each block of thinking is a thought of its own', () => {
  const hearing = heard(
    { Started: 'Thinking' },
    { Thought: 'one ' },
    { Thought: 'thought' },
    { Started: 'Thinking' },
    { Thought: 'another' },
  );
  assert.equal(hearing.conversation.items.length, 2);
});

test('an answered question goes, the others stay until the turn ends', () => {
  const ask = (ticket: number): AgentEvent => ({ Ask: { ticket, title: 'Run', choices: [] } });
  const hearing = heard(PROMPT, ask(1), ask(2), { Said: 'meanwhile' }, { Settled: 1 });
  assert.deepEqual(
    hearing.conversation.asks.map(({ ticket }) => ticket),
    [2],
  );
  hearing.hear([{ seq: 6, event: { Finished: null } }]);
  assert.deepEqual(hearing.conversation.asks, []);
  assert.equal(hearing.conversation.working, false);
});

test('calls of a subagent, however deep, count on the call shown', () => {
  const hearing = heard(
    PROMPT,
    tool('a', { agent: 'task', state: 'Running' }),
    tool('b', { parent: 'a', state: 'Running' }),
    tool('c', { parent: 'b', state: 'Running' }),
    tool('c', { state: 'Done' }),
  );
  const [, shown] = hearing.conversation.items;
  assert.equal(shown?.kind === 'tool' && shown.tool.nested, 2);
  assert.equal(hearing.conversation.items.length, 2);
});

test('what runs in the background outlasts the turn', () => {
  const hearing = heard(
    PROMPT,
    tool('a', { state: 'Running' }),
    { Background: { id: 'a', label: 'watch', running: true } },
    tool('b', { state: 'Running' }),
    { Finished: 'stopped' },
  );
  assert.deepEqual(states(hearing), { a: 'Running', b: 'Failed' });
  hearing.hear([{ seq: 6, event: { Background: { id: 'a', label: 'watch', running: false } } }]);
  assert.deepEqual(states(hearing), { a: 'Done', b: 'Failed' });
});

test('a rewind drops its turn and all after it', () => {
  const hearing = heard(
    PROMPT,
    { Finished: null },
    PROMPT,
    tool('a', { state: 'Done' }),
    { Finished: null },
    { Rewound: { turn: 1 } },
    PROMPT,
    tool('a', { state: 'Done' }),
  );
  assert.deepEqual(
    hearing.conversation.items.map(({ kind }) => kind),
    ['prompt', 'prompt', 'tool'],
  );
});

test('an earlier page goes in front, in place of what stood in for it', () => {
  const hearing = new Hearing();
  hearing.begin({ start: 5, turns: 1, working: true }, [
    { seq: 3, event: tool('a', { title: 'Run', state: 'Running' }) },
    { seq: 5, event: { Said: 'now' } },
    { seq: 6, event: tool('a', { state: 'Done' }) },
  ]);
  assert.equal(hearing.conversation.earlier, true);
  assert.equal(hearing.conversation.working, true);
  hearing.precede({ start: null, turns: 0, working: false }, [
    { seq: 1, event: PROMPT },
    { seq: 2, event: { Said: 'before' } },
    { seq: 3, event: tool('a', { title: 'Run', state: 'Running' }) },
    { seq: 4, event: { Thought: 'hm' } },
  ]);
  assert.deepEqual(
    hearing.conversation.items.map(({ kind }) => kind),
    ['prompt', 'said', 'tool', 'thought', 'said'],
  );
  assert.deepEqual(states(hearing), { a: 'Done' });
  assert.equal(hearing.conversation.earlier, false);
  assert.equal(hearing.conversation.seq, 6);
});

test('a rewind counts the turns before the page', () => {
  const hearing = new Hearing();
  hearing.begin({ start: 10, turns: 3, working: false }, [
    { seq: 10, event: PROMPT },
    { seq: 11, event: PROMPT },
    { seq: 12, event: { Rewound: { turn: 4 } } },
  ]);
  assert.equal(hearing.conversation.items.length, 1);
  hearing.hear([{ seq: 13, event: { Rewound: { turn: 1 } } }]);
  assert.equal(hearing.conversation.items.length, 0);
});

test('events the app does not know are passed over', () => {
  const hearing = heard('SignedIn', { Brandnew: { a: 1 } } as AgentEvent, { Said: 'hi' });
  assert.equal(hearing.conversation.seq, 3);
  assert.equal(hearing.conversation.items.length, 1);
});
