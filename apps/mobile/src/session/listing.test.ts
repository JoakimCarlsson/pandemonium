import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { SessionInfo } from '../wire/types.ts';
import { byDay, grouped, inside, parentOf, titleOf } from './listing.ts';

test('sessions are grouped by the calendar day they changed on, the latest first', () => {
  const now = new Date(2026, 11, 25, 0, 30).getTime();
  const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime();
  const sessions = [
    info(1, { updated: at(23, 23) }),
    info(2, { updated: at(24, 1) }),
    info(3, { updated: at(25, 0) }),
    info(4, { updated: at(24, 23) }),
  ];
  assert.deepEqual(
    byDay(sessions, now).map(({ title, data }) => [title, data.map(({ session }) => session)]),
    [
      ['Today', [3]],
      ['Yesterday', [4, 2]],
      ['Earlier', [1]],
    ],
  );
});

/** A session numbered `session`, as far as `said` says. */
function info(session: number, said: Partial<SessionInfo>): SessionInfo {
  return {
    session,
    agent: 'codex',
    repository: '/code/app',
    directory: '/code/app',
    branch: null,
    base: null,
    title: '',
    updated: session,
    last_seq: 0,
    running: false,
    ...said,
  };
}

test('only open workspaces are listed, with what waits for the reader first', () => {
  const sessions = [
    info(1, { standing: 'working' }),
    info(2, {}),
    info(3, { standing: 'waiting' }),
    info(4, { repository: '', chat: true }),
    info(6, {}),
    info(5, { repository: '/code/gone' }),
  ];
  assert.deepEqual(
    grouped(sessions, ['/code/lib', '/code/app']).map(({ title, data }) => [
      title,
      data.map(({ session }) => session),
    ]),
    [
      ['Chats', [4]],
      ['lib', []],
      ['app', [3, 1, 6, 2]],
    ],
  );
});

test('folders are walked up and down on any system', () => {
  assert.equal(parentOf('/home/jo'), '/home');
  assert.equal(parentOf('/home'), '/');
  assert.equal(parentOf('/'), null);
  assert.equal(parentOf('C:\\code'), 'C:\\');
  assert.equal(parentOf('C:\\'), null);
  assert.equal(inside('/', 'home'), '/home');
  assert.equal(inside('C:\\code', 'app'), 'C:\\code\\app');
});

test('a session is called by the first line of its prompt, cut at a word', () => {
  assert.equal(titleOf('  Fix it\nplease'), 'Fix it');
  assert.equal(titleOf(`${'word '.repeat(12)}`), 'word word word word word word word word');
});
