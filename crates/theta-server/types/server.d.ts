// What theta-website answers beside the operations: files, jobs, live sessions, updates, itself. Written by hand; crates/theta-server/tests/app_types.rs asks a
// server for each and fails where a field is not here or no longer there. One field a line.

import type { Answers } from './operations';

export type Operation = keyof Answers;

/** A refused call (theta-runtime `fault`). */
export interface Refusal {
  error: string;
  /** Stable, for programs; docs/reference/server-and-gui.md lists them. */
  code?: string;
  plain?: string;
  fix?: string;
  /** The argument at fault: "bets.river.bet". */
  field?: string;
  /** Of an update refused because calculations are running: how many. */
  running?: number;
}

export interface OperationInfo {
  name: Operation;
  description: string;
  input_schema: Schema;
}

export interface Schema {
  type?: string | string[];
  description?: string;
  title?: string;
  default?: unknown;
  const?: unknown;
  enum?: unknown[];
  properties?: Record<string, Schema>;
  required?: string[];
  items?: Schema;
  oneOf?: Schema[];
  anyOf?: Schema[];
  minimum?: number;
  maximum?: number;
}

/** How far a job is. Every operation that reports has `status` and most a `fraction`; the rest is of the kind of calculation. */
export interface Progress {
  phase?: string;
  status?: string;
  /** 0 to 1. */
  fraction?: number | null;
  done?: boolean;
  cancelled?: boolean;
  elapsed_ms?: number;
  total?: number;
  // An enumerated preflop solve.
  step?: number | null;
  iteration?: number;
  max_exploit?: number | null;
  // Sampling.
  deals?: number;
  deals_per_second?: number;
  ci?: number | null;
  target_ci?: number | null;
  time_left_ms?: number | null;
  eta?: string | null;
  // A postflop solve.
  building?: boolean;
  handle?: string | null;
  iterations?: number;
  exploitability?: number;
  exploitability_pct?: number;
  /** What it solves to, % of the pot, held against `accuracy_of`. */
  target_exploitability_pct?: number;
  accuracy_of?: string;
  ev?: number[];
  estimate?: Answers['postflop_solve']['estimate'] | null;
  checks?: Array<{ iteration: number }>;
  checks_total?: number;
  convergence?: string;
  worst_gain?: Side | null;
  weaker_side?: Side | null;
}

/** One player's side of an accuracy (theta-study worst_gain.rs). */
export interface Side {
  player: string;
  gain_pct: number;
  gain?: number;
  seat?: string;
}

export interface JobStatus<Name extends Operation = Operation> extends Partial<Refusal> {
  job: number;
  operation: string;
  state: 'running' | 'done' | 'failed';
  /** Told to stop, and still at work. */
  stopping: boolean;
  progress: Progress | null;
  /** Once it is done. */
  result?: Answers[Name];
  text?: string;
}

/** A line of `GET /api/jobs`: what works or waits to, whoever keeps it. */
export interface Work {
  kind: 'job' | 'live' | 'report';
  id: number | string;
  operation: string;
  /** What it works on, in a few words; null: its arguments do not say. */
  about: string | null;
  /** The chips of a postflop spot, in those of its question. */
  amounts: { pot: number; least_behind: number | null; most_behind: number | null; big_blind: number | null } | null;
  state: 'waiting' | 'running' | 'idle' | 'done' | 'failed';
  stopping: boolean;
  /** ms since 1970; null: it waits. */
  started: number | null;
  /** Somebody waits for its answer, and it ends when they go. */
  caller_waits: boolean;
  progress: Progress | null;
}

/** What a job or a live hand was asked: `GET /api/jobs/<id>/arguments`, `GET /api/live/<id>/arguments`. */
export interface Question {
  operation: string;
  arguments: Record<string, unknown>;
}

export interface LiveStatus extends Partial<Omit<Refusal, 'error'>> {
  session: string;
  engine: 'enumerated' | 'monte_carlo';
  state: 'building' | 'running' | 'idle' | 'failed';
  revision: number;
  iterations: number;
  progress: Progress | null;
  /** How the latest steps went. */
  last: { applied: number; of: number; cancelled: boolean; partial: number; error: string | null } | null;
  error: string | null;
  bytes: number;
  idle_ms: number;
  // Monte Carlo.
  work?: string | null;
  dirty?: boolean;
  written_ms?: number | null;
  autosave_seconds?: number;
  readers?: number;
  deals?: number;
  /** A save waits until a group of rare spots is done. */
  save_waits?: boolean;
}

export interface LiveResult {
  result: Answers['nash'] & Answers['load'];
  text: string;
  state: LiveStatus['state'];
  revision: number;
  iterations: number;
  progress: Progress | null;
}

export interface FolderInfo {
  workspace: string;
  home: string | null;
  root: string | null;
  work: string;
  open: string;
  separator: string;
}

export interface FileEntry {
  name: string;
  path: string;
  dir: boolean;
  size: number | null;
  modified: number | null;
  /** What a .theta file holds. */
  kind: 'preflop' | 'postflop' | 'multiway' | null;
}

export interface Listing {
  path: string;
  parent: string | null;
  entries: FileEntry[];
}

export interface FileStat {
  path: string;
  exists: boolean;
  dir?: boolean;
  size?: number;
  modified?: number | null;
}

export interface WrittenFile {
  path: string;
  size: number;
}

export interface UpdateStatus {
  state: string;
  current: number | null;
  latest: number | null;
  behind: number;
  title: string;
  at: string;
  why: string | null;
  branch: string | null;
  published: boolean;
  built: number | null;
  rebuild: boolean;
  manual: boolean;
  instructions: string | null;
  step: string | null;
  recover: string | null;
  error: string | null;
  checked: boolean;
  boot: number;
  restarts: boolean;
  running: number;
}

export interface ServerStatus {
  version: string;
  release: number | null;
  pid: number;
  cores: number | null;
  memory: { process: number | null; total: number | null; available: number | null };
  live: { count: number; bytes: number; max_sessions: number; max_bytes: number; idle_seconds: number; autosave_seconds: number };
  started: number | null;
  binary_newer: boolean;
}
