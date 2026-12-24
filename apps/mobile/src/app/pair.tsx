import { router, useLocalSearchParams } from 'expo-router';
import { Text } from 'react-native';

import { Button, Page } from '../components/controls.tsx';
import { usePairing } from '../session/usePairing.ts';
import { useTheme } from '../theme.ts';
import { hostOf, reachAddress, readAddress } from '../wire/address.ts';

/**
 * The screen a pairing link opens, such as from the phone's own camera. It
 * asks first, since any page or message can hold a link.
 *
 * @returns The screen.
 */
export default function Pair() {
  const theme = useTheme();
  const { code, at, key, relay, name } = useLocalSearchParams<{
    code?: string;
    at?: string | string[];
    key?: string;
    relay?: string;
    name?: string;
  }>();
  const { asking, problem, start } = usePairing();
  const near = [at ?? []]
    .flat()
    .map(readAddress)
    .filter((url) => url !== null);
  const far = reachAddress(key ?? '', relay ?? '');
  const urls = far ? [...near, far] : near;
  const first = near[0];
  const words = { color: theme.muted, fontSize: 16, lineHeight: 23, textAlign: 'center' } as const;
  if (!code || first === undefined) {
    return (
      <Page>
        <Text style={words}>This pairing link is not complete. Scan the code again.</Text>
        <Button label="Scan code" variant="primary" onPress={() => router.replace('/scan')} />
      </Page>
    );
  }
  const machine = name || hostOf(first);
  return (
    <Page>
      <Text style={{ color: theme.text, fontSize: 24, fontWeight: '700', textAlign: 'center' }}>
        Pair with {machine}?
      </Text>
      <Text style={words}>
        This phone will read and answer the agents on {near.map(hostOf).join(' or ')}. Pair only if
        you opened this code on your own computer.
      </Text>
      {problem ? (
        <Text
          accessibilityLiveRegion="polite"
          style={{ color: theme.danger, fontSize: 15, textAlign: 'center' }}
        >
          {problem}
        </Text>
      ) : null}
      <Button
        label={asking ? 'Pairing…' : 'Pair'}
        variant="primary"
        disabled={asking !== null}
        onPress={() => start({ code, urls, name: machine })}
      />
      <Button label="Cancel" onPress={() => router.replace('/')} />
    </Page>
  );
}
