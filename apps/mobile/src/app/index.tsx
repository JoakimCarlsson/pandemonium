import { Redirect, router } from 'expo-router';

import { Empty } from '../components/controls.tsx';
import { SessionList } from '../components/SessionList.tsx';
import { useWide } from '../layout.ts';
import { useServer } from '../session/ServerProvider.tsx';

/**
 * The first screen: the sessions of the server, or room for one when the
 * sessions stand beside it.
 *
 * @returns The screen, or the one that connects to a server when none is set.
 */
export default function Sessions() {
  const wide = useWide();
  const { server } = useServer();
  if (server === undefined) {
    return null;
  }
  if (server === null) {
    return <Redirect href="/connect" />;
  }
  return wide ? (
    <Empty text="Pick a session to read it here." />
  ) : (
    <SessionList onOpen={(session) => router.push(`/session/${session}`)} />
  );
}
