import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { resolve } from 'node:path';

// 产物直接输出到 Rust 的 static/ 目录，由 rust-embed 编进二进制。
// base 用 /assets/ 与后端路由一致。
export default defineConfig({
  base: '/assets/',
  plugins: [react()],
  resolve: {
    alias: { '@': resolve(__dirname, 'src') },
  },
  build: {
    outDir: resolve(__dirname, '../static'),
    // 必须清空：否则每次构建都会留下上一个版本带 hash 的 app-*.js，
    // 越堆越多且会让 CI 的产物 diff 检查误报。
    // favicon 等非 Vite 产物改由 public/ 提供，不会被清掉。
    emptyOutDir: true,
    manifest: false,
    rollupOptions: {
      output: {
        entryFileNames: 'app-[hash].js',
        chunkFileNames: 'chunk-[hash].js',
        assetFileNames: (info) => {
          const n = info.names?.[0] ?? info.name ?? '';
          if (n.endsWith('.css')) return 'app-[hash].css';
          return 'asset-[hash][extname]';
        },
      },
    },
  },
});
