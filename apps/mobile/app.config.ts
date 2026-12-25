import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import type { ConfigContext, ExpoConfig } from 'expo/config';

/**
 * The version of the workspace, which the desktop and the phone app share.
 *
 * @returns The version in `Cargo.toml`.
 * @throws When the manifest cannot be read or names no version.
 */
function workspaceVersion(): string {
  const manifest = readFileSync(join(__dirname, '../../Cargo.toml'), 'utf8');
  const version = /^version = "(.+)"$/m.exec(manifest)?.[1];
  if (!version) {
    throw new Error('Cargo.toml names no version');
  }
  return version;
}

/**
 * Adds to `app.json` what differs between builds: the version, and the number
 * Android tells a newer build by, from `ANDROID_VERSION_CODE`.
 *
 * @param context - What Expo read from `app.json`.
 * @returns The app's configuration.
 */
export default function configure({ config }: ConfigContext): ExpoConfig {
  return {
    ...config,
    name: config.name ?? 'Pandemonium',
    slug: config.slug ?? 'pandemonium',
    version: workspaceVersion(),
    android: { ...config.android, versionCode: Number(process.env.ANDROID_VERSION_CODE ?? 1) },
  };
}
