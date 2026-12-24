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

/** How light and how colourful the square of a workspace is, in OKLCH. */
const SQUARE = { lightness: 0.55, chroma: 0.14 };

/** One channel of a colour as two hex digits, from its linear light. */
function channel(light: number): string {
  const clipped = Math.min(Math.max(light, 0), 1);
  const shown = clipped <= 0.0031308 ? clipped * 12.92 : 1.055 * clipped ** (1 / 2.4) - 0.055;
  return Math.round(shown * 255)
    .toString(16)
    .padStart(2, '0');
}

/**
 * The colour of a workspace's square, which the same path always gets, here
 * and on the desktop.
 *
 * @param path - The folder of the workspace.
 * @returns The colour, as `#rrggbb`.
 */
export function squareColour(path: string): string {
  const hash = new TextEncoder()
    .encode(path)
    .reduce(
      (held, byte) => BigInt.asUintN(64, (held ^ BigInt(byte)) * 0x100000001b3n),
      0xcbf29ce484222325n,
    );
  const hue = (Number(hash % 360n) * Math.PI) / 180;
  const a = SQUARE.chroma * Math.cos(hue);
  const b = SQUARE.chroma * Math.sin(hue);
  const long = (SQUARE.lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const medium = (SQUARE.lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const short = (SQUARE.lightness - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return `#${channel(4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short)}${channel(
    -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
  )}${channel(-0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short)}`;
}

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
