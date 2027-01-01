/** One of several forms, to be read: every field any of them has, each perhaps not there. */
export type AnyOf<U> = { [K in U extends unknown ? keyof U : never]?: U extends Partial<Record<K, infer V>> ? V : never };
