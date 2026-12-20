// biome-ignore-all lint/suspicious/noExplicitAny: JSON deserialization must handle arbitrary wire structures.
import { z } from 'zod';
import { getMeta } from './metadata.js';
import { setJsonProperty, transformRecordValues } from './object-utils.js';
import {
  defTypeOf,
  elementOf,
  isArraySchema,
  isObjectSchema,
  isStrictObject,
  shapeOf,
  unwrapSchema,
} from './schema-structure.js';
import type { XidlSchema } from './types.js';
import {
  deserializeUnion,
  unwrapWireDecode,
  type WireDecodeResult,
  WireRejection,
} from './union-decode.js';

function decodeZodObject(input: unknown, schema: XidlSchema): unknown {
  if (input === null || typeof input !== 'object' || Array.isArray(input))
    return input;
  const jsonObj = input as Record<string, unknown>;

  // Promoted fields share one wire object. Defer its collector until every
  // declared key (including siblings and the discriminator) has been visited.
  const matched = new Set<string>();
  let collect: ((extra: Record<string, unknown>) => void) | undefined;
  function visit(object: XidlSchema): Record<string, unknown> {
    const result: Record<string, unknown> = {};
    for (const [key, field] of Object.entries(shapeOf(object) ?? {})) {
      const meta = getMeta(field);
      if (meta?.ignore) continue;
      if (meta?.flatten) {
        const inner = unwrapSchema(field);
        if (isObjectSchema(inner)) {
          setJsonProperty(result, key, visit(inner));
        } else {
          if (collect) {
            throw new Error(
              'At most one catch-all flatten field is allowed per object.',
            );
          }
          collect = extra =>
            setJsonProperty(result, key, decodeValue(extra, field));
        }
        continue;
      }
      const wireKey = meta?.name || key;
      if (Object.hasOwn(jsonObj, wireKey)) {
        matched.add(wireKey);
        const value = jsonObj[wireKey];
        if (value !== undefined)
          setJsonProperty(result, key, decodeValue(value, field));
      }
    }
    return result;
  }

  const result = visit(schema);
  if (collect || isStrictObject(schema)) {
    const keys = Object.keys(jsonObj).filter(key => !matched.has(key));
    if (collect) {
      collect(Object.fromEntries(keys.map(key => [key, jsonObj[key]])));
    } else if (keys.length) {
      throw new WireRejection(
        new z.ZodError([
          {
            code: 'unrecognized_keys',
            keys,
            message: `Unrecognized wire keys: ${keys.join(', ')}`,
            path: [],
          },
        ]),
      );
    }
  }
  return result;
}

function decodeValue(value: unknown, schema: XidlSchema): unknown {
  if (value === null || value === undefined) return value;
  const unwrapped = unwrapSchema(schema);

  if (isObjectSchema(unwrapped)) {
    return decodeZodObject(value, unwrapped);
  }
  if (isArraySchema(unwrapped)) {
    if (!Array.isArray(value)) return value;
    const elementSchema = elementOf(unwrapped) as XidlSchema;
    return value.map(item => decodeValue(item, elementSchema));
  }
  if (defTypeOf(unwrapped) === 'record') {
    return transformRecordValues(value, unwrapped, decodeValue);
  }
  if (defTypeOf(unwrapped) === 'union') {
    return deserializeUnion(value, unwrapped, decodeValue);
  }
  return value;
}

/** Deserialize JSON into a Zod object using attached {@link XidlJsonMeta}. */
export function deserializeZodObject(jsonObj: any, schema: XidlSchema): any {
  return unwrapWireDecode(() => decodeZodObject(jsonObj, schema));
}

/** Deserialize a value using attached {@link XidlJsonMeta}. */
export function deserialize(value: any, schema: XidlSchema): any {
  return unwrapWireDecode(() => decodeValue(value, schema));
}

/** Report expected wire rejections while propagating programmer exceptions. */
export function tryDeserialize(
  value: unknown,
  schema: XidlSchema,
): WireDecodeResult {
  try {
    return { ok: true, value: decodeValue(value, schema) };
  } catch (error) {
    if (error instanceof WireRejection) {
      return { issues: error.error.issues, ok: false };
    }
    throw error;
  }
}
