/**
 * Join codes: six characters from an alphabet without look-alikes (no 0/O,
 * 1/I/L, or U), shown as `K7M-4QX`. Must match `JOIN_CODE_ALPHABET` in the
 * protocol crate.
 */
export const JOIN_CODE_ALPHABET = "23456789ABCDEFGHJKMNPQRSTVWXYZ";
export const JOIN_CODE_LENGTH = 6;

/** Uppercase and keep only valid characters, then insert the dash for display. */
export function formatJoinCode(input: string): string {
  const chars = [...input.toUpperCase()].filter((c) => JOIN_CODE_ALPHABET.includes(c)).slice(0, JOIN_CODE_LENGTH);
  const raw = chars.join("");
  return raw.length > 3 ? `${raw.slice(0, 3)}-${raw.slice(3)}` : raw;
}

export function rawJoinCode(formatted: string): string {
  return formatted.replace(/-/g, "");
}

export function isCompleteJoinCode(formatted: string): boolean {
  return rawJoinCode(formatted).length === JOIN_CODE_LENGTH;
}

/** Characters people type that are never in a code, with what they likely meant. */
export function confusableHint(input: string): string | null {
  const upper = input.toUpperCase();
  if (/[0O]/.test(upper)) return "Codes never contain 0 or O.";
  if (/[1IL]/.test(upper)) return "Codes never contain 1, I or L.";
  if (/U/.test(upper)) return "Codes never contain U.";
  return null;
}
