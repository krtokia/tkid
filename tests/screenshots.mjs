// Run after building tkid. Use a local Chromium and playwright-core.
import { spawn, execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync, rmSync, mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { once } from 'node:events'
import { createServer } from 'node:net'
import assert from 'node:assert/strict'
const motion = process.argv.includes('--motion')
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright-core')
const dir = mkdtempSync(resolve('target/screens-'))
const issuer = 'https://op.example.test'
const addr = createServer().listen(0, '127.0.0.1')
await once(addr, 'listening')
const env = {
  TKID_DATA_DIR: dir + '/data',
  TKID_ROOT_KEY_FILE: dir + '/fixture',
  TKID_LISTEN: '127.0.0.1:' + addr.address().port,
  TKID_ISSUER: issuer,
}
addr.close()
writeFileSync(env.TKID_ROOT_KEY_FILE, Buffer.alloc(32, 42), { mode: 0o400 })
const binary = resolve('target/debug/tkid')
const cli = (...args) => execFileSync(binary, args, { cwd: dir, env, encoding: 'utf8' }).trim()
let browser, server
try {
  const token = cli('init', 'demo', 'demo@example.test')
  const themes = { default: 'default' }
  for (const name of ['valley', 'noir'])
    themes[name] = cli('theme', 'import', resolve('examples/themes/' + name))
  if (motion) themes.prism = cli('theme', 'import', resolve('examples/themes/prism'))
  server = spawn(binary, ['serve'], { cwd: dir, env })
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM,
    env: { ...process.env, HOME: dir },
    args: ['--disable-gpu'],
  })
  const page = await browser.newPage({ locale: 'ko-KR' })
  page.setDefaultTimeout(12000)
  const errors = []
  let preview = false
  page.on('pageerror', (e) => errors.push(e.name))
  page.on('console', (m) => {
    if (m.text().includes('Content Security Policy')) errors.push('CSP')
  })
  await page.route('**/*', async (route) => {
    const req = route.request(),
      u = new URL(req.url())
    if (
      u.origin !== issuer ||
      (preview && (req.method() !== 'GET' || u.pathname.includes('passkey')))
    ) {
      errors.push('unexpected request')
      return route.abort()
    }
    const r = await route.fetch({
      url: 'http://' + env.TKID_LISTEN + u.pathname + u.search,
      maxRedirects: 0,
    })
    if (motion && u.pathname.endsWith('/login/passkey/finish')) await page.waitForTimeout(1300)
    if (
      r.status() >= 400 &&
      !(motion && r.status() === 428 && u.pathname === '/api/v1/admin/themes')
    )
      errors.push(u.pathname + ' ' + r.status())
    await route.fulfill({ response: r })
  })
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      protocol: 'ctap2',
      transport: 'internal',
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  })
  await page.goto(issuer + '/enroll')
  await page.locator('input').fill(token)
  await page.locator('button').first().click()
  await page.getByText('패스키 등록', { exact: true }).click()
  await page.waitForURL(issuer + '/')
  await page
    .getByText('패스키 사용', { exact: true })
    .click({ timeout: 1500 })
    .catch(() => {})
  await page.getByText('로그인 완료', { exact: true }).waitFor()
  await page.getByText('내 패스키 관리').click()
  await page.getByText('패스키 추가').waitFor()
  if (motion) {
    const { capture } = await import('./motion.mjs')
    await capture({ page, cdp, themes, cli, issuer, dir, errors })
  } else {
    preview = true
    const shots = process.env.SCREENSHOTS_DIR || 'docs/screenshots'
    mkdirSync(shots, { recursive: true })
    for (const [name, id] of Object.entries(themes)) {
      for (const width of [375, 1280])
        for (const mode of ['light', 'dark'])
          for (const screen of ['login', 'consent']) {
            await page.setViewportSize({ width, height: width === 375 ? 812 : 800 })
            const url =
              issuer + '/admin/preview?' + new URLSearchParams({ theme: id, screen, mode })
            await page.goto(url)
            await page.locator('.panel[inert] h1').waitFor()
            await page.waitForLoadState('networkidle')
            assert.equal(
              await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),
              false,
            )
            assert.equal(await page.evaluate(() => document.documentElement.dataset.mode), mode)
            assert.deepEqual(errors, [])
            await page.screenshot({
              path: shots + '/' + [name, screen, width, mode].join('-') + '.png',
              fullPage: true,
            })
          }
      console.log(name + ' OK')
    }
    for (const screen of ['enroll', 'error', 'account']) {
      await page.goto(issuer + '/admin/preview?theme=default&mode=light&screen=' + screen)
      await page.locator('.panel[inert] h1').waitFor()
    }
    assert.deepEqual(errors, [])
  }
} finally {
  await browser?.close()
  if (server?.exitCode === null && server.signalCode === null) {
    server.kill()
    await once(server, 'exit')
  }
  rmSync(dir, { recursive: true, force: true })
}
