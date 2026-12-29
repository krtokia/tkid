// Run from the repository root. Use the built App and its /admin/preview fixtures.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { previewStyle } from '../../ui/src/palette.js'
import { draw } from './draw.mjs'

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright-core')
const theme = JSON.parse(
  execFileSync('python3', [
    '-c',
    'import json,tomllib;print(json.dumps(tomllib.load(open("src/theme/default.toml","rb"))))',
  ]),
)
theme.background.kind = 'image'
const sizes = [
  [375, 812],
  [390, 844],
  [430, 932],
  [768, 1024],
  [1024, 768],
  [1280, 800],
  [1440, 900],
  [1920, 1080],
]
const sources = { center: [1920, 1080], split: [1800, 1800] }
const out = 'docs/img'
mkdirSync(out, { recursive: true })
mkdirSync('target/image-guide', { recursive: true })
let total = 0
function save(name, png) {
  assert.ok(png.length <= 320 * 1024, name)
  total += png.length
  writeFileSync(out + '/' + name + '.png', png)
}

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM,
  env: { ...process.env, HOME: process.cwd() + '/target/image-guide' },
  args: ['--disable-gpu'],
})
try {
  console.log(browser.version())
  const page = await browser.newPage({
    locale: 'ko-KR',
    timezoneId: 'Asia/Seoul',
    deviceScaleFactor: 1,
  })
  const canvas = async (kind, data) =>
    Buffer.from(await page.evaluate(draw, { kind, ...data }), 'base64')
  let image
  const errors = []
  page.on('pageerror', (e) => errors.push(e.message))
  // Serve only local build output. The preview needs no tkid database, credentials or network.
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url())
    assert.equal(url.origin, 'https://op.example.test')
    switch (url.pathname) {
      case '/admin/preview':
        return route.fulfill({ path: 'ui/dist/index.html' })
      case '/app.css':
      case '/app.js':
        return route.fulfill({ path: 'ui/dist' + url.pathname })
      case '/api/v1/theme':
        return route.fulfill({ json: { ...theme, id: 'grid' } })
      case '/themes/grid/image':
        return route.fulfill({ body: image, contentType: 'image/png' })
      case '/themes/grid/style.css': {
        const vars = {}
        previewStyle({ setProperty: (k, v) => (vars[k] = v) }, theme, 'light', 1, 812)
        // App preview uses viewport units and a CSS image, unlike the editor's canvas.
        vars['--art'] = 'url(/themes/grid/image)'
        vars['--padding'] = vars['--padding'].replace('cqw', 'vw')
        const body =
          ':root{' +
          Object.entries(vars)
            .map(([k, v]) => k + ':' + v)
            .join(';') +
          '}'
        return route.fulfill({ body, contentType: 'text/css' })
      }
      default:
        throw Error(url.pathname)
    }
  })
  async function preview(screen) {
    await page.goto('https://op.example.test/admin/preview?theme=grid&mode=light&screen=' + screen)
    await page.locator('.panel.ready[inert]').waitFor()
    await page.evaluate(async () => {
      await document.fonts.ready
      const img = new Image()
      img.src = '/themes/grid/image'
      await img.decode()
    })
    assert.deepEqual(errors, [])
  }
  for (const [placement, source] of Object.entries(sources)) {
    theme.layout.placement = placement
    const safe =
      placement === 'split'
        ? [[20, 30, 60, 18]]
        : [
            [40, 3, 20, 8],
            [40, 89, 20, 8],
          ]
    image = await canvas('grid', { source })
    save(placement + '-grid', image)
    const rows = sizes.map(([width, height]) => ({ width, height }))
    for (const screen of ['login', 'enroll', 'consent', 'error', 'account']) {
      theme.layout.mobile = placement === 'split' ? 'top' : 'center'
      await preview(screen)
      for (const row of rows) {
        const { width, height } = row
        await page.setViewportSize({ width, height })
        const { box, card } = await page.evaluate(() => {
          const rect = (selector) =>
            document.querySelector(selector).getBoundingClientRect().toJSON()
          return { box: rect('.backdrop'), card: rect('.panel') }
        })
        row[screen] = card.height
        assert.equal(box.width, placement === 'split' && width >= 800 ? width / 2 : width)
        assert.ok(
          Math.abs(box.height - (placement === 'split' && width < 800 ? height * 0.34 : height)) <
            0.02,
        )
        const scale = Math.max(box.width / source[0], box.height / source[1])
        // Invert the centered cover transform. Rectangles are [x, y, width, height] in %.
        const dx = 100 / (source[0] * scale),
          dy = 100 / (source[1] * scale)
        const x = (100 - box.width * dx) / 2,
          y = (100 - box.height * dy) / 2
        for (const [a, b, w, h] of safe) {
          assert.ok(x <= a && a + w <= 100 - x && y <= b && b + h <= 100 - y, 'safe zone cropped')
          assert.ok(
            (a + w - x) / dx <= card.left ||
              (a - x) / dx >= card.right ||
              (b + h - y) / dy <= card.top ||
              (b - y) / dy >= card.bottom,
            'safe zone covered on ' + screen,
          )
        }
        if (screen !== 'login') continue
        row.crop = [x, y, 100 - 2 * x, 100 - 2 * y]
        row.top = card.top
        row.band = box.height
        if (card.left < box.right)
          row.mask = [
            x + card.left * dx,
            y + card.top * dy,
            card.width * dx,
            (Math.min(card.bottom, box.bottom) - card.top) * dy,
          ]
        if (width === 375 || width === 1280) save(placement + '-' + width, await page.screenshot())
      }
    }
    if (placement === 'split') {
      theme.layout.mobile = 'center'
      await preview('login')
      for (const row of rows.filter((r) => r.width < 800)) {
        await page.setViewportSize({ width: row.width, height: row.height })
        row.middle = (await page.locator('.panel').boundingBox()).y
      }
    }
    console.table(
      rows.map(({ crop, mask, ...r }) => ({
        ...r,
        crop: crop.map((n) => n.toFixed(2)).join(' '),
        mask: mask?.map((n) => n.toFixed(2)).join(' '),
      })),
    )
    writeFileSync('target/image-guide/' + placement + '.json', JSON.stringify(rows, null, 2))
    save(placement + '-map', await canvas('map', { placement, source, rows, safe }))
  }
  theme.layout.placement = 'center'
  await page.setViewportSize({ width: 375, height: 812 })
  const examples = []
  for (const [x, y] of [
    [50, 8],
    [50, 50],
    [20, 8],
  ]) {
    image = await canvas('landscape', { source: sources.center, x, y })
    await preview('login')
    examples.push({
      image: image.toString('base64'),
      shot: (await page.screenshot()).toString('base64'),
    })
  }
  save('examples', await canvas('examples', { examples }))
  assert.ok(total <= 2 * 1024 * 1024)
  console.log(total, 'bytes')
} finally {
  await browser.close()
}
