import { render, screen, within } from '@testing-library/react'
import type { PluginNeed } from '@/api/projectTypes'
import { NeededPluginsList } from './NeededPluginsList'

const needs: PluginNeed[] = [
  { name: 'shop_sales', displayName: 'Shop Sales', state: 'project' },
  { name: 'excel-csv', displayName: 'Excel & CSV', state: 'installed' },
  { name: 'duckdb', displayName: 'DuckDB', state: 'catalog' },
  { name: 'pptx-template', displayName: 'PowerPoint Template', state: 'newerApp' },
  { name: 'nowhere-tools', displayName: 'Nowhere Tools', state: 'missing' },
]

describe('NeededPluginsList', () => {
  it('says where each plugin the workflows use comes from', () => {
    render(<NeededPluginsList plugins={needs} />)

    const rows = screen.getAllByRole('listitem')
    expect(rows.map((row) => row.textContent)).toEqual([
      'Shop SalesComes with the project',
      'Excel & CSVInstalled',
      'DuckDBWill be installed from the catalog when you first test it',
      'PowerPoint TemplateNeeds a newer version of graphrt',
      'Nowhere ToolsNot found in the catalog',
    ])
    expect(within(rows[3]).getByText('Needs a newer version of graphrt')).toHaveClass('text-danger')
    expect(within(rows[4]).getByText('Not found in the catalog')).toHaveClass('text-danger')
  })
})
