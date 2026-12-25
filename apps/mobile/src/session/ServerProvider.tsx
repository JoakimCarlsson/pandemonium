import * as SecureStore from 'expo-secure-store';
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from 'react';
import { AppState } from 'react-native';

import { onNetworkChange } from '../reach.ts';
import type { Server } from '../wire/address.ts';
import type { SessionInfo } from '../wire/types.ts';
import { Workbench, type Snapshot, type Store } from './workbench.ts';

/** Where the server is kept in the phone's keychain. */
const KEY = 'server';

/** Where the sessions marked as unread are kept. */
const UNREAD = 'unread';

/** The server the app is set to, and how to change it. */
interface Chosen {
  /** The server, `null` when none is set, or `undefined` while the keychain is read. */
  server: Server | null | undefined;
  /** What is held of the server, when one is set. */
  workbench: Workbench | null;
  /** Keeps `server` and connects to it, or forgets the one held when it is `null`. */
  choose(server: Server | null): Promise<void>;
}

const Context = createContext<Chosen | null>(null);

/** Reads the server kept in the keychain, or `null` when there is none that can be read. */
async function kept(): Promise<Server | null> {
  try {
    const text = await SecureStore.getItemAsync(KEY);
    const held = text ? (JSON.parse(text) as Server) : null;
    return held?.urls?.length ? held : null;
  } catch {
    return null;
  }
}

/** Reads the sessions marked as unread, none when they cannot be read. */
async function keptUnread(): Promise<number[]> {
  try {
    return JSON.parse((await SecureStore.getItemAsync(UNREAD)) ?? '[]') as number[];
  } catch {
    return [];
  }
}

/** Keeps what the workbench holds for the next start of the app. */
const store: Store = {
  unread: (unread) => {
    SecureStore.setItemAsync(UNREAD, JSON.stringify(unread)).catch(() => undefined);
  },
  server: (server) => {
    SecureStore.setItemAsync(KEY, JSON.stringify(server)).catch(() => undefined);
  },
};

/**
 * Holds the connection to the server the app is set to, for every screen inside.
 *
 * @param props - The screens.
 * @returns The screens with the server in reach.
 */
export function ServerProvider({ children }: { children: ReactNode }) {
  const [server, setServer] = useState<Server | null>();
  const [workbench, setWorkbench] = useState<Workbench | null>(null);

  useEffect(() => {
    Promise.all([kept(), keptUnread()]).then(([found, unread]) => {
      setWorkbench(found ? new Workbench(found, unread, store) : null);
      setServer(found);
    });
  }, []);

  useEffect(() => {
    if (!workbench) {
      return;
    }
    workbench.client.start();
    const watching = AppState.addEventListener('change', (state) => {
      if (state === 'active') {
        workbench.client.wake('away');
      }
    });
    const stopWatching = onNetworkChange(() => workbench.client.wake('moved'));
    return () => {
      stopWatching();
      watching.remove();
      workbench.close();
    };
  }, [workbench]);

  const choose = useCallback(async (chosen: Server | null) => {
    if (chosen) {
      await SecureStore.setItemAsync(KEY, JSON.stringify(chosen));
    } else {
      await SecureStore.deleteItemAsync(KEY);
    }
    await SecureStore.deleteItemAsync(UNREAD);
    setWorkbench(chosen ? new Workbench(chosen, [], store) : null);
    setServer(chosen);
  }, []);

  const value = useMemo(() => ({ server, workbench, choose }), [server, workbench, choose]);
  return <Context value={value}>{children}</Context>;
}

/**
 * The server the app is set to.
 *
 * @returns The server and how to change it.
 * @throws When used outside {@link ServerProvider}.
 */
export function useServer(): Chosen {
  const chosen = useContext(Context);
  if (!chosen) {
    throw new Error('useServer needs a ServerProvider around it');
  }
  return chosen;
}

/** What is drawn while no server is set. */
const NOTHING: Snapshot = {
  connection: { state: 'connecting' },
  sessions: null,
  closed: [],
  unread: [],
  projects: [],
  agents: [],
  choices: [],
  accounts: { logins: [], in_use: [], removed_defaults: [] },
  own: {},
  offers: {},
  allowances: {},
  mode: null,
  conversations: {},
};

/** Subscribes to nothing. */
const unwatched = () => () => undefined;

/** The snapshot while no server is set. */
const nothing = () => NOTHING;

/**
 * What the server knows of one session, archived or not, drawing again when that changes.
 *
 * @param session - The session's number.
 * @returns The session, or `undefined` when the server did not list it.
 */
export function useSession(session: number): SessionInfo | undefined {
  return useSnapshot(({ sessions, closed }) => {
    const sought = (held: SessionInfo) => held.session === session;
    return sessions?.find(sought) ?? closed.find(sought);
  });
}

/**
 * A part of what the server's sessions look like now, drawing again when that part changes.
 *
 * @param select - Picks the part; it must return the same value for the same snapshot.
 * @returns The part.
 */
export function useSnapshot<Part>(select: (snapshot: Snapshot) => Part): Part {
  const { workbench } = useServer();
  const current = workbench?.current ?? nothing;
  return useSyncExternalStore(workbench?.subscribe ?? unwatched, () => select(current()));
}
