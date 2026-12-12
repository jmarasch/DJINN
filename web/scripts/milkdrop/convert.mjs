// Converts a .milk file the way the frame does (bracketed first) and prints the shaders.
import fs from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'
const web = path.resolve(process.argv[2])
const { bracketPreset } = await import(web + '/src/milkdrop/bracket.ts')
const conv = createRequire(import.meta.url)(web + '/node_modules/milkdrop-preset-converter')
try {
  const out = await conv.convertPreset(bracketPreset(fs.readFileSync(process.argv[3], 'utf8')))
  console.log('--- warp\n' + out.warp + '\n--- comp\n' + out.comp)
} catch (e) {
  console.log('failed:', e)
}
