// Writes a gzipped copy beside each script and style sheet of the build. The TV sends that copy
// as it is to a browser that takes gzip, and so never compresses anything itself.
import type { Plugin } from 'vite';

async function gzip(source: string | Uint8Array): Promise<Uint8Array> {
  const packed = new Blob([source as BlobPart]).stream().pipeThrough(new CompressionStream('gzip'));
  return new Uint8Array(await new Response(packed).arrayBuffer());
}

export function gzipped(): Plugin {
  return {
    name: 'lounge-gzipped',
    apply: 'build',
    generateBundle: {
      // After every other plugin has had the bundle, so each file is packed as it is written.
      order: 'post',
      async handler(_, bundle) {
        for (const file of Object.values(bundle)) {
          if (!/\.(js|css)$/.test(file.fileName)) continue;
          const source = file.type === 'chunk' ? file.code : file.source;
          this.emitFile({ type: 'asset', fileName: `${file.fileName}.gz`, source: await gzip(source) });
        }
      },
    },
  };
}
