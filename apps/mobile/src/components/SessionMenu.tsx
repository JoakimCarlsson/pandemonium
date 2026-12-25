import { router } from 'expo-router';
import { useState } from 'react';

import { feelDone, feelFailure } from '../haptics.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import type { SessionInfo } from '../wire/types.ts';
import { Sheet, type Row } from './Sheet.tsx';

/** What the menu shows: what can be done, a question before something is lost, or work under way. */
type Stage = 'menu' | 'uncommitted' | 'delete' | 'busy';

/**
 * The menu of a session that was held: marks it as unread or read, archives it
 * or deletes it, or only deletes it when it is archived. It asks first when
 * something would be lost.
 *
 * @param props - The session, whether it is the one shown beside the list, and
 * what closes the menu.
 * @returns The menu.
 */
export function SessionMenu({
  info,
  selected,
  onClose,
}: {
  info: SessionInfo;
  selected: boolean;
  onClose: () => void;
}) {
  const { workbench } = useServer();
  const { session, title } = info;
  const unread = useSnapshot((snapshot) => snapshot.unread.includes(session));
  const [stage, setStage] = useState<Stage>('menu');
  const [problem, setProblem] = useState<string>();

  /** Runs `work`, which tells whether the session went, and closes the menu when it did. */
  const attempt = async (work: Promise<boolean> | undefined) => {
    setProblem(undefined);
    setStage('busy');
    try {
      if (!(await work)) {
        setStage('uncommitted');
        return;
      }
      feelDone();
      onClose();
      if (selected) {
        router.dismissTo('/');
      }
    } catch (error) {
      feelFailure();
      setProblem(error instanceof Error ? error.message : 'The request failed');
      setStage('menu');
    }
  };

  const cancel: Row = { key: 'cancel', name: 'Cancel', icon: 'close', onPick: onClose };
  const files = info.chat
    ? ', with its folder and the files in it'
    : info.closed
      ? ''
      : ', with its worktree and the changes in it';
  const { heading, words, rows }: { heading: string; words?: string; rows: Row[] } = {
    menu: {
      heading: title,
      words: problem,
      rows: [
        ...(info.closed
          ? []
          : [
              {
                key: 'unread',
                name: unread ? 'Mark as read' : 'Mark as unread',
                icon: unread ? ('mail-open-outline' as const) : ('mail-unread-outline' as const),
                onPick: () => {
                  workbench?.markUnread(session, !unread);
                  onClose();
                },
              },
              {
                key: 'archive',
                name: 'Archive',
                icon: 'archive-outline' as const,
                onPick: () => attempt(workbench?.archive(session, false)),
              },
            ]),
        {
          key: 'delete',
          name: 'Delete',
          icon: 'trash-outline' as const,
          danger: true,
          onPick: () => setStage('delete'),
        },
      ],
    },
    uncommitted: {
      heading: `Archive ${title} with changes that are not committed?`,
      words: 'Its worktree is removed with the changes in it. They are lost when it is archived.',
      rows: [
        {
          key: 'archive',
          name: 'Archive',
          icon: 'archive-outline' as const,
          danger: true,
          onPick: () => attempt(workbench?.archive(session, true)),
        },
        cancel,
      ],
    },
    delete: {
      heading: `Delete ${title} for good?`,
      words: `Its conversation and everything saved for it are deleted${files}. This cannot be undone.`,
      rows: [
        {
          key: 'delete',
          name: 'Delete',
          icon: 'trash-outline' as const,
          danger: true,
          onPick: () => attempt(workbench?.remove(session)),
        },
        cancel,
      ],
    },
    busy: { heading: title, words: 'Working…', rows: [] },
  }[stage];
  return <Sheet title={heading} detail={words} rows={rows} onClose={onClose} />;
}
