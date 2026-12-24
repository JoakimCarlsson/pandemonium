import { DEFAULT_PORT } from './types.ts';

/** A server the app connects to. */
export interface Server {
  /** What its machine is called. */
  name: string;
  /**
   * The addresses of its WebSocket, such as `ws://192.168.1.5:6868/`, one for
   * each network it is reached over, in the order they are tried.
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
  const urls = said
    .getAll('at')
    .map(readAddress)
    .filter((url) => url !== null);
  const first = urls[0];
  if (!code || first === undefined) {
    return null;
  }
  return { code, urls, name: said.get('name') || hostOf(first) };
}
