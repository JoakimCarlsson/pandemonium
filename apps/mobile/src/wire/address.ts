import { DEFAULT_PORT } from './types.ts';

/** A server the app connects to. */
export interface Server {
  /** The address of its WebSocket, such as `ws://desk:6868/`. */
  url: string;
  /** The token that lets the app in. */
  token: string;
}

/** The WebSocket scheme each scheme a reader may type stands for. */
const SCHEMES: Record<string, 'ws' | 'wss'> = {
  ws: 'ws',
  http: 'ws',
  tcp: 'ws',
  wss: 'wss',
  https: 'wss',
};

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
