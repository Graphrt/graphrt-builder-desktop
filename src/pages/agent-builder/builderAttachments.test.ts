import type { ChatFileOutcome } from '@/api/types'
import { hasAcceptedExtension } from '@/lib/fileDrop'
import { act, renderHook, waitFor } from '@testing-library/react'
import { resetSampleAgents } from '@/api/sampleBackend/agents'
import { resetSampleBuilder } from '@/api/sampleBackend/builder'
import { attachmentsRequest, builderChatDropAccept, builderChatExtensions, chipsOf, describeRefusal, pastedImageFiles, useBuilderAttachments, type BuilderAttachment } from './builderAttachments'

function item(overrides: Partial<BuilderAttachment> & Pick<BuilderAttachment, 'source'>): BuilderAttachment {
  return { id: 'file-1', name: 'a.pdf', kind: 'document', sizeBytes: 10, thumbnail: null, ...overrides }
}

describe('what the builder chat takes', () => {
  it('takes the documents of New agent and pictures, not the example-only types', () => {
    for (const name of ['a.pdf', 'a.docx', 'a.md', 'a.txt', 'a.xlsx', 'a.csv', 'a.tsv', 'a.pptx', 'a.png', 'a.JPG', 'a.jpeg', 'a.gif', 'a.webp']) {
      expect(hasAcceptedExtension(name, builderChatExtensions), name).toBe(true)
    }
    for (const name of ['a.xls', 'a.xlsm', 'a.parquet', 'a.exe', 'a.svg', 'a.heic', 'a.sh']) {
      expect(hasAcceptedExtension(name, builderChatExtensions), name).toBe(false)
    }
    expect(builderChatDropAccept).toMatchObject({ files: true, folders: false })
  })
})

describe('attachmentsRequest', () => {
  it('sends paths as paths and pasted pictures with their bytes, in the order they were added', () => {
    const request = attachmentsRequest([
      item({ id: '1', source: { type: 'path', path: '/home/ana/a.pdf' } }),
      item({ id: '2', name: 'Pasted picture.png', kind: 'picture', source: { type: 'pasted', picture: { name: 'Pasted picture.png', dataBase64: 'AAAA' } } }),
      item({ id: '3', source: { type: 'path', path: '/home/ana/b.csv' } }),
    ])
    expect(request).toEqual({ paths: ['/home/ana/a.pdf', '/home/ana/b.csv'], pastedPictures: [{ name: 'Pasted picture.png', dataBase64: 'AAAA' }] })
  })

  it('keeps only what a chip shows of a sent file: no path and no bytes', () => {
    const chips = chipsOf([item({ source: { type: 'path', path: '/secret/place/a.pdf' }, thumbnail: 'data:image/png;base64,xx' })])
    expect(chips).toEqual([{ name: 'a.pdf', kind: 'document', sizeBytes: 10, thumbnail: 'data:image/png;base64,xx' }])
    expect(JSON.stringify(chips)).not.toContain('/secret')
  })
})

describe('pastedImageFiles', () => {
  const picture = new File(['x'], 'image.png', { type: 'image/png' })
  const clipboard = (types: string[], files: File[]) => ({ types, files }) as unknown as DataTransfer

  it('returns a copied screenshot and nothing for text or an empty clipboard', () => {
    expect(pastedImageFiles(clipboard(['Files'], [picture]))).toEqual([picture])
    expect(pastedImageFiles(clipboard(['text/plain'], []))).toEqual([])
    expect(pastedImageFiles(null)).toEqual([])
  })

  it('leaves a clipboard with text alone (a copied web page holds both) and non-pictures out', () => {
    expect(pastedImageFiles(clipboard(['text/plain', 'Files'], [picture]))).toEqual([])
    expect(pastedImageFiles(clipboard(['Files'], [new File(['x'], 'a.pdf', { type: 'application/pdf' })]))).toEqual([])
  })
})

describe('describeRefusal', () => {
  const outcome = (overrides: Partial<ChatFileOutcome>): ChatFileOutcome => ({ name: 'x.png', kind: null, sizeBytes: 0, thumbnail: null, problem: 'too_large', model: null, ...overrides })

  it('names the file and the reason', () => {
    expect(describeRefusal(outcome({ name: 'big.pdf', problem: 'too_large' }))).toBe('big.pdf was not attached: it is larger than 25 MB')
    expect(describeRefusal(outcome({ problem: 'no_readable_text' }))).toContain('no text the builder can read')
  })

  it('names the model that cannot look at pictures and what to do', () => {
    const text = describeRefusal(outcome({ problem: 'model_sees_no_pictures', model: 'gpt-3.5-turbo' }))
    expect(text).toContain('gpt-3.5-turbo')
    expect(text).toContain('Choose another model')
  })
})

describe('useBuilderAttachments and the agent', () => {
  beforeEach(() => {
    resetSampleAgents()
    resetSampleBuilder()
  })

  async function renderWithFile(agentId: string | null) {
    const hook = renderHook(({ id }: { id: string | null }) => useBuilderAttachments(id), { initialProps: { id: agentId } })
    act(() => hook.result.current.addPaths(['price list.pdf']))
    await waitFor(() => expect(hook.result.current.items).toHaveLength(1))
    return hook
  }

  it('keeps a file picked while the agent was still loading', async () => {
    const hook = await renderWithFile(null)
    hook.rerender({ id: 'maps-leads' })
    expect(hook.result.current.items).toHaveLength(1)
  })

  it('starts another agent with no files, also when nothing was known in between', async () => {
    const hook = await renderWithFile('maps-leads')
    hook.rerender({ id: 'other-agent' })
    expect(hook.result.current.items).toHaveLength(0)

    const second = await renderWithFile('maps-leads')
    second.rerender({ id: null })
    expect(second.result.current.items).toHaveLength(1)
    second.rerender({ id: 'other-agent' })
    expect(second.result.current.items).toHaveLength(0)
  })
})
