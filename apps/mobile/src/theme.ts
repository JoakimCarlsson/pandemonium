import { Platform, useColorScheme } from 'react-native';

/** The colours of one appearance, by the role each plays, as the desktop app names them. */
export interface Theme {
  background: string;
  surface: string;
  /** What can be typed in or pressed, over either surface. */
  raised: string;
  surfaceActive: string;
  border: string;
  text: string;
  muted: string;
  subtle: string;
  accent: string;
  onAccent: string;
  success: string;
  danger: string;
  warning: string;
  added: string;
  removed: string;
}

/** Near-black surfaces under light grey text. */
const DARK: Theme = {
  background: '#1a1b1c',
  surface: '#202122',
  raised: '#2a2b2d',
  surfaceActive: '#343536',
  border: '#2a2b2c',
  text: '#d6d6d6',
  muted: '#9a9a9a',
  subtle: '#7c7c7c',
  accent: '#d6d6d6',
  onAccent: '#1a1b1c',
  success: '#6fb98a',
  danger: '#d9806f',
  warning: '#d7b46a',
  added: '#6fb98a24',
  removed: '#d9806f24',
};

/** Light grey surfaces under dark grey text. */
const LIGHT: Theme = {
  background: '#fbfbfb',
  surface: '#f4f4f5',
  raised: '#e9e9ec',
  surfaceActive: '#d8d8dc',
  border: '#e2e2e6',
  text: '#26272a',
  muted: '#5f6165',
  subtle: '#7b7d82',
  accent: '#2a2a2a',
  onAccent: '#fbfbfb',
  success: '#1f8a4c',
  danger: '#c4412c',
  warning: '#a66f00',
  added: '#1f8a4c1f',
  removed: '#c4412c1f',
};

/** The font code is set in. */
export const MONO = Platform.select({ ios: 'Menlo', default: 'monospace' });

/**
 * The colours of the appearance the phone is set to.
 *
 * @returns The theme to draw with.
 */
export function useTheme(): Theme {
  return useColorScheme() === 'light' ? LIGHT : DARK;
}
