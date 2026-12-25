/**
 * Leads a link into the app to a screen. A share comes as a link of its own,
 * which is no screen: the app stays where it is and asks where the pictures go.
 *
 * @param link - The link, and whether the app was started with it.
 * @returns The path of the screen, or `null` to stay.
 */
export function redirectSystemPath({
  path,
  initial,
}: {
  path: string;
  initial: boolean;
}): string | null {
  if (path.includes('expo-sharing')) {
    return initial ? '/' : null;
  }
  return path;
}
