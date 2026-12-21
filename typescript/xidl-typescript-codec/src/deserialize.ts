// biome-ignore-all lint/suspicious/noExplicitAny: JSON deserialization must handle arbitrary wire structures.
import { getMeta } from './metadata.js';
import { setJsonProperty, transformRecordValues } from './object-utils.js';
import {
  defOf,
  defTypeOf,
  elementOf,
  isArraySchema,
  isObjectSchema,
  shapeOf,
  unwrapSchema,
} from './schema-structure.js';
import type { XidlSchema } from './types.js';
import {
  captureWireDecode,
  decodeRequestUnion,
  deserializeUnion,
  type UnionDecoder,
  type WireDecode,
  type WireDecodeResult,
} from './union-decode.js';

function decodeZodObject(
  jsonObj: any,
  schema: XidlSchema,
  decode: WireDecode,
  reserved?: ReadonlySet<string>,
): any {
  if (jsonObj === null || typeof jsonObj !== 'object') {
    return jsonObj;
  }

  const result: Record<string, any> = {};
  const matchedKeys = new Set<string>();
  const catchAllFields: { key: string; fieldSchema: XidlSchema }[] = [];

  const shape = shapeOf(schema) ?? {};
  for (const key in shape) {
    const fieldSchema = shape[key] as XidlSchema;
    const meta = getMeta(fieldSchema) || {};
    if (meta.ignore) continue;

    const unwrapped = unwrapSchema(fieldSchema);
    if (meta.flatten) {
      if (isObjectSchema(unwrapped)) {
        setJsonProperty(
          result,
          key,
          decodeZodObject(jsonObj, unwrapped, decode, reserved),
        );
        for (const matchedKey of getExpectedJsonKeys(unwrapped)) {
          matchedKeys.add(matchedKey);
        }
      } else {
        catchAllFields.push({ fieldSchema, key });
      }
    } else {
      const inKey = meta.name || key;
      const value = Object.hasOwn(jsonObj, inKey) ? jsonObj[inKey] : undefined;
      if (value !== undefined) {
        setJsonProperty(result, key, decode(value, fieldSchema));
        matchedKeys.add(inKey);
      }
    }
  }

  if (catchAllFields.length > 1) {
    throw new Error(
      'At most one catch-all flatten field is allowed per object.',
    );
  }

  if (catchAllFields.length === 1) {
    const { key, fieldSchema } = catchAllFields[0] as {
      key: string;
      fieldSchema: XidlSchema;
    };
    const catchAllObj: Record<string, any> = {};
    for (const [wireKey, value] of Object.entries(jsonObj)) {
      if (!matchedKeys.has(wireKey) && !reserved?.has(wireKey)) {
        setJsonProperty(catchAllObj, wireKey, value);
      }
    }
    setJsonProperty(result, key, decode(catchAllObj, fieldSchema));
  }

  return result;
}

function decodeValue(
  value: any,
  schema: XidlSchema,
  decode: WireDecode,
  decodeUnion: UnionDecoder,
): any {
  if (value === null || value === undefined) return value;
  const unwrapped = unwrapSchema(schema);

  if (isObjectSchema(unwrapped)) {
    return decodeZodObject(value, unwrapped, decode);
  }
  if (isArraySchema(unwrapped)) {
    if (!Array.isArray(value)) return value;
    const elementSchema = elementOf(unwrapped) as XidlSchema;
    return value.map(item => decode(item, elementSchema));
  }
  if (defTypeOf(unwrapped) === 'record') {
    return transformRecordValues(value, unwrapped, decode);
  }
  if (defTypeOf(unwrapped) === 'union') {
    if (defOf(unwrapped).discriminator) {
      // A nested flattened map must not absorb the tag or sibling fields.
      return decodeUnion(value, unwrapped, (input, option) =>
        isObjectSchema(option)
          ? decodeZodObject(input, option, decode, getExpectedJsonKeys(option))
          : decode(input, option),
      );
    }
    return decodeUnion(value, unwrapped, decode);
  }

  return value;
}

/** Deserialize JSON into a Zod object using attached {@link XidlJsonMeta}. */
export function deserializeZodObject(jsonObj: any, schema: XidlSchema): any {
  return decodeZodObject(jsonObj, schema, deserialize);
}

/** Deserialize a value using attached {@link XidlJsonMeta}. */
export function deserialize(value: any, schema: XidlSchema): any {
  return decodeValue(value, schema, deserialize, deserializeUnion);
}

/** Decode a wire value, reporting union validation rejections and propagating exceptions. */
export function tryDeserialize(
  value: unknown,
  schema: XidlSchema,
): WireDecodeResult {
  const decode: WireDecode = (input, inputSchema) =>
    decodeValue(input, inputSchema, decode, decodeRequestUnion);
  return captureWireDecode(() => decode(value, schema));
}

function getExpectedJsonKeys(schema: XidlSchema): Set<string> {
  const keys = new Set<string>();
  const shape = shapeOf(schema) ?? {};
  for (const key in shape) {
    const fieldSchema = shape[key] as XidlSchema;
    const meta = getMeta(fieldSchema) || {};
    if (meta.ignore) continue;

    const unwrapped = unwrapSchema(fieldSchema);
    if (meta.flatten) {
      if (isObjectSchema(unwrapped)) {
        for (const nestedKey of getExpectedJsonKeys(unwrapped)) {
          keys.add(nestedKey);
        }
      }
    } else {
      keys.add(meta.name || key);
    }
  }
  return keys;
}
