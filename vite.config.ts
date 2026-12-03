import { defineConfig } from 'vite'
import { configDefaults } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { readFileSync } from 'node:fs'
import { fileURLToPath, URL } from 'node:url'

const packageVersion = (JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as { version: string }).version

/** Sample backend modules: only the browser preview and tests use them. */
function isSampleBackendModule(moduleId: string): boolean {
  return moduleId.includes('/src/api/sampleBackend/')
}

/** The paths the Studio page asks its server for (src/host/web.ts, src/host/webSession.ts). */
function studioDevProxy(target: string) {
  return Object.fromEntries(['/rpc', '/events', '/channels', '/files', '/session', '/auth', '/api'].map((path) => [path, { target, changeOrigin: false }]))
}

export default defineConfig(({ mode }) => ({
  // Relative asset paths: Tauri serves `dist/` (frontendDist) from its own
  // custom protocol, not from the site root of a web server. The Studio build
  // (`vite build --mode web`) is served at the site root by the builder server.
  base: mode === 'web' ? '/' : './',
  // Keep Rust compile errors from tauri dev visible in the terminal
  clearScreen: false,
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  define: {
    // The production build is the desktop app, which always has the Rust backend:
    // every `if (__SAMPLE_BACKEND__ && !isDesktopApp())` branch in src/api becomes
    // dead code, and the sample backend and its fixtures drop out of the bundle.
    // `pnpm dev` (browser preview, tauri dev) and tests keep it.
    // The Studio build (`--mode web`) has its server, so it drops the sample backend too.
    __SAMPLE_BACKEND__: JSON.stringify(mode !== 'production' && mode !== 'web'),
    // Graphrt Studio: the web host (src/host/web.ts) instead of Tauri.
    __WEB_HOST__: JSON.stringify(mode === 'web'),
    __APP_VERSION__: JSON.stringify(packageVersion),
    // Background loading of common screens (src/lib/prefetchWhenIdle.ts): production only,
    // so tests and the dev server do not load every screen.
    __IDLE_PREFETCH__: JSON.stringify(mode === 'production' || mode === 'web'),
  },
  server: {
    port: 5173,
    strictPort: true,
    // `pnpm dev:web`: the Studio build against a builder server running on this computer
    // (STUDIO_SERVER, default http://127.0.0.1:8443).
    proxy: mode === 'web' ? studioDevProxy(process.env.STUDIO_SERVER ?? 'http://127.0.0.1:8443') : undefined,
  },
  build: {
    // The webviews Tauri 2 runs in: WKWebView (Safari 15+ on the macOS versions we
    // support), WebView2 (evergreen Chromium) and WebKitGTK 2.36+. Targeting them instead
    // of Vite's 2020-era default skips transpiling syntax they all support natively.
    target: ['es2022', 'chrome110', 'safari15'],
    minify: 'esbuild',
    cssMinify: 'esbuild',
    // Every screen is its own chunk; the largest one left is the ELK worker (about
    // 1.6 MB), loaded only when the Nodes canvas lays out a graph. It comes from disk
    // inside the desktop app, so the 500 kB web default would only warn about it.
    chunkSizeWarningLimit: 1700,
    rollupOptions: {
      // Sample modules build their seed data at the top level; marking them free of
      // side effects lets Rollup drop them once nothing reads their exports.
      treeshake: { moduleSideEffects: (moduleId) => !isSampleBackendModule(moduleId) },
    },
  },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    css: false,
    // Full-page tests can exceed Vitest's 5 s default when the machine is busy
    testTimeout: 15_000,
    // Agent worktrees under .claude/ hold other copies of the repo
    exclude: [...configDefaults.exclude, '.claude/**', 'src-tauri/**'],
  },
}))
