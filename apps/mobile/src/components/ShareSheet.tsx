import type { Href } from 'expo-router';

import { nameOf, projectOf } from '../session/listing.ts';
import { useSnapshot } from '../session/ServerProvider.tsx';
import { useShared } from '../session/SharedProvider.tsx';
import { newPlace, sessionPlace } from '../session/usePictures.ts';
import { Sheet, type Row } from './Sheet.tsx';

/**
 * Asks which prompt the pictures another app shared go into: that of a new
 * chat or session, or that of a session on the list, the latest changed first.
 *
 * @param props - What leads to the screen of the prompt.
 * @returns The sheet, or nothing while nothing was shared.
 */
export function ShareSheet({ go }: { go: (href: Href) => void }) {
  const { shared, give, drop } = useShared();
  const sessions = useSnapshot((snapshot) => snapshot.sessions);
  const projects = useSnapshot((snapshot) => snapshot.projects);
  if (!shared || shared.place !== null) {
    return null;
  }

  /** Puts the pictures into the prompt called `place`, on the screen at `href`. */
  const pick = (place: string, href: Href) => () => {
    give(place);
    go(href);
  };

  const rows: Row[] = [
    {
      key: 'chat',
      name: 'New chat',
      icon: 'chatbubble-outline',
      onPick: pick(newPlace(null), '/new'),
    },
    ...projects.map((project): Row => ({
      key: `new ${project}`,
      name: `New session in ${nameOf(project)}`,
      icon: 'add',
      onPick: pick(newPlace(project), { pathname: '/new', params: { project } }),
    })),
    ...(sessions ?? [])
      .filter(({ chat, repository }) => chat || projects.includes(repository))
      .sort((one, other) => other.updated - one.updated)
      .map((info): Row => ({
        key: `${info.session}`,
        name: info.title,
        description: projectOf(info),
        onPick: pick(sessionPlace(info.session), `/session/${info.session}`),
      })),
  ];
  const { length } = shared.pictures;
  const waiting = !sessions && length > 0;
  return (
    <Sheet
      title={length === 1 ? 'Add the picture to' : length ? `Add ${length} pictures to` : 'Shared'}
      detail={shared.problem ?? (waiting ? 'Waiting for the computer…' : undefined)}
      rows={waiting || length === 0 ? [] : rows}
      onClose={drop}
    />
  );
}
