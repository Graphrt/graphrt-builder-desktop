/**
 * Where the figures of a run's answer come from. Mirrors the serde types in
 * `src-tauri/src/run_provenance.rs`; keep both sides in sync.
 */

/** Where a fact's value was read from, as the workflow author wrote it. */
export interface FactSource {
  /** The step the value was read from. */
  node: string | null
  /** That step's kind (`http-request`, `code`...). */
  kind: string | null
  query: string | null
  file: string | null
  row: string | null
  column: string | null
  /** When the value was collected (RFC 3339). */
  at: string | null
}

/** One figure of a report with its source. */
export interface ProvenanceFact {
  id: string
  label: string | null
  value: unknown
  unit: string | null
  source: FactSource
}

/** A figure of the answer, as written, that is the value of the facts `factIds`. */
export interface SourcedFigure {
  number: string
  factIds: string[]
}

/** A figure of the answer the runtime could not source. */
export interface UnsourcedFigure {
  number: string
  /** `unsourced` (no fact cited) or `mismatch` (not the value of the cited fact). */
  reason: string
  message: string
}

export interface RunProvenance {
  /** The facts the sourced figures come from. */
  facts: ProvenanceFact[]
  sourced: SourcedFigure[]
  unsourced: UnsourcedFigure[]
}
