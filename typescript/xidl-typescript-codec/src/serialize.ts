// biome-ignore-all lint/suspicious/noExplicitAny: JSON serialization must handle arbitrary object structures.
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
import { unionOptions } from './union-decode.js';

function isZeroValue(val: any, schema: XidlSchema): boolean {
  if (val === null || val === undefined) return true;
  const unwrapped = unwrapSchema(schema);
  const kind = defTypeOf(unwrapped);
  if (kind === 'string') {
    return val === '';
  }
  if (kind === 'number') {
    return val === 0;
  }
  if (kind === 'boolean') {
    return val === false;
  }
  if (isArraySchema(unwrapped)) {
    return Array.isArray(val) && val.length === 0;
  }
  if (isObjectSchema(unwrapped)) {
    return typeof val === 'object' && Object.keys(val).length === 0;
  }
  return false;
}

/** Serialize a Zod object using attached {@link XidlJsonMeta}. */
export function serializeZodObject(obj: any, schema: XidlSchema): any {
  return serializeObject(obj, schema);
}

function serializeObject(
  obj: any,
  schema: XidlSchema,
  discriminator?: string,
): any {
  if (obj === null || typeof obj !== 'object') {
    return obj;
  }

  const result: Record<string, any> = {};
  const usedKeys = new Set<string>();
  const catchAllFields: { key: string; fieldSchema: XidlSchema }[] = [];

  const shape = shapeOf(schema) ?? {};
  for (const key in shape) {
    const fieldSchema = shape[key] as XidlSchema;
    const meta = getMeta(fieldSchema) || {};
    if (meta.ignore) continue;

    const value = Object.hasOwn(obj, key) ? obj[key] : undefined;
    if (meta.omitempty && isZeroValue(value, fieldSchema)) {
      continue;
    }

    const unwrapped = unwrapSchema(fieldSchema);
    if (meta.flatten) {
      if (isObjectSchema(unwrapped)) {
        if (value !== undefined && value !== null) {
          const innerSerialized = serializeObject(
            value,
            unwrapped,
            discriminator,
          );
          for (const innerKey in innerSerialized) {
            if (usedKeys.has(innerKey)) {
              delete result[innerKey];
            } else {
              setJsonProperty(result, innerKey, innerSerialized[innerKey]);
              usedKeys.add(innerKey);
            }
          }
        }
      } else {
        catchAllFields.push({ fieldSchema, key });
      }
    } else {
      const outKey = meta.name || key;
      if (value !== undefined) {
        setJsonProperty(result, outKey, serialize(value, fieldSchema));
        usedKeys.add(outKey);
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
    const value = Object.hasOwn(obj, key) ? obj[key] : undefined;
    if (value !== undefined && value !== null) {
      if (typeof value !== 'object') {
        throw new Error('Catch-all flatten field value must be an object/map.');
      }
      for (const [innerKey, item] of Object.entries(
        serialize(value, fieldSchema),
      )) {
        if (innerKey === discriminator) {
          throw new Error(
            `Flattened map contains reserved discriminator "${innerKey}".`,
          );
        }
        if (!usedKeys.has(innerKey)) setJsonProperty(result, innerKey, item);
      }
    }
  }

  return result;
}

/** Serialize a value using attached {@link XidlJsonMeta}. */
export function serialize(value: any, schema: XidlSchema): any {
  if (value === null || value === undefined) return value;
  const unwrapped = unwrapSchema(schema);

  if (isObjectSchema(unwrapped)) {
    return serializeZodObject(value, unwrapped);
  }
  if (isArraySchema(unwrapped)) {
    if (!Array.isArray(value)) return value;
    const elementSchema = elementOf(unwrapped) as XidlSchema;
    return value.map(item => serialize(item, elementSchema));
  }
  if (defTypeOf(unwrapped) === 'record') {
    return transformRecordValues(value, unwrapped, serialize);
  }
  if (defTypeOf(unwrapped) === 'union') {
    const { discriminator } = defOf(unwrapped);
    for (const option of unionOptions(value, unwrapped)) {
      if (!option.safeParse(value).success) continue;
      const inner = unwrapSchema(option);
      if (discriminator && isObjectSchema(inner)) {
        return serializeObject(value, inner, discriminator);
      }
      return serialize(value, option);
    }
    if (discriminator) return unwrapped.parse(value);
  }

  return value;
}
