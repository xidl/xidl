import { serialize, type XidlSchema } from 'xidl-typescript-codec';

import { XidlClientError } from './error.ts';
import { encodeScalar, normalizeMime } from './scalar.ts';
import type {
  ClientAuth,
  HttpCodec,
  MultipartFieldSpec,
  SecurityRequirement,
} from './types.ts';

export function appendParam(
  query: URLSearchParams,
  key: string,
  value: unknown,
  optional: boolean,
  isMulti: boolean,
): void {
  if (value === undefined || value === null) {
    if (optional) {
      return;
    }
    query.append(key, '');
    return;
  }
  if (isMulti && Array.isArray(value)) {
    for (const item of value) {
      query.append(key, encodeScalar(item));
    }
    return;
  }
  query.append(key, encodeScalar(value));
}

export function appendHeader(
  headers: Headers,
  key: string,
  value: unknown,
  _optional: boolean,
  isMulti: boolean,
): void {
  if (value === undefined || value === null) {
    return;
  }
  if (isMulti && Array.isArray(value)) {
    for (const item of value) {
      const encoded = encodeScalar(item);
      if (
        typeof item === 'string' &&
        (encoded.includes(',') || encoded.trim() !== encoded)
      ) {
        throw new XidlClientError(
          `unrepresentable simple header collection element: ${key}`,
          400,
          400,
        );
      }
      headers.append(key, encoded);
    }
    return;
  }
  headers.set(key, encodeScalar(value));
}

export function appendCookie(
  cookies: string[],
  key: string,
  value: unknown,
  _optional: boolean,
  isMulti: boolean,
): void {
  if (value === undefined || value === null) {
    return;
  }
  if (isMulti && Array.isArray(value)) {
    for (const item of value) {
      cookies.push(`${key}=${encodeURIComponent(encodeScalar(item))}`);
    }
    return;
  }
  cookies.push(`${key}=${encodeURIComponent(encodeScalar(value))}`);
}

export function applyCookies(headers: Headers, cookies: string[]): void {
  if (cookies.length === 0) {
    return;
  }
  const joined = cookies.join('; ');
  const current = headers.get('Cookie');
  headers.set('Cookie', current ? `${current}; ${joined}` : joined);
}

export function applyClientAuth(
  path: string,
  query: URLSearchParams,
  headers: Headers,
  auth: ClientAuth | undefined,
  requirements: SecurityRequirement[],
): void {
  if (!auth) {
    return;
  }
  const match = requirements.find(item => item.kind === auth.kind);
  if (!match) {
    if (requirements.length === 0) {
      return;
    }
    const expected = requirements.map(item => item.kind).join(', ');
    throw new XidlClientError(
      `client auth kind "${auth.kind}" does not satisfy security requirement(s) [${expected}] for ${path}`,
      500,
      500,
    );
  }
  switch (auth.kind) {
    case 'basic':
      headers.set(
        'Authorization',
        `Basic ${btoa(`${auth.username}:${auth.password}`)}`,
      );
      break;
    case 'bearer':
      headers.set('Authorization', `Bearer ${auth.token}`);
      break;
    case 'api_key': {
      const name = auth.name ?? match.name ?? 'x-api-key';
      const location = auth.location ?? match.location ?? 'header';
      if (location === 'query') {
        query.set(name, auth.value);
      } else if (location === 'cookie') {
        const current = headers.get('Cookie');
        const next = `${name}=${encodeURIComponent(auth.value)}`;
        headers.set('Cookie', current ? `${current}; ${next}` : next);
      } else {
        headers.set(name, auth.value);
      }
      break;
    }
  }
  void path;
}

export function encodeRequestBody(
  value: unknown,
  contentType: string,
  codecs: Record<string, HttpCodec>,
  schema?: XidlSchema,
): BodyInit | null {
  const mime = normalizeMime(contentType);
  const custom = codecs[mime]?.encode;
  if (custom) {
    return custom(value, schema);
  }
  if (mime === 'application/octet-stream') {
    // Raw byte payload: the value is the bytes; callers pass a Uint8Array
    // (or any BodyInit-compatible view).
    return value as BodyInit;
  }
  if (mime === 'application/json' || mime.endsWith('+json')) {
    const serialized = schema ? serialize(value, schema) : value;
    return JSON.stringify(serialized);
  }
  if (mime === 'application/x-www-form-urlencoded') {
    const query = new URLSearchParams();
    if (value && typeof value === 'object') {
      for (const [key, entry] of Object.entries(
        value as Record<string, unknown>,
      )) {
        appendParam(query, key, entry, true, Array.isArray(entry));
      }
    }
    return query;
  }
  throw new XidlClientError(
    `unsupported request content type: ${mime}`,
    500,
    500,
  );
}

export function encodeMultipartBody(
  value: Record<string, unknown>,
  fields: readonly MultipartFieldSpec[],
  codecs: Record<string, HttpCodec>,
  requestSchema?: XidlSchema,
): BodyInit | null {
  const custom = codecs['multipart/form-data']?.encode;
  if (custom) {
    return custom(value, requestSchema);
  }
  const form = new FormData();
  const shape = (
    requestSchema as { shape?: Record<string, XidlSchema> } | undefined
  )?.shape;
  for (const field of fields) {
    const entry = value[field.key];
    if (entry === undefined || entry === null) {
      continue;
    }
    switch (field.partKind) {
      case 'binary':
        form.append(field.wireName, toBinaryBlob(entry), field.wireName);
        break;
      case 'binary_list':
        if (Array.isArray(entry)) {
          for (const item of entry) {
            form.append(field.wireName, toBinaryBlob(item), field.wireName);
          }
        }
        break;
      case 'text':
        form.append(field.wireName, encodeScalar(entry));
        break;
      case 'text_list':
        if (Array.isArray(entry)) {
          for (const item of entry) {
            form.append(field.wireName, encodeScalar(item));
          }
        }
        break;
      case 'json': {
        const fieldSchema = field.schema ?? shape?.[field.key];
        const serialized = fieldSchema ? serialize(entry, fieldSchema) : entry;
        form.append(
          field.wireName,
          new Blob([JSON.stringify(serialized)], { type: 'application/json' }),
        );
        break;
      }
    }
  }
  return form;
}

function toBinaryBlob(value: unknown): Blob {
  if (value instanceof Uint8Array) {
    const copy = new Uint8Array(value.byteLength);
    copy.set(value);
    return new Blob([copy], { type: 'application/octet-stream' });
  }
  if (Array.isArray(value)) {
    return new Blob([Uint8Array.from(value as number[])], {
      type: 'application/octet-stream',
    });
  }
  return new Blob([String(value)], { type: 'application/octet-stream' });
}
