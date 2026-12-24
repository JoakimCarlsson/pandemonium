import assert from 'node:assert/strict';
import { test } from 'node:test';

import { readAddress } from './address.ts';

test('addresses are read as they are typed', () => {
  const read = {
    desk: 'ws://desk:6868/',
    ' 100.64.0.2:7000 ': 'ws://100.64.0.2:7000/',
    '[fd7a::1]': 'ws://[fd7a::1]:6868/',
    'tcp://desk:6868': 'ws://desk:6868/',
    'https://desk.example.ts.net': 'wss://desk.example.ts.net/',
    'ws://desk:6868/': 'ws://desk:6868/',
  };
  for (const [typed, url] of Object.entries(read)) {
    assert.equal(readAddress(typed), url);
  }
});

test('what is no address is refused', () => {
  for (const typed of ['', 'a b', 'ftp://desk', 'desk:99999', 'desk:0', 'desk/folder', 'me@desk']) {
    assert.equal(readAddress(typed), null, typed);
  }
});
