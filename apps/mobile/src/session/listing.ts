import type { SessionInfo } from '../wire/types.ts';

/** What the list calls the sessions that belong to no project. */
export const CHATS = 'Chats';

/** Sessions listed together. */
export interface Group {
  key: string;
  title: string;
  /** Where a session started from the group works: a project's folder, `null` for a chat, or `undefined` when none is started from it. */
  start: string | null | undefined;
  data: SessionInfo[];
}

/** The most characters a title made from a prompt has. */
const TITLE = 40;

/**
 * Groups sessions by their project, after those of any project that wait for
 * the reader. In each group the ones at work come first, then the latest changed.
 *
 * @param sessions - The sessions to list.
 * @param projects - The folders of the projects, which are listed with or without sessions.
 * @returns The groups: the waiting ones when there are any, every project, then the chats.
 */
export function grouped(sessions: readonly SessionInfo[], projects: readonly string[]): Group[] {
  const latest = [...sessions].sort(
    (one, other) =>
      Number(other.standing === 'working') - Number(one.standing === 'working') ||
      other.updated - one.updated,
  );
  const waiting = latest.filter(({ standing }) => standing === 'waiting');
  const others = latest.filter(({ standing }) => standing !== 'waiting');
  const worked = others.filter(({ chat }) => !chat).map(({ repository }) => repository);
  const groups: Group[] = [...new Set([...projects, ...worked])].map((project) => ({
    key: `project:${project}`,
    title: nameOf(project),
    start: project,
    data: others.filter((info) => !info.chat && info.repository === project),
  }));
  groups.push({
    key: 'chats',
    title: CHATS,
    start: null,
    data: others.filter(({ chat }) => chat),
  });
  return waiting.length > 0
    ? [{ key: 'waiting', title: 'Waiting for you', start: undefined, data: waiting }, ...groups]
    : groups;
}

/**
 * What a folder is called.
 *
 * @param path - The folder.
 * @returns The last name in its path, or the path when it has none.
 */
export function nameOf(path: string): string {
  return path.split(/[\\/]/).findLast(Boolean) ?? path;
}

/**
 * What the project of a session is called.
 *
 * @param info - The session.
 * @returns The name of the project's folder, or `Chat` for a session without one.
 */
export function projectOf(info: SessionInfo): string {
  return info.chat ? 'Chat' : nameOf(info.repository);
}

/**
 * What an agent is called.
 *
 * @param id - What the server keeps it under, such as `claude-code`.
 * @returns Its name, such as `Claude Code`.
 */
export function agentName(id: string): string {
  return id
    .split('-')
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(' ');
}

/**
 * What a session is called until its agent names it: the first line of its
 * prompt, cut at a word when it is long.
 *
 * @param prompt - The first prompt.
 * @returns The title.
 */
export function titleOf(prompt: string): string {
  const line = prompt.trim().split('\n')[0]?.trim() ?? '';
  const letters = [...line];
  if (letters.length <= TITLE) {
    return line;
  }
  const cut = letters.slice(0, TITLE).join('');
  const space = cut.lastIndexOf(' ');
  return space > 0 ? cut.slice(0, space) : cut;
}

/**
 * The folder a folder is in.
 *
 * @param path - The absolute path of the folder.
 * @returns The path of the one around it, or `null` for the outermost.
 */
export function parentOf(path: string): string | null {
  const cut = path.search(/[\\/][^\\/]+[\\/]?$/);
  return cut < 0 ? null : path.slice(0, cut + 1).replace(/(?<=[^:\\/])[\\/]$/, '');
}

/**
 * The path of a folder inside another.
 *
 * @param path - The absolute path of the outer folder.
 * @param name - The name of the inner one.
 * @returns The path of the inner one.
 */
export function inside(path: string, name: string): string {
  const slash = path.includes('\\') ? '\\' : '/';
  return /[\\/]$/.test(path) ? path + name : path + slash + name;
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
