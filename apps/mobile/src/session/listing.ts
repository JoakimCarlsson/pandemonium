import type { SessionInfo, Standing } from '../wire/types.ts';

/** The sessions that stand alike, under the name the list gives them. */
export interface Group {
  title: string;
  data: SessionInfo[];
}

/** What each standing is called in the list, the ones that need the reader first. */
const TITLES: [Standing, string][] = [
  ['waiting', 'Waiting for you'],
  ['working', 'Working'],
  ['idle', 'Idle'],
];

/**
 * Groups sessions by how they stand, those waiting for the reader first and
 * the latest changed first within each group.
 *
 * @param sessions - The sessions to list.
 * @returns The groups that hold any.
 */
export function grouped(sessions: readonly SessionInfo[]): Group[] {
  const latest = [...sessions].sort((one, other) => other.updated - one.updated);
  return TITLES.map(([standing, title]) => ({
    title,
    data: latest.filter((info) => (info.standing ?? 'idle') === standing),
  })).filter(({ data }) => data.length > 0);
}

/**
 * What the project of a session is called.
 *
 * @param info - The session.
 * @returns The name of the project's folder, or `Chat` for a session without one.
 */
export function projectOf(info: SessionInfo): string {
  return info.chat ? 'Chat' : (info.repository.split(/[\\/]/).findLast(Boolean) ?? 'Chat');
}

/**
 * How long ago something was, in few characters.
 *
 * @param then - When it was, in milliseconds since the epoch.
 * @param now - The time now, in the same terms.
 * @returns Such as `now`, `5m`, `3h` or `2d`.
 */
export function ago(then: number, now: number): string {
  const minutes = Math.floor((now - then) / 60_000);
  if (minutes < 1) {
    return 'now';
  }
  if (minutes < 60) {
    return `${minutes}m`;
  }
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}
