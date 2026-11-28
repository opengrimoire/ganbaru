/** Prefix of every person id, the stable name task assignees and activity give a person. */
const PERSON_ID_PREFIX = "person:";
/** Length of the base64url digest after the prefix. */
const PERSON_ID_DIGEST_CHARS = 32;
const PERSON_ID_DIGEST = /^[A-Za-z0-9_-]+$/;

/**
 * Whether `value` has the shape of a person id: the `person:` prefix and a base64url digest, as
 * the native side derives it from a person's public key.
 */
export function isPersonId(value: unknown): value is string {
  if (typeof value !== "string" || !value.startsWith(PERSON_ID_PREFIX)) return false;
  const digest = value.slice(PERSON_ID_PREFIX.length);
  return digest.length === PERSON_ID_DIGEST_CHARS && PERSON_ID_DIGEST.test(digest);
}
