import assert from 'node:assert/strict'
import { mkdirSync, writeFileSync, readFileSync } from 'node:fs'
import { DatabaseSync } from 'node:sqlite'
const out = 'docs/screenshots/motion'
const mobile = { width: 375, height: 812 }
export async function capture({ page, cdp, themes, cli, issuer, dir, errors }) {
  mkdirSync(out, { recursive: true })
  await page.setViewportSize({ width: 1440, height: 1024 })
  await page.getByText('테마 편집', { exact: true }).click()
  const choose = page.getByLabel('테마 목록')
  await choose.selectOption(themes.prism)
  const panel = page.locator('.viewport .panel[inert]')
  await panel.getByText('다시 만나 반가워요').waitFor()
  const btn = (name) => page.getByRole('button', { name, exact: true })
  await btn('어둡게').click()
  await page.waitForTimeout(850)
  assert.deepEqual(errors, [])
  await page.screenshot({ path: out + '/editor-desktop.png' })
  await page.setViewportSize(mobile)
  await page.waitForTimeout(300)
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 375)
  await page.screenshot({ path: out + '/editor-phone.png', fullPage: true })
  await page.setViewportSize({ width: 1440, height: 1024 })
  await page.evaluate(() => {
    for (const origin of ['https://bad.test', location.origin])
      window.dispatchEvent(
        new MessageEvent('message', {
          origin,
          data: {
            screen: 'error',
            theme: { name: 'injected' },
            copy: { ko: { title: 'injected' } },
          },
        }),
      )
  })
  assert.equal(await panel.locator('h1').textContent(), '다시 만나 반가워요')
  await btn('문구').click()
  await page.getByLabel('제목').fill('저장하기 전')
  await panel.getByText('저장하기 전').waitFor()
  await btn('색상').click()
  const surface = page.locator('input[type=color]').nth(1)
  const original = await surface.inputValue()
  await surface.fill('#faf8ff')
  assert.ok(await btn('새 초안 저장').isDisabled())
  await surface.fill(original)
  await btn('데스크톱').click()
  await page.waitForFunction(() => document.querySelector('.viewport').clientWidth === 1120)
  for (const screen of ['consent', 'enroll', 'error', 'account', 'login']) {
    await page.getByLabel('미리 볼 화면').selectOption(screen)
    await panel.locator('h1').waitFor()
    if (screen === 'consent')
      assert.equal(
        await panel.getByText('거절').evaluate((el) => getComputedStyle(el).opacity),
        '1',
      )
  }
  await btn('폰').click()
  await btn('다시 재생').click()
  await panel.getByText('패스키 확인 중…').waitFor()
  await panel.getByText('로그인 완료').waitFor()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.waitForTimeout(150)
  assert.equal(await page.evaluate(() => document.getAnimations().length), 0)
  assert.equal(await page.locator('.backdrop > canvas').count(), 0)
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await page.locator('.backdrop > canvas').waitFor()
  await page.evaluate(() => {
    Object.defineProperty(document, 'hidden', { configurable: true, value: true })
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await page.locator('.backdrop.paused').waitFor()
  assert.ok(
    await page.evaluate(() => document.getAnimations().every((a) => a.playState === 'paused')),
  )
  await page.evaluate(() => {
    delete document.hidden
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await btn('배경').click()
  await page.locator('input[type=file]').setInputFiles({
    name: 'preview.png',
    mimeType: 'image/png',
    buffer: readFileSync('docs/screenshots/default-login-375-light.png'),
  })
  await page.locator('.art canvas').waitFor()
  await btn('새 초안 저장').click()
  await page.getByText('새 초안을 저장했습니다.').waitFor()
  await btn('파일').click()
  const archive = await page.getByText('theme.tar 내보내기').evaluate(async (a) => {
    const response = await fetch(a.href)
    return Array.from(new Uint8Array(await response.arrayBuffer()))
  })
  await page.locator('input[type=file]').setInputFiles({
    name: 'theme.tar',
    mimeType: 'application/x-tar',
    buffer: Buffer.from(archive),
  })
  await page.getByText('테마를 초안으로 가져왔습니다.').waitFor()
  const db = new DatabaseSync(dir + '/data/tkid.db')
  db.exec('UPDATE sessions SET auth_time=auth_time-301')
  db.close()
  await btn('게시').click()
  await btn('다시 인증').click()
  await page.getByText('게시 테마를 변경했습니다.').waitFor()
  assert.deepEqual(errors, [])
  console.log('editor OK')
  await record({ page, cdp, themes, cli, issuer, errors })
}

// Encode the actual CDP frames on a separate blank page, after measuring.
// This keeps the recording setup local and works without a Playwright ffmpeg binary.
async function encode(page, frames, name) {
  const encoder = await page.context().browser().newPage()
  const base64 = await encoder.evaluate(async (frames) => {
    const canvas = document.createElement('canvas')
    canvas.width = 375
    canvas.height = 812
    const ctx = canvas.getContext('2d')
    const recorder = new MediaRecorder(canvas.captureStream(30), {
      mimeType: 'video/webm;codecs=vp8',
      videoBitsPerSecond: 2500000,
    })
    const chunks = []
    recorder.ondataavailable = (e) => chunks.push(e.data)
    const done = new Promise((resolve) => (recorder.onstop = resolve))
    let start
    for (const [index, { data, metadata }] of frames.entries()) {
      const frame = new Image()
      frame.src = 'data:image/jpeg;base64,' + data
      await frame.decode()
      if (!index) start = performance.now()
      const ahead =
        start + 1000 * (metadata.timestamp - frames[0].metadata.timestamp) - performance.now()
      if (ahead > 0) await new Promise((r) => setTimeout(r, ahead))
      if (!index) recorder.start()
      ctx.drawImage(frame, 0, 0)
    }
    await new Promise((r) => setTimeout(r, 250))
    ctx.drawImage(canvas, 0, 0)
    recorder.stop()
    await done
    const blob = new Blob(chunks, { type: 'video/webm' })
    const video = document.createElement('video')
    video.src = URL.createObjectURL(blob)
    await new Promise((resolve, reject) => {
      video.onloadeddata = resolve
      video.onerror = reject
    })
    if (video.videoWidth !== 375 || video.videoHeight !== 812) throw Error('unexpected video size')
    const reader = new FileReader()
    const result = new Promise(
      (resolve) => (reader.onload = () => resolve(reader.result.split(',')[1])),
    )
    reader.readAsDataURL(blob)
    return result
  }, frames)
  writeFileSync(out + '/' + name + '.webm', Buffer.from(base64, 'base64'))
  await encoder.close()
}
async function record({ page, cdp, themes, cli, issuer, errors }) {
  await page.setViewportSize(mobile)
  await page.addInitScript(() => {
    const observer = new MutationObserver(() => {
      if (document.querySelector('.primary')) {
        window.loginReady = Date.now() / 1000
        observer.disconnect()
      }
    })
    observer.observe(document, { childList: true, subtree: true })
    if (window.PublicKeyCredential)
      PublicKeyCredential.isConditionalMediationAvailable = async () => false
  })
  const browser = await page.context().browser().newBrowserCDPSession()
  const cpu = async () =>
    (await browser.send('SystemInfo.getProcessInfo')).processInfo
      .filter((p) => p.type === 'renderer')
      .reduce((sum, p) => sum + p.cpuTime, 0)
  await cdp.send('Performance.enable')
  const metrics = async () =>
    Object.fromEntries(
      (await cdp.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]),
    )
  for (const name of ['valley', 'noir', 'prism']) {
    cli('theme', 'publish', themes[name])
    await page.context().clearCookies()
    await page.goto('about:blank')
    await page.emulateMedia({ colorScheme: name === 'valley' ? 'light' : 'dark' })
    const frames = []
    const capture = (f) => {
      cdp.send('Page.screencastFrameAck', { sessionId: f.sessionId })
      frames.push(f)
    }
    cdp.on('Page.screencastFrame', capture)
    await cdp.send('Page.startScreencast', {
      format: 'jpeg',
      quality: 94,
      maxWidth: 375,
      maxHeight: 812,
    })
    await page.goto(issuer + '/')
    await page.waitForSelector('.primary', { state: 'attached' })
    // Keep the first painted login frame, dropping the unthemed startup placeholder.
    const first = await page.evaluate(() => window.loginReady)
    await page.waitForTimeout(1100)
    await page.locator('.primary').click()
    await page.getByText('패스키 확인 중…').waitFor()
    await page.mouse.move(3, 3)
    await page.getByText('로그인 완료').waitFor()
    await page.waitForTimeout(1300)
    await cdp.send('Page.stopScreencast')
    cdp.off('Page.screencastFrame', capture)
    assert.deepEqual(errors, [])
    console.log(name, frames.length, 'frames')
    if (name === 'prism') {
      await page.context().clearCookies()
      await page.reload()
      await page.locator('.primary').waitFor()
      await page.waitForTimeout(800)
      const cpuBefore = await cpu()
      const start = await metrics()
      const stats = await page.evaluate(
        () =>
          new Promise((resolve) => {
            let frames = 0,
              slow = 0,
              prev = performance.now(),
              start = prev
            function sample(t) {
              if (t - prev > 50) slow++
              prev = t
              frames++
              if (t - start < 5000) requestAnimationFrame(sample)
              else resolve({ fps: (frames * 1000) / (t - start), slow })
            }
            requestAnimationFrame(sample)
          }),
      )
      const end = await metrics()
      console.log(
        'Prism',
        stats,
        'renderer CPU % of one core',
        (100 * ((await cpu()) - cpuBefore)) / (end.Timestamp - start.Timestamp),
        'renderer main thread busy %',
        (100 * (end.TaskDuration - start.TaskDuration)) / (end.Timestamp - start.Timestamp),
      )
    }
    await encode(
      page,
      frames.filter((f) => f.metadata.timestamp >= first).filter((_, i) => i % 2 === 0),
      name,
    )
  }
}
