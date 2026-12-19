import type { ChatProjectImageRead, ChatProjectPictureRead } from "../contracts";
import { readBoolean, readNonNegativeSafeInteger, readNullable, readRecord, readString } from "$lib/utils/readers";

/** A project picture with no color, icon, or image, for a read from a native build that sends none. */
const NO_PROJECT_PICTURE: ChatProjectPictureRead = { color: null, iconName: null, iconShown: false, image: null };

function parseProjectImage(value: unknown, label: string): ChatProjectImageRead {
  const record = readRecord(value, label);
  return {
    path: readString(record.path, `${label}.path`),
    centerX: readNonNegativeSafeInteger(record.centerX, `${label}.centerX`),
    centerY: readNonNegativeSafeInteger(record.centerY, `${label}.centerY`),
    zoom: readNonNegativeSafeInteger(record.zoom, `${label}.zoom`),
    shown: readBoolean(record.shown, `${label}.shown`),
  };
}

/**
 * Reads what a project draws as its avatar. A read from a build without pictures sends none, which draws the
 * project's initials.
 *
 * @param value The untrusted picture.
 * @param label Names the value in errors.
 */
export function parseProjectPicture(value: unknown, label: string): ChatProjectPictureRead {
  if (value === undefined) return NO_PROJECT_PICTURE;
  const record = readRecord(value, label);
  return {
    color: readNullable(record.color, `${label}.color`, readNonNegativeSafeInteger),
    iconName: readNullable(record.iconName, `${label}.iconName`, readString),
    iconShown: readBoolean(record.iconShown, `${label}.iconShown`),
    image: readNullable(record.image, `${label}.image`, parseProjectImage),
  };
}
