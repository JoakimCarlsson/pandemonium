import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { SessionInfo } from '../wire/types.ts';
import { grouped, inside, parentOf, titleOf } from './listing.ts';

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

test('every project is listed, with the sessions that wait before them', () => {
  const sessions = [
    info(1, { standing: 'working' }),
    info(2, {}),
    info(3, { standing: 'waiting' }),
    info(4, { repository: '', chat: true }),
    info(5, { repository: '/code/gone' }),
  ];
  assert.deepEqual(
    grouped(sessions, ['/code/lib', '/code/app']).map(({ title, data }) => [
      title,
      data.map(({ session }) => session),
    ]),
    [
      ['Waiting for you', [3]],
      ['lib', []],
      ['app', [1, 2]],
      ['gone', [5]],
      ['Chats', [4]],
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
