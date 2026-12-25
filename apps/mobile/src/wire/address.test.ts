import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hostOf, readAddress, readPairing, readReach } from './address.ts';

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

test('a scanned code says where the server is and how to pair', () => {
  const link =
    'pandemonium://pair?code=ab12&at=192.168.1.5:6868&at=100.64.0.2:7000&name=Jo%27s%20desk';
  assert.deepEqual(readPairing(link), {
    code: 'ab12',
    urls: ['ws://192.168.1.5:6868/', 'ws://100.64.0.2:7000/'],
    name: "Jo's desk",
  });
  assert.equal(readPairing('pandemonium://pair?code=ab12&at=desk')?.name, 'desk');
  for (const other of ['https://example.com/', 'pandemonium://pair?code=ab12', 'desk:6868']) {
    assert.equal(readPairing(other), null, other);
  }
});

test('a scanned code says how to reach the server from another network', () => {
  const key = 'ab'.repeat(32);
  const link = `pandemonium://pair?code=ab12&at=desk&key=${key}&relay=https%3A%2F%2Frelay.example%2F`;
  const urls = readPairing(link)?.urls ?? [];
  assert.deepEqual(urls.map(readReach), [null, { key, relay: 'https://relay.example/' }]);
  assert.equal(readPairing(link.replace(key, 'ab'))?.urls.length, 1);
  const guarded = readPairing(link.replace('%2F%2F', '%2F%2F%3Aa%2540b%40'))?.urls[1] ?? '';
  assert.equal(readReach(guarded)?.relay, 'https://:a%40b@relay.example/');
});

test('an address is called by its host', () => {
  assert.equal(hostOf('ws://desk:6868/'), 'desk');
  assert.equal(hostOf('wss://desk.example.ts.net/'), 'desk.example.ts.net');
});

test('what is no address is refused', () => {
  for (const typed of ['', 'a b', 'ftp://desk', 'desk:99999', 'desk:0', 'desk/folder', 'me@desk']) {
    assert.equal(readAddress(typed), null, typed);
  }
});
