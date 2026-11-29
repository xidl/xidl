import type { OperationDescriptor } from './types.js';

/** Identity helper that infers the service and handler of an operation. */
export function defineOperation<TService, THandler extends keyof TService>(
  operation: OperationDescriptor<TService, THandler>,
): OperationDescriptor<TService, THandler> {
  return operation;
}
