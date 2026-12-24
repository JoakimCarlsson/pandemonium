import { CameraView, useCameraPermissions } from 'expo-camera';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Linking, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Button, Page } from '../components/controls.tsx';
import { feelDone } from '../haptics.ts';
import { usePairing } from '../session/usePairing.ts';
import { useTheme } from '../theme.ts';
import { readPairing } from '../wire/address.ts';

/**
 * The screen that scans the code a window shows and pairs with its server.
 *
 * @returns The screen.
 */
export default function Scan() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const [permission, request] = useCameraPermissions();
  const { asking, problem, start, clear } = usePairing();
  const [stranger, setStranger] = useState(false);
  const taken = useRef(false);
  const undecided = permission?.status === 'undetermined';

  useEffect(() => {
    if (undecided) {
      request();
    }
  }, [undecided, request]);

  /** Pairs with the server the code names; the camera reports a code again and again, and only the first counts. */
  const scanned = (text: string) => {
    if (taken.current) {
      return;
    }
    const pairing = readPairing(text);
    setStranger(!pairing);
    if (pairing) {
      taken.current = true;
      feelDone();
      start(pairing);
    }
  };

  /** Goes back to scanning after pairing failed. */
  const again = () => {
    taken.current = false;
    clear();
  };

  const words = { color: theme.muted, fontSize: 16, lineHeight: 23, textAlign: 'center' } as const;
  if (asking) {
    return (
      <Page>
        <ActivityIndicator size="large" color={theme.muted} />
        <Text accessibilityLiveRegion="polite" style={words}>
          Pairing with {asking}…
        </Text>
      </Page>
    );
  }
  if (problem) {
    return (
      <Page>
        <Text accessibilityLiveRegion="polite" style={{ ...words, color: theme.text }}>
          {problem}
        </Text>
        <Button label="Scan again" variant="primary" onPress={again} />
      </Page>
    );
  }
  if (!permission || undecided) {
    return null;
  }
  if (!permission.granted) {
    return (
      <Page>
        <Text style={words}>Pandemonium needs the camera to scan the code on your computer.</Text>
        <Button
          label={permission.canAskAgain ? 'Allow the camera' : 'Open settings'}
          variant="primary"
          onPress={() => (permission.canAskAgain ? request() : Linking.openSettings())}
        />
      </Page>
    );
  }
  return (
    <View style={{ flex: 1 }}>
      <CameraView
        style={{ flex: 1 }}
        barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
        onBarcodeScanned={({ data }) => scanned(data)}
      />
      <View style={{ padding: 20, paddingBottom: 20 + insets.bottom }}>
        <Text accessibilityLiveRegion="polite" style={words}>
          {stranger
            ? 'That code is not from Pandemonium. Look for the one under Settings, Phones.'
            : 'On your computer, open Settings, then Phones, and choose Pair a Phone.'}
        </Text>
      </View>
    </View>
  );
}
