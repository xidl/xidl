/**
 * Minimal structural schema accepted by the codec.
 *
 * Only `parse` is required so schemas produced by any Zod 4.x copy
 * remain assignable even when the runtime and generated code resolve
 * different Zod versions with incompatible `_zod.version` literals.
 */
export interface XidlSchema {
  parse(value: unknown): unknown;
}

/** JSON wire metadata attached to a field schema. */
export interface XidlJsonMeta {
  name?: string;
  flatten?: boolean;
  ignore?: boolean;
  omitempty?: boolean;
}
