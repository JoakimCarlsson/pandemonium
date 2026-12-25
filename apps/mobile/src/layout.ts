import { useWindowDimensions } from 'react-native';

/** The least width that has room for the sessions beside a conversation, in points. */
const WIDE = 680;

/** The widest a column of text is drawn, in points, so its lines stay easy to read. */
export const COLUMN = 720;

/** How wide the sessions are when they stand beside a conversation, in points. */
export const PANE = 320;

/**
 * Whether the window has room for the sessions beside a conversation, as an
 * unfolded phone or a tablet has.
 *
 * @returns Whether it has; the screen is drawn again when that changes.
 */
export function useWide(): boolean {
  return useWindowDimensions().width >= WIDE;
}
