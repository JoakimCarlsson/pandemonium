import type { Accounts, Choice, Limit, Setting } from '../wire/types.ts';

/** The setting that has several models work together. */
export const FUSION = 'fusion';

/** The names of the agents whose id does not spell it. */
const NAMES: Record<string, string> = { 'claude-code': 'Claude', openrouter: 'OpenRouter' };

/** An account of an agent. */
export interface Account {
  /** The login's id, or `null` for the agent's own. */
  login: string | null;
  name: string;
}

/**
 * What an agent is called.
 *
 * @param id - What the server keeps it under, such as `codex`.
 * @returns Its name, such as `Codex`.
 */
export function agentName(id: string): string {
  return (
    NAMES[id] ??
    id
      .split('-')
      .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ')
  );
}

/**
 * The settings a new session of an agent starts with: what the agent offers,
 * set to what the reader last chose. A choice the agent no longer offers is
 * left out.
 *
 * @param settings - What the agent offers.
 * @param agent - The agent.
 * @param choices - What the reader chose for every agent.
 * @param mode - The mode agents start in when none was chosen, if the computer is set to one.
 * @returns The settings.
 */
export function chosenSettings(
  settings: readonly Setting[],
  agent: string,
  choices: readonly Choice[],
  mode: string | null,
): Setting[] {
  return settings.map((setting) => {
    const chosen =
      choices.find(([owner, id]) => owner === agent && id === setting.id)?.[2] ??
      (setting.id === 'mode' ? mode : null);
    return setting.picks.some(({ value }) => value === chosen)
      ? { ...setting, current: chosen ?? setting.current }
      : setting;
  });
}

/**
 * The choices with one changed or added.
 *
 * @param choices - The choices so far.
 * @param change - The one to change.
 * @returns The new choices.
 */
export function withChoice(choices: readonly Choice[], change: Choice): Choice[] {
  const [agent, id] = change;
  return [...choices.filter((held) => held[0] !== agent || held[1] !== id), change];
}

/**
 * The accounts an agent can run as.
 *
 * @param agent - The agent.
 * @param accounts - The accounts added on the computer.
 * @param own - Who the agent is signed in as by itself, or `null` when it is not.
 * @returns Its own account first, unless it has none or it was taken off the list, then those added.
 */
export function accountsOf(agent: string, accounts: Accounts, own: string | null): Account[] {
  const added = accounts.logins
    .filter((login) => login.agent === agent)
    .map(({ id, name }) => ({ login: id, name }));
  return own !== null && !accounts.removed_defaults.includes(agent)
    ? [{ login: null, name: own }, ...added]
    : added;
}

/**
 * The login new sessions of an agent run as.
 *
 * @param agent - The agent.
 * @param accounts - The accounts added on the computer.
 * @returns The login's id, or `null` for the agent's own.
 */
export function loginOf(agent: string, accounts: Accounts): string | null {
  return accounts.in_use.find(([owner]) => owner === agent)?.[1] ?? null;
}

/**
 * What a setting's value is called.
 *
 * @param setting - The setting.
 * @returns The name of its value.
 */
export function valueName(setting: Setting): string {
  const name = setting.picks.find(({ value }) => value === setting.current)?.name;
  return (name ?? setting.current).replace(' (recommended)', '');
}

/**
 * What answers the next prompt: the model, or fusion while it is on.
 *
 * @param settings - The agent's settings.
 * @returns Such as `gpt-6.3-astra`, `Fusion` or `Fusion High`; `null` when no model can be chosen.
 */
export function modelName(settings: readonly Setting[]): string | null {
  const model = settings.find(({ category }) => category === 'model');
  const fusion = settings.find(({ id }) => id === FUSION);
  if (fusion && fusion.current !== 'off') {
    return fusion.current === 'standard' ? 'Fusion' : `Fusion ${valueName(fusion)}`;
  }
  return model ? valueName(model) : null;
}

/**
 * How much of an account's allowance is used, in a few words: its five-hour
 * and weekly windows, or else the first limit it has.
 *
 * @param limits - The limits of the account.
 * @returns Such as `5h 12% · 7d 40%`, empty when nothing is known.
 */
export function usedWords(limits: readonly Limit[]): string {
  const known = limits.flatMap((limit) =>
    limit.unlimited || limit.used_fraction == null
      ? []
      : [{ ...limit, percent: `${Math.round(limit.used_fraction * 100)}%` }],
  );
  const wide = known.filter(({ label }) => !label.includes('('));
  const hours = wide.find(({ window }) => window === '5h');
  const week = wide.find(({ window }) => window === '7d' || window === '1w');
  const windows = [hours && `5h ${hours.percent}`, week && `7d ${week.percent}`].filter(Boolean);
  const [first] = known;
  return windows.length > 0
    ? windows.join(' · ')
    : first
      ? `${first.label.toLowerCase()} ${first.percent}`
      : '';
}
