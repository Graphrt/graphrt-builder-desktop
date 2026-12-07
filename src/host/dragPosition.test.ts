import { dragPositionInCssPixels } from './dragPosition'

describe('dragPositionInCssPixels', () => {
  it('divides the physical pixels of macOS and Windows by the display scale', () => {
    expect(dragPositionInCssPixels({ x: 400, y: 200 }, 2, 'macos')).toEqual({ x: 200, y: 100 })
    expect(dragPositionInCssPixels({ x: 300, y: 150 }, 1.5, 'windows')).toEqual({ x: 200, y: 100 })
  })

  it('keeps the logical pixels WebKitGTK reports on Linux, on a HiDPI screen too', () => {
    expect(dragPositionInCssPixels({ x: 200, y: 100 }, 2, 'linux')).toEqual({ x: 200, y: 100 })
    expect(dragPositionInCssPixels({ x: 200, y: 100 }, 1, 'linux')).toEqual({ x: 200, y: 100 })
  })
})
