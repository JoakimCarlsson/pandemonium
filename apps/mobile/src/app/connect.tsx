import { router } from 'expo-router';
import { useEffect, useState } from 'react';
import { Image, Text, View } from 'react-native';

import { Button, Field, Page } from '../components/controls.tsx';
import { route, type Route } from '../reach.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import { hostOf, readAddress } from '../wire/address.ts';

/** The form for a server started by hand with a token of its own. */
function ByHand() {
  const theme = useTheme();
  const { choose } = useServer();
  const [address, setAddress] = useState('');
  const [token, setToken] = useState('');
  const [problem, setProblem] = useState<string | null>(null);

  /** Reads what was typed and connects to it. */
  const connect = () => {
    const url = readAddress(address);
    if (!url) {
      setProblem('That is not an address. Try desk:6868 or 100.64.0.2:6868.');
      return;
    }
    choose({ name: hostOf(url), urls: [url], token: token.trim() }).then(
      () => router.replace('/'),
      () => setProblem('The phone could not keep the server.'),
    );
  };

  return (
    <View style={{ gap: 12 }}>
      <Field
        accessibilityLabel="Address"
        placeholder="Address, such as desk:6868"
        autoCapitalize="none"
        autoCorrect={false}
        keyboardType="url"
        value={address}
        onChangeText={setAddress}
      />
      <Field
        accessibilityLabel="Token"
        placeholder="Token the server was started with"
        autoCapitalize="none"
        autoCorrect={false}
        secureTextEntry
        value={token}
        onChangeText={setToken}
        onSubmitEditing={connect}
      />
      {problem ? (
        <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 14 }}>
          {problem}
        </Text>
      ) : null}
      <Button label="Connect" disabled={!address.trim() || !token.trim()} onPress={connect} />
    </View>
  );
}

/** How often the route is looked at while the screen is open, in milliseconds. */
const LOOK = 1_000;

/** How a connection from another network travels now, or `null` when there is none. */
function useRoute(far: boolean): Route | null {
  const [now, setNow] = useState<Route | null>(null);
  useEffect(() => {
    if (!far) {
      return;
    }
    const timer = setInterval(() => setNow(route()), LOOK);
    return () => clearInterval(timer);
  }, [far]);
  return far ? now : null;
}

/**
 * The screen that connects the app to a computer, or says which one it is
 * connected to.
 *
 * @returns The screen.
 */
export default function Connect() {
  const theme = useTheme();
  const { server, choose } = useServer();
  const connection = useSnapshot((snapshot) => snapshot.connection);
  const [typing, setTyping] = useState(false);
  const travels = useRoute(connection.state === 'ready' && connection.far);
  const standing = {
    ready: {
      direct: 'Connected over the internet, straight to the computer',
      relayed: 'Connected over the internet, through the relay',
      none: 'Connected',
    }[travels ?? 'none'],
    connecting: 'Connecting…',
    lost: 'Not reachable right now',
    denied: 'Not paired any more. Scan a new code to connect again.',
  }[connection.state];

  return (
    <Page>
      <View style={{ alignItems: 'center', gap: 12, paddingBottom: 12 }}>
        <Image
          accessibilityIgnoresInvertColors
          source={require('../../assets/icon.png')}
          style={{ width: 72, height: 72, borderRadius: 16, marginBottom: 8 }}
        />
        <Text
          accessibilityRole="header"
          style={{ color: theme.text, fontSize: 26, fontWeight: '700', textAlign: 'center' }}
        >
          {server ? server.name : 'Your agents, away from your desk'}
        </Text>
        <Text style={{ color: theme.muted, fontSize: 16, lineHeight: 23, textAlign: 'center' }}>
          {server
            ? standing
            : 'On your computer, open Pandemonium’s Settings, then Phones, and choose Pair a Phone. Then scan the code it shows.'}
        </Text>
      </View>
      <Button
        label={server ? 'Pair with another computer' : 'Scan code'}
        variant={server && connection.state !== 'denied' ? 'plain' : 'primary'}
        onPress={() => router.push('/scan')}
      />
      {server ? (
        <Button
          label={`Forget ${server.name}`}
          variant="danger"
          onPress={() => choose(null).then(() => router.replace('/connect'))}
        />
      ) : typing ? (
        <ByHand />
      ) : (
        <Button label="Type an address instead" variant="quiet" onPress={() => setTyping(true)} />
      )}
    </Page>
  );
}
