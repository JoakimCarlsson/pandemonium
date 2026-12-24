import * as Haptics from 'expo-haptics';
import { Platform } from 'react-native';

/** Plays `android` on Android and `other` elsewhere; a phone that cannot stays still. */
function play(android: Haptics.AndroidHaptics, other: () => Promise<void>): void {
  const played = Platform.OS === 'android' ? Haptics.performAndroidHapticsAsync(android) : other();
  played.catch(() => undefined);
}

/** Says that holding something opened its menu. */
export function feelHold(): void {
  play(Haptics.AndroidHaptics.Long_Press, () =>
    Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Medium),
  );
}

/** Says that a button was pressed or something was picked. */
export function feelTap(): void {
  play(Haptics.AndroidHaptics.Context_Click, () => Haptics.selectionAsync());
}

/** Says that what was asked for is done. */
export function feelDone(): void {
  play(Haptics.AndroidHaptics.Confirm, () =>
    Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success),
  );
}

/** Says that what was asked for failed. */
export function feelFailure(): void {
  play(Haptics.AndroidHaptics.Reject, () =>
    Haptics.notificationAsync(Haptics.NotificationFeedbackType.Error),
  );
}
