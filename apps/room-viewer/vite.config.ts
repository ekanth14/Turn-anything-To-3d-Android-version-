import { resolve } from 'node:path';
import { defineConfig } from 'vite';

const appRoot = import.meta.dirname;
const repoRoot = resolve(appRoot, '../..');

export default defineConfig({
  root: appRoot,
  publicDir: resolve(repoRoot, 'data/web-assets'),
  server: {
    host: '127.0.0.1',
    port: 5188,
    strictPort: true,
    fs: { allow: [repoRoot] },
  },
  build: {
    outDir: resolve(appRoot, 'dist'),
    emptyOutDir: true,
  },
});
