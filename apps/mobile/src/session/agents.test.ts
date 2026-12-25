import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Setting } from '../wire/types.ts';
import { accountsOf, chosenSettings, modelName, usedWords, withChoice } from './agents.ts';

/** A setting `id` standing at the first of `values`. */
function setting(id: string, ...values: string[]): Setting {
  return {
    id,
    category: id,
    name: id,
    current: values[0] ?? '',
    picks: values.map((value) => ({ value, name: value, description: '' })),
  };
}

test('a session starts with what was last chosen, when it is still offered', () => {
  const offered = [setting('model', 'a', 'b'), setting('mode', 'default', 'plan', 'yolo')];
  const current = (...args: Parameters<typeof chosenSettings>) =>
    chosenSettings(...args).map((held) => held.current);
  assert.deepEqual(current(offered, 'codex', [['codex', 'model', 'b']], 'plan'), ['b', 'plan']);
  assert.deepEqual(current(offered, 'codex', [['codex', 'model', 'gone']], null), ['a', 'default']);
  assert.deepEqual(
    current(
      offered,
      'codex',
      [
        ['codex', 'mode', 'default'],
        ['other', 'model', 'b'],
      ],
      'yolo',
    ),
    ['a', 'default'],
  );
});

test('a choice replaces the one before it and no other', () => {
  assert.deepEqual(
    withChoice(
      [
        ['a', 'model', '1'],
        ['b', 'model', '1'],
      ],
      ['a', 'model', '2'],
    ),
    [
      ['b', 'model', '1'],
      ['a', 'model', '2'],
    ],
  );
});

test('fusion stands in for the model while it is on', () => {
  const model = setting('model', 'a');
  assert.equal(modelName([model, setting('fusion', 'off')]), 'a');
  assert.equal(modelName([model, setting('fusion', 'standard')]), 'Fusion');
  assert.equal(modelName([model, setting('fusion', 'high')]), 'Fusion high');
  assert.equal(modelName([]), null);
});

test('an account taken off the list is not offered', () => {
  const accounts = {
    logins: [{ agent: 'codex', id: '1', name: 'work' }],
    in_use: [],
    removed_defaults: [] as string[],
  };
  assert.deepEqual(
    accountsOf('codex', accounts, 'home').map(({ name }) => name),
    ['home', 'work'],
  );
  assert.deepEqual(
    accountsOf('codex', { ...accounts, removed_defaults: ['codex'] }, 'home').map(
      ({ name }) => name,
    ),
    ['work'],
  );
});

test('an allowance is told by its windows, or else its first limit', () => {
  const hours = { label: '5 hour', window: '5h', used_fraction: 0.123 };
  const week = { label: '7 day', window: '7d', used_fraction: 0.4 };
  const model = { label: '7 day (one model)', window: '7d', used_fraction: 0.9 };
  assert.equal(usedWords([hours, model, week]), '5h 12% · 7d 40%');
  assert.equal(usedWords([{ label: 'Requests', used_fraction: 0.5 }]), 'requests 50%');
  assert.equal(usedWords([{ label: 'Requests', unlimited: true, used_fraction: 0 }]), '');
});
