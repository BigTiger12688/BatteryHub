// Regenerate the checked-in Windows icons after editing frontend/public/batteryhub.svg.
// Run with Node and sharp 0.35.x available. No dependency on this tool at build time.
const { readFileSync, writeFileSync } = require('node:fs')
const { join } = require('node:path')
const sharp = require('sharp')

const source = readFileSync(join(__dirname, '../frontend/public/batteryhub.svg'))
const icons = join(__dirname, '../icons')
// Keep the full-resolution image first for readers that take frame zero.
const sizes = [256, 128, 96, 64, 48, 40, 32, 24, 20, 16]

async function render() {
  // Rasterize once at 8x the largest output. Resize with alpha to avoid
  // black fringes on the transparent corners of the rounded tile.
  const master = await sharp(source, { density: 72 * 8 }).ensureAlpha().png().toBuffer()
  const header = Buffer.alloc(6 + sizes.length * 16)
  header.writeUInt16LE(1, 2)
  header.writeUInt16LE(sizes.length, 4)
  const frames = []
  let offset = header.length
  for (const [index, size] of sizes.entries()) {
    const png = await sharp(master).resize(size, size, { kernel: 'lanczos3' })
      .png({ compressionLevel: 9 }).toBuffer()
    // The docs site uses a standalone PNG. Windows reads every size from the ICO.
    if (size === 128) writeFileSync(join(icons, '128x128.png'), png)
    // Windows ICO accepts PNG-compressed 32-bit entries. A zero dimension
    // represents 256 pixels in the one-byte directory fields.
    const entry = 6 + index * 16
    header[entry] = header[entry + 1] = size & 255
    header.writeUInt16LE(1, entry + 4)
    header.writeUInt16LE(32, entry + 6)
    header.writeUInt32LE(png.length, entry + 8)
    header.writeUInt32LE(offset, entry + 12)
    frames.push(png)
    offset += png.length
  }
  writeFileSync(join(icons, 'icon.ico'), Buffer.concat([header, ...frames]))
}

render().catch(error => { console.error(error); process.exitCode = 1 })
