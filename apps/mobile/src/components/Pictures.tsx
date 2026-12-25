import Ionicons from '@expo/vector-icons/Ionicons';
import { useState } from 'react';
import { ActivityIndicator, Image, Keyboard, Pressable, ScrollView, View } from 'react-native';

import type { Pictures } from '../session/usePictures.ts';
import { useTheme } from '../theme.ts';
import { RoundButton } from './controls.tsx';
import { Sheet } from './Sheet.tsx';

/** How wide and tall a picture of a prompt is drawn, in points. */
const THUMBNAIL = 64;

/**
 * The pictures that go with the prompt being written, each with a button that takes it out.
 *
 * @param props - The pictures.
 * @returns The row of pictures, or nothing while there are none.
 */
export function PictureRow({ pictures }: { pictures: Pictures }) {
  const theme = useTheme();
  if (pictures.held.length === 0 && !pictures.reading) {
    return null;
  }
  return (
    <ScrollView
      horizontal
      showsHorizontalScrollIndicator={false}
      keyboardShouldPersistTaps="handled"
      style={{ flexGrow: 0 }}
      contentContainerStyle={{ gap: 8, padding: 6 }}
    >
      {pictures.held.map((picture) => (
        <View key={picture.uri}>
          <Image
            accessibilityLabel={picture.attachment.name}
            source={{ uri: picture.uri }}
            style={{
              width: THUMBNAIL,
              height: THUMBNAIL,
              borderRadius: 10,
              backgroundColor: theme.raised,
            }}
          />
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Remove ${picture.attachment.name}`}
            hitSlop={12}
            onPress={() => pictures.remove([picture])}
            style={{
              position: 'absolute',
              top: 3,
              right: 3,
              width: 22,
              height: 22,
              borderRadius: 11,
              alignItems: 'center',
              justifyContent: 'center',
              backgroundColor: '#000000a6',
            }}
          >
            <Ionicons name="close" size={15} color="#ffffff" />
          </Pressable>
        </View>
      ))}
      {pictures.reading ? (
        <View style={{ width: THUMBNAIL, height: THUMBNAIL, justifyContent: 'center' }}>
          <ActivityIndicator accessibilityLabel="Reading the pictures" color={theme.muted} />
        </View>
      ) : null}
    </ScrollView>
  );
}

/**
 * The button that adds pictures to the prompt being written, from the camera or from the phone.
 *
 * @param props - The pictures.
 * @returns The button.
 */
export function AddPicture({ pictures }: { pictures: Pictures }) {
  const theme = useTheme();
  const [open, setOpen] = useState(false);

  /** Closes the sheet and does `next`. */
  const pick = (next: () => void) => () => {
    setOpen(false);
    next();
  };

  return (
    <>
      <RoundButton
        icon="add"
        label="Add a picture"
        ink={theme.muted}
        fill="transparent"
        disabled={pictures.reading}
        onPress={() => {
          Keyboard.dismiss();
          setOpen(true);
        }}
      />
      {open ? (
        <Sheet
          title="Add a picture"
          rows={[
            {
              key: 'camera',
              name: 'Take a photo',
              icon: 'camera-outline',
              onPick: pick(pictures.photograph),
            },
            {
              key: 'gallery',
              name: 'Photos and screenshots',
              icon: 'images-outline',
              onPick: pick(pictures.browse),
            },
          ]}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </>
  );
}
