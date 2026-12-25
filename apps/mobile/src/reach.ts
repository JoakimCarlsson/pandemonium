import { requireOptionalNativeModule, type NativeModule } from 'expo';

import { readReach } from './wire/address.ts';

/** How a connection from another network travels: straight to the computer, or through the relay. */
export type Route = 'direct' | 'relayed';

/** The app's own native module, in `modules/reach`. */
declare class ReachModule extends NativeModule<{ onNetworkChange: () => void }> {
  open(key: string, relay: string): Promise<number>;
  route(): Route | null;
}

/** The module, or `null` on a system it is not built for. */
const native = requireOptionalNativeModule<ReachModule>('Reach');

/**
 * Gives the WebSocket address a server is reached at, opening the way to it when
 * it is on another network.
 *
 * @param url - One of the server's addresses.
 * @returns The WebSocket address.
 * @throws When the way cannot be opened.
 */
export async function dial(url: string): Promise<string> {
  const reach = readReach(url);
  if (!reach) {
    return url;
  }
  if (!native) {
    throw new Error('This phone cannot connect from another network yet');
  }
  return `ws://127.0.0.1:${await native.open(reach.key, reach.relay)}/`;
}

/**
 * How the connection from another network travels now.
 *
 * @returns The route, or `null` when there is no such connection.
 */
export function route(): Route | null {
  return native?.route() ?? null;
}

/**
 * Has `listener` called whenever the phone joins or leaves a network.
 *
 * @param listener - What to call.
 * @returns What stops it being called.
 */
export function onNetworkChange(listener: () => void): () => void {
  const watching = native?.addListener('onNetworkChange', listener);
  return () => watching?.remove();
}
