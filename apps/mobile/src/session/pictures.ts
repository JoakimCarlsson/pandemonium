import { ImageManipulator, SaveFormat } from 'expo-image-manipulator';

import type { Attachment } from '../wire/types.ts';

/** A picture that goes with a prompt. */
export interface Picture {
  /** Where the copy that is sent lies on the phone, which no other picture shares. */
  uri: string;
  attachment: Attachment;
}

/** How long a prompt with pictures may take to send, in milliseconds. */
export const SENDING = 180_000;

/** The longest side of a picture that is sent, in pixels, which is as much as models look at. */
const SIDE = 2000;

/** How much of a picture's quality is kept, from 0 to 1. */
const QUALITY = 0.8;

/** The most characters the pictures of one prompt take, since a message has to stay under 16 MiB. */
const ROOM = 15_000_000;

/** What a sent picture is called after the file `original`, which can have no name. */
function named(original: string | null | undefined): string {
  const stem = original?.replace(/^.*[\\/]/, '').replace(/\.[^.]*$/, '');
  return `${stem || 'photo'}.jpg`;
}

/**
 * Makes a copy of a picture that is small enough to send.
 *
 * @param uri - Where the picture lies on the phone.
 * @param original - The name of its file, when it is known.
 * @returns The copy.
 * @throws When the picture cannot be read.
 */
export async function readPicture(uri: string, original?: string | null): Promise<Picture> {
  const whole = await ImageManipulator.manipulate(uri).renderAsync();
  const { width, height } = whole;
  const fitted =
    Math.max(width, height) > SIDE
      ? await ImageManipulator.manipulate(whole)
          .resize(width > height ? { width: SIDE } : { height: SIDE })
          .renderAsync()
      : whole;
  const copy = await fitted.saveAsync({ base64: true, compress: QUALITY, format: SaveFormat.JPEG });
  return { uri: copy.uri, attachment: { name: named(original), data: copy.base64 ?? '' } };
}

/**
 * Whether pictures can go with one prompt.
 *
 * @param pictures - The pictures.
 * @returns Whether they are small enough together.
 */
export function fit(pictures: readonly Picture[]): boolean {
  return pictures.reduce((sum, { attachment }) => sum + attachment.data.length, 0) <= ROOM;
}
