import { DEFAULT_PORT } from './types.ts';

/** A server the app connects to. */
export interface Server {
  /** What its machine is called. */
  name: string;
  /**
   * The addresses it is reached at, in the order they are tried: of its
   * WebSocket, such as `ws://192.168.1.5:6868/`, one for each network it is on,
   * then the one {@link reachAddress} gives for every other network.
   */
  urls: string[];
  /** The token that lets the app in. */
  token: string;
}

/** What the code a window shows says. */
export interface Pairing {
  /** What the server's machine is called. */
  name: string;
  /** The addresses to try. */
  urls: string[];
  /** The code that pairs the phone, once. */
  code: string;
}

/** The WebSocket scheme each scheme a reader may type stands for. */
const SCHEMES: Record<string, 'ws' | 'wss'> = {
  ws: 'ws',
  http: 'ws',
  tcp: 'ws',
  wss: 'wss',
  https: 'wss',
};

/** What the link in a window's code starts with. */
const PAIR = 'pandemonium://pair?';

/** What the address of a server on another network starts with. */
const REACH = 'reach:';

/**
 * The address of a server on another network.
 *
 * @param key - The key the server is known by, as 64 hexadecimal digits.
 * @param relay - The `https://` address of the relay it is found at, holding the relay's password when it has one.
 * @returns The address, or `null` when either is not what it should be.
 */
export function reachAddress(key: string, relay: string): string | null {
  return /^[0-9a-f]{64}$/.test(key) && /^https:\/\/[^\s/]+\/?$/.test(relay)
    ? `${REACH}${key}@${relay}`
    : null;
}

/**
 * Takes an address of {@link reachAddress} apart.
 *
 * @param url - Any address of a server.
 * @returns The key and the relay, or `null` for an address of another kind.
 */
export function readReach(url: string): { key: string; relay: string } | null {
  const at = url.indexOf('@');
  return url.startsWith(REACH) && at > 0
    ? { key: url.slice(REACH.length, at), relay: url.slice(at + 1) }
    : null;
}

/**
 * Reads the address of a server as a reader types it: `desk`, `100.64.0.2:7000`,
 * `[fd7a::1]:6868`, `tcp://desk:6868` or `https://desk.example.ts.net`.
 *
 * An address without a scheme is unencrypted, and an unencrypted one without a
 * port gets the port servers listen on by default.
 *
 * @param typed - What the reader typed.
 * @returns The WebSocket address, or `null` when `typed` is no address.
 */
export function readAddress(typed: string): string | null {
  const match = /^(?:([a-z]+):\/\/)?(\[[0-9a-f:.]+\]|[^\s/:?#@[\]]+)(?::(\d{1,5}))?\/?$/i.exec(
    typed.trim(),
  );
  if (!match) {
    return null;
  }
  const scheme = SCHEMES[(match[1] ?? 'ws').toLowerCase()];
  const port = match[3] ? Number(match[3]) : scheme === 'ws' ? DEFAULT_PORT : null;
  if (!scheme || (port !== null && (port < 1 || port > 65535))) {
    return null;
  }
  return `${scheme}://${match[2]}${port === null ? '' : `:${port}`}/`;
}

/**
 * What an address is called when nothing better is known: its host.
 *
 * @param url - The WebSocket address, as {@link readAddress} gives it.
 * @returns The host, without its scheme and port.
 */
export function hostOf(url: string): string {
  return url.replace(/^wss?:\/\//, '').replace(/(:\d+)?\/$/, '');
}

/**
 * The addresses to try a server at, in order.
 *
 * @param addresses - Its `host:port` on each network it is on.
 * @param key - The key it is known by on other networks, if it can be reached from them.
 * @param relay - The address of the relay it is found at there.
 * @returns The addresses, without those that are none.
 */
export function serverUrls(
  addresses: string[],
  key: string | null,
  relay: string | null,
): string[] {
  return [...addresses.map(readAddress), reachAddress(key ?? '', relay ?? '')].filter(
    (url) => url !== null,
  );
}

/**
 * Reads the link in the code a window shows.
 *
 * @param link - What the code holds.
 * @returns What it says, or `null` when it is no such link.
 */
export function readPairing(link: string): Pairing | null {
  if (!link.startsWith(PAIR)) {
    return null;
  }
  const said = new URLSearchParams(link.slice(PAIR.length));
  const code = said.get('code');
  const urls = serverUrls(said.getAll('at'), said.get('key'), said.get('relay'));
  const first = urls[0];
  if (!code || first === undefined || readReach(first)) {
    return null;
  }
  return { code, urls, name: said.get('name') || hostOf(first) };
}
