import { readFile } from 'node:fs/promises'
import { resolve } from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { normalizePath, type Plugin } from 'vite'
import { packCatalog, unpackCatalog } from '../../src/lib/i18n/registry/catalog-codec.ts'

const prefix = '\0local-catalog:'

// Keep one lazy import per locale. Only the registry's production imports
// are compacted, so translators and source checks use ordinary JSON.
export function catalogBundle(): Plugin {
  const root = resolve(import.meta.dirname, '../../src/lib/i18n')
  const registry = normalizePath(resolve(root, 'registry/catalog-loaders.ts'))
  return {
    name: 'local-catalogs',
    apply: 'build',
    enforce: 'pre',
    resolveId(source, importer) {
      if (!importer || normalizePath(importer) !== registry) return
      const match = /^\.\.\/([A-Za-z-]+\.json)$/.exec(source)
      if (match) return prefix + match[1] + '.js'
    },
    async load(id) {
      if (!id.startsWith(prefix)) return
      const name = id.slice(prefix.length, -3)
      const path = resolve(root, name)
      this.addWatchFile(path)
      const source = JSON.parse(await readFile(path, 'utf8'))
      const packed = packCatalog(source)
      if (!isDeepStrictEqual(unpackCatalog(packed), source)) {
        this.error(`Translation schema mismatch in ${name}`)
      }
      return `import { unpackCatalog } from '$lib/i18n/registry/catalog-codec'
        export default unpackCatalog(${JSON.stringify(packed)})`
    },
  }
}
