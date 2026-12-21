import { getMeta } from './metadata.js';
import { defOf, defTypeOf, shapeOf, unwrapSchema } from './schema-structure.js';
import type { XidlSchema } from './types.js';

type ValidationError = { issues: readonly unknown[] };
type UnionOption = XidlSchema & {
  safeParse(
    value: unknown,
  ): { success: true } | { success: false; error: ValidationError };
};

export type WireDecode = (value: unknown, schema: XidlSchema) => unknown;
export type UnionDecoder = (
  value: unknown,
  schema: UnionOption,
  decode: WireDecode,
) => unknown;

/** A successful wire decode or a rejection returned by a union schema. */
export type WireDecodeResult =
  | { ok: true; value: unknown }
  | { ok: false; issues: readonly unknown[] };

class UnionRejection {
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

function selectUnion(
  value: unknown,
  schema: UnionOption,
  decode: WireDecode,
  continueAfter: (error: unknown) => unknown,
): unknown {
  const options = unionOptions(value, schema);
  if (!options.length) {
    // Let Zod report the missing or invalid discriminator at the correct path.
    const parsed = schema.safeParse(value);
    if (!parsed.success) throw new UnionRejection(parsed.error);
    return value;
  }
  let failure: unknown;
  for (const option of options) {
    try {
      const candidate = decode(value, option);
      const parsed = option.safeParse(candidate);
      if (parsed.success) return candidate;
      failure = new UnionRejection(parsed.error);
    } catch (error) {
      failure = continueAfter(error);
    }
  }
  throw failure;
}

export const deserializeUnion: UnionDecoder = (value, schema, decode) => {
  try {
    return selectUnion(value, schema, decode, error => error);
  } catch (error) {
    throw error instanceof UnionRejection ? error.error : error;
  }
};

export const decodeRequestUnion: UnionDecoder = (value, schema, decode) =>
  selectUnion(value, schema, decode, error => {
    if (error instanceof UnionRejection) return error;
    throw error;
  });

export function captureWireDecode(decode: () => unknown): WireDecodeResult {
  try {
    return { ok: true, value: decode() };
  } catch (error) {
    if (error instanceof UnionRejection) {
      return { issues: error.error.issues, ok: false };
    }
    throw error;
  }
}
