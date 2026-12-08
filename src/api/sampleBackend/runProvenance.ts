import type { RunProvenance } from '../runProvenanceTypes'

/**
 * Provenance for the browser preview and tests. A run has none unless the answer holds the
 * demo CRM sentence below (the same facts as graphrt's `examples/provenance/crm-report.yaml`),
 * which lets the preview show the source cards.
 */
const demoProvenance: RunProvenance = {
  facts: [
    {
      id: 'won_value',
      label: 'Value of the deals won',
      value: 245500000,
      unit: 'IDR',
      source: { node: 'totals', kind: 'code', query: 'sum(value) where stage = won', file: 'deals.json', row: null, column: 'value', at: '2026-12-08T05:53:34Z' },
    },
    {
      id: 'won_count',
      label: 'Deals won',
      value: 3,
      unit: null,
      source: { node: 'totals', kind: 'code', query: 'deals where stage = won', file: 'deals.json', row: null, column: 'stage', at: '2026-12-08T05:53:34Z' },
    },
  ],
  sourced: [
    { number: '245.5 million', factIds: ['won_value'] },
    { number: '3', factIds: ['won_count'] },
  ],
  unsourced: [{ number: '17', reason: 'unsourced', message: '17 has no source: cite the fact it comes from, as [[id]]' }],
}

export const sampleRunProvenanceBackend = {
  getRunProvenance(_runId: string, text: string): Promise<RunProvenance | null> {
    return Promise.resolve(text.includes('245.5 million') ? demoProvenance : null)
  },
}
