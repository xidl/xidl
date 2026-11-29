/** Normalize an HTTP media type for codec lookup. */
export function normalizeMime(value: string): string {
  return value.split(';')[0]?.trim().toLowerCase() || 'application/json';
}

/** Encode one HTTP scalar binding without changing primitive representation. */
export function encodeScalar(value: unknown): string {
  if (
    typeof value === 'string' ||
    typeof value === 'number' ||
    typeof value === 'boolean'
  ) {
    return String(value);
  }
  return JSON.stringify(value);
}
