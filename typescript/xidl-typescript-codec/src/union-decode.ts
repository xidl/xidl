import { getMeta } from './metadata.js';
import { defOf, defTypeOf, shapeOf, unwrapSchema } from './schema-structure.js';
import type { XidlSchema } from './types.js';

type ValidationError = { issues: readonly unknown[] };
type UnionOption = XidlSchema & {
  safeParse(
    value: unknown,
  ): { success: true } | { success: false; error: ValidationError };
};

/** A successful wire decode or an expected validation failure. */
export type WireDecodeResult =
  | { ok: true; value: unknown }
  | { ok: false; issues: readonly unknown[] };

/** Only failures created by the codec may be reported as invalid input. */
export class WireRejection {
  constructor(readonly error: ValidationError) {}
}

// A tagged union must never execute another case's conversions or hide the
// selected case's validation error. Other unions still try options in order.
export function unionOptions(
  value: unknown,
  schema: XidlSchema,
): readonly UnionOption[] {
  const { discriminator, options } = defOf(schema);
  if (!discriminator || !value || typeof value !== 'object') return options;
  const tag = Object.hasOwn(value, discriminator)
    ? Reflect.get(value, discriminator)
    : undefined;
  for (const option of options) {
    const field = shapeOf(unwrapSchema(option))?.[discriminator];
    const kind = defTypeOf(field);
    if ((kind !== 'enum' && kind !== 'literal') || getMeta(field)?.name)
      return options;
    if (field.safeParse(tag).success) return [option];
  }
  return [];
}

export function deserializeUnion(
  value: unknown,
  schema: UnionOption,
  decode: (input: unknown, schema: XidlSchema) => unknown,
): unknown {
  let failure: WireRejection | undefined;
  for (const option of unionOptions(value, schema)) {
    try {
      const candidate = decode(value, option);
      const parsed = option.safeParse(candidate);
      if (parsed.success) return candidate;
      failure = new WireRejection(parsed.error);
    } catch (error) {
      if (!(error instanceof WireRejection)) throw error;
      failure = error;
    }
  }
  if (failure) throw failure;
  // No option owns this tag. Let Zod produce the discriminator issue.
  const parsed = schema.safeParse(value);
  if (!parsed.success) throw new WireRejection(parsed.error);
  return value;
}

export function unwrapWireDecode(decode: () => unknown): unknown {
  try {
    return decode();
  } catch (error) {
    throw error instanceof WireRejection ? error.error : error;
  }
}
