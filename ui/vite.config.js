import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { createReadStream } from 'node:fs'
import { resolve } from 'node:path'

// 개발 서버(npm run dev)에서만 examples/ 의 테마 자산을 /dev-theme/<테마>/<자산 ID> 로 내준다.
// 자산 파일에는 확장자가 없어서 Vite 가 그대로 두면 스크립트로 해석하다 실패한다.
const themeAssets = {
  name: 'tkid-dev-theme-assets',
  apply: 'serve',
  configureServer(server) {
    server.middlewares.use('/dev-theme', (req, res, next) => {
      const m = /^\/([A-Za-z0-9_-]+)\/([A-Za-z0-9_-]+)$/.exec(req.url.split('?')[0])
      if (!m) return next()
      const file = resolve(import.meta.dirname, '../examples/themes', m[1], 'assets', m[2])
      createReadStream(file)
        .on('error', () => next())
        .pipe(res)
    })
  },
}

export default defineConfig({
  plugins: [svelte(), themeAssets],
  build: {
    modulePreload: false,
    rollupOptions: { output: { entryFileNames: 'app.js', assetFileNames: 'app.[ext]' } },
  },
})
