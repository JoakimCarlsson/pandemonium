import { readReach, type Pairing, type Server } from './address.ts';
import type { Dial } from './client.ts';
import { VERSION, type ServerMessage } from './types.ts';

/**
 * How long an address on a network the phone may be on has to answer, and one
 * on another network, in milliseconds.
 */
const PATIENCE = { near: 4_000, far: 15_000 };

/** The server answered and turned the phone away, so no other address will do better. */
class Refused extends Error {}

/**
 * Asks the server at the WebSocket address `url` to pair the phone.
 *
 * @param patience - How long it has to answer, in milliseconds.
 * @returns The token the phone is let in with from now on.
 * @throws {Refused} When the server turns the phone away.
 * @throws When the address does not answer.
 */
function ask(url: string, patience: number, code: string, name: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    const timer = setTimeout(() => end(() => reject(new Error('No answer'))), patience);

    /** Lets go of the connection, then settles with `settle`. */
    const end = (settle: () => void) => {
      clearTimeout(timer);
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
      settle();
    };

    socket.onopen = () =>
      socket.send(JSON.stringify({ type: 'pair', version: VERSION, code, name }));
    socket.onclose = () => end(() => reject(new Error('The connection was closed')));
    socket.onerror = () => end(() => reject(new Error('The server could not be reached')));
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(String(data)) as ServerMessage;
      if (message.type === 'paired') {
        end(() => resolve(message.token));
      } else if (message.type === 'denied') {
        end(() => reject(new Refused(message.reason)));
      }
    };
  });
}

/**
 * Pairs the phone with the server whose code was scanned, trying each of its
 * addresses in turn.
 *
 * @param pairing - What the code says.
 * @param phone - What the phone calls itself.
 * @param dial - Gives the WebSocket address an address is reached at.
 * @returns The server, with its addresses in the order the code gave them.
 * @throws When the server turns the phone away or no address answers; the
 * message says which.
 */
export async function pair(pairing: Pairing, phone: string, dial: Dial): Promise<Server> {
  for (const url of pairing.urls) {
    try {
      const patience = readReach(url) ? PATIENCE.far : PATIENCE.near;
      const token = await ask(await dial(url), patience, pairing.code, phone);
      return { name: pairing.name, urls: pairing.urls, token };
    } catch (error) {
      if (error instanceof Refused) {
        throw new Error(`${pairing.name} refused: ${error.message}`, { cause: error });
      }
    }
  }
  throw new Error(
    `${pairing.name} did not answer. Check that the phone is on the same Wi-Fi or Tailscale network, and that a firewall on the computer lets it in.`,
  );
}
