import { router } from 'expo-router';
import { useState } from 'react';
import { Platform } from 'react-native';

import { dial } from '../reach.ts';
import type { Pairing } from '../wire/address.ts';
import { pair } from '../wire/pair.ts';
import { useServer } from './ServerProvider.tsx';

/** What the phone calls itself to the server: its maker and model where the system tells them. */
function phoneName(): string {
  if (Platform.OS === 'android') {
    const { Manufacturer, Model } = Platform.constants;
    return `${Manufacturer} ${Model}`;
  }
  return Platform.OS === 'ios' && Platform.isPad ? 'iPad' : 'iPhone';
}

/** How pairing with a server goes. */
interface Progress {
  /** What the machine being paired with is called, while it is being asked. */
  asking: string | null;
  /** Why pairing failed, once it did. */
  problem: string | null;
  /** Pairs with the server a code names, then shows its sessions. */
  start(pairing: Pairing): Promise<void>;
  /** Forgets that pairing failed. */
  clear(): void;
}

/**
 * Pairs the phone with a server and connects to it.
 *
 * @returns How it goes, and what starts it.
 */
export function usePairing(): Progress {
  const { choose } = useServer();
  const [asking, setAsking] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const start = async (pairing: Pairing) => {
    setAsking(pairing.name);
    setProblem(null);
    try {
      await choose(await pair(pairing, phoneName(), dial));
      if (router.canDismiss()) {
        router.dismissAll();
      }
      router.replace('/');
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'Pairing failed');
      setAsking(null);
    }
  };

  return { asking, problem, start, clear: () => setProblem(null) };
}
