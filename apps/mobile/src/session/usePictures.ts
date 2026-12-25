import {
  launchCameraAsync,
  launchImageLibraryAsync,
  requestCameraPermissionsAsync,
  type ImagePickerResult,
} from 'expo-image-picker';
import { useCallback, useEffect, useRef, useState } from 'react';

import { fit, readPicture, type Picture } from './pictures.ts';
import { useShared } from './SharedProvider.tsx';

/** The pictures of a prompt that is being written, and how to change them. */
export interface Pictures {
  held: readonly Picture[];
  /** Whether pictures are being read. */
  reading: boolean;
  /** Takes a photo. */
  photograph(): void;
  /** Lets the reader pick pictures kept on the phone. */
  browse(): void;
  /** Takes `pictures` out, because they were sent or are not wanted. */
  remove(pictures: readonly Picture[]): void;
}

/**
 * What the composer of a session is called when pictures are shared with it.
 *
 * @param session - The session's number.
 * @returns The name.
 */
export function sessionPlace(session: number): string {
  return `session/${session}`;
}

/**
 * What the composer that starts a session is called when pictures are shared with it.
 *
 * @param project - The folder of the workspace, or `null` for a chat.
 * @returns The name.
 */
export function newPlace(project: string | null): string {
  return `new/${project ?? ''}`;
}

/**
 * Holds the pictures of the prompt written in one composer, those shared with it included.
 *
 * @param place - What the composer is called.
 * @param onProblem - Told why a picture could not be added, or `null` when another is being added.
 * @returns The pictures and how to change them.
 */
export function usePictures(place: string, onProblem: (problem: string | null) => void): Pictures {
  const [held, setHeld] = useState<readonly Picture[]>([]);
  const [reading, setReading] = useState(false);
  const { shared, drop } = useShared();
  const latest = useRef(held);

  /** Holds `pictures` from now on. */
  const hold = useCallback((pictures: readonly Picture[]) => {
    latest.current = pictures;
    setHeld(pictures);
  }, []);

  /** Adds `pictures`, unless they are too large to be sent with those held. */
  const add = useCallback(
    (pictures: readonly Picture[]) => {
      const all = [...latest.current, ...pictures];
      if (fit(all)) {
        hold(all);
      } else {
        onProblem('These are too many pictures for one prompt');
      }
    },
    [hold, onProblem],
  );

  useEffect(() => {
    if (shared?.place === place) {
      onProblem(shared.problem);
      add(shared.pictures);
      drop();
    }
  }, [shared, place, add, drop, onProblem]);

  /** Adds what the reader picks in `asking`, called what their files are when they are `named` by more than chance. */
  const pick = async (asking: () => Promise<ImagePickerResult>, named: boolean) => {
    onProblem(null);
    try {
      const { assets } = await asking();
      if (assets) {
        setReading(true);
        add(
          await Promise.all(
            assets.map(({ uri, fileName }) => readPicture(uri, named ? fileName : null)),
          ),
        );
      }
    } catch (error) {
      onProblem(error instanceof Error ? error.message : 'The picture could not be read');
    } finally {
      setReading(false);
    }
  };

  return {
    held,
    reading,
    photograph: () =>
      pick(async () => {
        const { granted } = await requestCameraPermissionsAsync();
        if (!granted) {
          throw new Error('Allow the camera in the settings of the phone to take a photo');
        }
        return launchCameraAsync({ mediaTypes: 'images' });
      }, false),
    browse: () =>
      pick(
        () => launchImageLibraryAsync({ mediaTypes: 'images', allowsMultipleSelection: true }),
        true,
      ),
    remove: (pictures) => hold(latest.current.filter((picture) => !pictures.includes(picture))),
  };
}
