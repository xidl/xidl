// biome-ignore-all lint/suspicious/noExplicitAny: Metadata follows wrappers across Zod versions.
import { defOf, isArraySchema } from './schema-structure.js';
import type { XidlJsonMeta, XidlSchema } from './types.js';

// Metadata belongs to the schema, including when runtimes load another codec copy.
const metadataKey = Symbol.for('xidl.json.metadata');

/** Read Zod metadata attached via {@link setMeta}. */
export function getMeta(schema: XidlSchema): XidlJsonMeta | undefined {
  let current: any = schema;
  while (current) {
    const meta: XidlJsonMeta | undefined = current[metadataKey];
    if (meta) return meta;

    if (isArraySchema(current)) break;

    if (typeof current.unwrap === 'function') {
      current = current.unwrap();
    } else if (defOf(current)?.innerType) {
      current = defOf(current).innerType;
    } else {
      break;
    }
  }
  return undefined;
}

/** Attach field metadata to a cloned Zod schema, preserving shared definitions. */
export function setMeta<T extends XidlSchema & { clone(): T }>(
  schema: T,
  meta: XidlJsonMeta,
): T {
  const annotated = schema.clone();
  Object.defineProperty(annotated, metadataKey, {
    configurable: true,
    value: meta,
  });
  return annotated;
}

/** Convenient alias for {@link setMeta}. */
export function xjson<T extends XidlSchema & { clone(): T }>(
  schema: T,
  meta: XidlJsonMeta,
): T {
  return setMeta(schema, meta);
}
