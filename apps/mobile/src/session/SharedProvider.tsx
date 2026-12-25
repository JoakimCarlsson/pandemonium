import { useIncomingShare } from 'expo-sharing';
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import { Platform } from 'react-native';

import { readPicture, type Picture } from './pictures.ts';

/** Pictures another app shared with this one. */
export interface Shared {
  pictures: Picture[];
  /** Why some or all of them could not be read, or `null`. */
  problem: string | null;
  /** The composer they go to, or `null` until the reader picked one. */
  place: string | null;
}

/** What was shared and has not reached a composer yet, and how to change it. */
interface Held {
  shared: Shared | null;
  /** Sends what was shared to the composer called `place`. */
  give(place: string): void;
  /** Lets go of what was shared. */
  drop(): void;
}

const Context = createContext<Held | null>(null);

/** Takes in what other apps share, and hands over the pictures in it as soon as they are read. */
function Incoming({ onShared }: { onShared: (shared: Shared) => void }) {
  const { resolvedSharedPayloads, clearSharedPayloads, error } = useIncomingShare();

  useEffect(() => {
    if (error) {
      onShared({ pictures: [], problem: error.message, place: null });
      clearSharedPayloads();
      return;
    }
    const files = resolvedSharedPayloads.filter(({ contentType }) => contentType === 'image');
    if (files.length === 0) {
      return;
    }
    Promise.allSettled(
      files.map(({ contentUri, value, originalName }) =>
        readPicture(contentUri ?? value, originalName),
      ),
    ).then((read) => {
      const pictures = read.flatMap((one) => (one.status === 'fulfilled' ? [one.value] : []));
      const problem = pictures.length < files.length ? 'Not every picture could be read' : null;
      clearSharedPayloads();
      onShared({ pictures, problem, place: null });
    });
  }, [resolvedSharedPayloads, clearSharedPayloads, error, onShared]);

  return null;
}

/**
 * Holds what other apps share with this one until it reaches a composer.
 *
 * @param props - The screens.
 * @returns The screens with what was shared in reach.
 */
export function SharedProvider({ children }: { children: ReactNode }) {
  const [shared, setShared] = useState<Shared | null>(null);
  const give = useCallback(
    (place: string) => setShared((held) => (held ? { ...held, place } : null)),
    [],
  );
  const drop = useCallback(() => setShared(null), []);
  const value = useMemo(() => ({ shared, give, drop }), [shared, give, drop]);
  return (
    <Context value={value}>
      {Platform.OS === 'android' ? <Incoming onShared={setShared} /> : null}
      {children}
    </Context>
  );
}

/**
 * What other apps shared.
 *
 * @returns What was shared and has not reached a composer, and how to change it.
 * @throws When used outside {@link SharedProvider}.
 */
export function useShared(): Held {
  const held = useContext(Context);
  if (!held) {
    throw new Error('useShared needs a SharedProvider around it');
  }
  return held;
}
