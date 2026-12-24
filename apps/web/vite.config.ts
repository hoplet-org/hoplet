import path from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import { tanstackRouter } from '@tanstack/router-plugin/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [
    tanstackRouter({ target: 'react', autoCodeSplitting: true }),
    react(),
    tailwindcss(),
  ],
  resolve: {
    alias: { '@': path.resolve(import.meta.dirname, './src') },
  },
  server: {
    port: 5173,
    proxy: {
      '/api': { target: 'http://127.0.0.1:7460', ws: true },
      '^/mcp(?:[/?]|$)': { target: 'http://127.0.0.1:7460' },
      '^/oauth(?:/|\\?|$)': { target: 'http://127.0.0.1:7460' },
      '^/\\.well-known(?:/|\\?|$)': { target: 'http://127.0.0.1:7460' },
    },
  },
  build: {
    target: 'es2023',
    sourcemap: false,
  },
})
