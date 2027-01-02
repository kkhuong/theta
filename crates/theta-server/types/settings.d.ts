// The settings of a form as js/advancedmodel.js describes them (its head says what each field means).

/** A form of a page: its fields are of every kind and are read and written by their names. */
export type Form = Record<string, any>;

/** A choice of a menu: value, label, tooltip, why it cannot be taken here, not offered (unless it is the one chosen). */
export type Option = [value: string | number, label: string, tip?: string | null, off?: ((f: Form) => string) | null, hidden?: boolean];

/** What a grid's fields hold: row -> column -> text. */
export type GridValue = Record<string, Record<string, string | number | undefined>>;

/** A value is of the setting's own kind, a request of whichever operation the settings belong to: `any` in what follows is one of these two. */
interface Base {
  key: string;
  arg: string;
  label: string;
  group?: string;
  help?: string;
  unit?: string;
  under?: string;
  how?: boolean;
  always?: boolean;
  blank?: string;
  /** An example in an empty field. */
  placeholder?(f: Form): string;
  /** Of a flop report: counts for Best size only; for both. */
  best?: boolean;
  sweeps?: boolean;
  only?(f: Form): unknown;
  off?(f: Form): string;
  defText?(f: Form): string;
  check?(v: any, f: Form): string;
  send?(v: any, args: any, f: Form): void;
  read?(args: any, chips: number): any;
}

/** A table of text fields. */
export type Grid = { kind: 'grid'; def?: string; rows: Array<[string, string]>; cols: Array<[string, string]>; rowOff?(row: string, f: Form): string; colOff?: Record<string, (f: Form) => string>; look?(row: string): (typed: string) => { why?: string; shown?: string } };

export type Setting = Base & (
  | { kind: 'num'; def?: number | string | null; min?: number; max?: number; int?: boolean; scale?: number; step?: boolean; chips?: boolean }
  | { kind: 'text'; def?: string | null }
  | { kind: 'json'; def?: string | null; lines?: boolean }
  | { kind: 'select'; def?: string | number | null; options: Option[] }
  | Grid
);
