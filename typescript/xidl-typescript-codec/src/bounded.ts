import { z } from 'zod';

/** Counts Unicode scalar values (code points) in a JavaScript string. */
export function codePointLength(value: string): number {
  let count = 0;
  for (const _ of value) {
    count += 1;
  }
  return count;
}

/** Constrains a Zod string schema to at most `max` Unicode scalar values. */
export function boundedString(
  max: number,
  schema: z.ZodString = z.string(),
): z.ZodString {
  return schema.refine(
    value => codePointLength(value) <= max,
    `string length exceeds maximum ${max}`,
  );
}
