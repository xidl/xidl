// biome-ignore-all lint/suspicious/noExplicitAny: Wire objects may contain arbitrary keys.
import { defOf } from './schema-structure.js';
import type { XidlSchema } from './types.js';

export function setJsonProperty(
  target: Record<string, any>,
  key: string,
  value: any,
): void {
  Object.defineProperty(target, key, {
    configurable: true,
    enumerable: true,
    value,
    writable: true,
  });
}

export function transformRecordValues(
  value: any,
  schema: any,
  convert: (value: any, schema: XidlSchema) => any,
): any {
  if (typeof value !== 'object' || Array.isArray(value)) return value;
  const valueSchema = schema.valueType ?? defOf(schema)?.valueType;
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => [
      key,
      convert(item, valueSchema),
    ]),
  );
}
