import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

export default defineConfig({
  plugins: [svelte()],
  // 개발 서버(npm run dev)가 examples/ 의 테마 그림을 읽을 수 있게. 빌드에는 영향 없음.
  server: { fs: { allow: ['..'] } },
  build: {
    modulePreload: false,
    rollupOptions: { output: { entryFileNames: 'app.js', assetFileNames: 'app.[ext]' } },
  },
})
