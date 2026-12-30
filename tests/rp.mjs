// Run with node tests/rp.mjs [path to tkid]. All state stays in a disposable project subdirectory.
import assert from 'node:assert/strict'
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { createPublicKey, verify } from 'node:crypto'
import { mkdtempSync, mkdirSync, rmSync, writeFileSync, readFileSync, readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { createServer } from 'node:net'
import { once } from 'node:events'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'
import { Authenticator } from './authenticator.mjs'

const group = process.argv[3]
const run = (...names) => !group || names.includes(group)
const binary = resolve(process.argv[2] || 'target/debug/tkid')
// The PKCE policy test disables the RP. Give it a separate database in the
// standalone run, just as tests/http.rs does for the individual groups.
if (!group) execFileSync(process.execPath, [process.argv[1], binary, 'pkce'], { stdio: 'inherit' })
const dir = mkdtempSync(resolve('target/rp-'))
const issuer = process.env.TKID_TEST_ISSUER || 'https://op.example.test'
const addr = createServer().listen(0, '127.0.0.1')
await once(addr, 'listening')
const listen = '127.0.0.1:' + addr.address().port
addr.close()
const env = {
  TKID_ROOT_KEY_FILE: dir + '/fixture',
  TKID_ISSUER: issuer,
  TKID_DATA_DIR: dir + '/data',
  TKID_LISTEN: listen,
}
writeFileSync(env.TKID_ROOT_KEY_FILE, Buffer.alloc(32, 42), { mode: 0o400 })
writeFileSync(dir + '/config.toml', 'issuer="https://overridden.example.test"')
function cli(args, ok = true) {
  const r = spawnSync(binary, args, { cwd: dir, env, encoding: 'utf8' })
  assert.equal(r.status === 0, ok, args.slice(0, 2).join(' ') + ' unexpected status ' + r.status)
  return r.stdout.trim()
}
let server,
  db,
  clientSecret,
  token,
  csrf,
  logs = '',
  cookies = {},
  proxy = {}
async function stop() {
  if (server?.exitCode === null && server.signalCode === null) {
    server.kill()
    await once(server, 'exit')
  }
}
async function start(proxies = '', extra = {}) {
  await stop()
  server = spawn(binary, ['serve'], {
    cwd: dir,
    env: { ...env, TKID_TRUSTED_PROXIES: proxies, ...extra },
  })
  server.stdout.on('data', (d) => (logs += d))
  server.stderr.on('data', (d) => (logs += d))
  for (let i = 0; i < 100; i++) {
    try {
      await http('/jwks')
      return
    } catch {
      await sleep(40)
    }
  }
  throw Error('server startup failed')
}
async function http(path, opts = {}) {
  const r = await fetch('http://' + listen + path, {
    redirect: 'manual',
    ...opts,
    headers: { cookie: Object.values(cookies).join('; '), ...proxy, ...opts.headers },
  })
  for (const h of r.headers.getSetCookie()) {
    assert.ok(
      h.includes('Secure; HttpOnly; SameSite=Lax') &&
        h.includes('Path=/') &&
        !h.includes('Domain='),
    )
    cookies[h.split('=')[0]] = h.split(';')[0]
  }
  if (path != '/jwks') assert.equal(r.headers.get('cache-control'), 'no-store')
  const text = await r.text()
  return {
    status: r.status,
    headers: r.headers,
    loc: r.headers.get('location'),
    data: r.headers.get('content-type')?.includes('application/json') ? JSON.parse(text) : text,
  }
}
async function session() {
  const r = await http('/api/v1/session')
  assert.equal(r.status, 200)
  assert.equal(r.data.issuer, issuer)
  csrf = r.data.csrf
  return r.data
}
async function api(path, body, expected = 200, headers = {}, method = 'POST') {
  const r = await http(
    '/api/v1/' + path,
    body === undefined
      ? {}
      : {
          method,
          headers: {
            origin: issuer,
            'x-csrf-token': csrf,
            'content-type': 'application/json',
            ...headers,
          },
          body: JSON.stringify(body),
        },
  )
  assert.equal(r.status, expected, path + ' status ' + r.status)
  return r
}
const device = new Authenticator(issuer)
const login = 'login/passkey/',
  reg = 'passkeys/register/',
  redeem = 'enrollments/redeem'
async function authenticate(options = {}, config = {}, expected = 200, auth = device) {
  const r = await api(login + 'options', options)
  const list = r.data.publicKey.allowCredentials ?? []
  assert.equal(list.length, options.login ? 8 : 0)
  const payload = auth.respond(r.data, config)
  await api(login + 'finish', payload, expected)
  if (expected === 200) await session()
  return payload
}
const uri = 'https://rp.example.test/callback?fixed=1',
  local = 'http://localhost:3030/cb'
// RFC 7636 Appendix B
const verifier = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk'
const params = {
  client_id: 'rp',
  response_type: 'code',
  scope: 'openid email profile',
  redirect_uri: uri,
  nonce: 'nonce-시험',
  state: 'a +/%',
  code_challenge_method: 'S256',
  code_challenge: 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
}
function authorize(extra = {}, post = false) {
  const body = new URLSearchParams({ ...params, ...extra })
  for (const [k, v] of Object.entries(extra)) if (v === null) body.delete(k)
  return post ? http('/authorize', { method: 'POST', body }) : http('/authorize?' + body)
}
function callback(r, error) {
  assert.equal(r.status, 303)
  assert.ok(r.loc.startsWith(uri + '&'))
  const p = new URL(r.loc).searchParams
  assert.equal(p.get('state'), params.state)
  assert.equal(p.get('error'), error ?? null)
  if (!error) assert.ok(p.has('code'))
  return p.get('code')
}
async function flow(r, stage) {
  assert.equal(r.status, 303)
  assert.ok(r.loc.startsWith('/flow/'))
  const id = r.loc.split('/')[2]
  const view = (await api('flows/' + id)).data
  assert.equal(view.stage, stage)
  assert.equal(view.app, '시험 앱')
  return id
}
async function consent(id, allow) {
  await api('flows/' + id + '/consent', { allow })
  return http('/continue/' + id)
}
function exchange(code, extra = {}, secret = clientSecret, method = 'basic') {
  const p = {
    code,
    redirect_uri: uri,
    grant_type: 'authorization_code',
    code_verifier: verifier,
    ...extra,
  }
  const headers = {}
  if (method === 'basic')
    headers.authorization = 'Basic ' + Buffer.from('rp:' + secret).toString('base64')
  else Object.assign(p, { client_id: 'rp', client_secret: secret })
  const body = new URLSearchParams(p)
  for (const [k, v] of Object.entries(p)) if (v === null) body.delete(k)
  return http('/token', { method: 'POST', headers, body })
}
function info(t, method = 'GET') {
  return http('/userinfo', { method, headers: { authorization: 'Bearer ' + t } })
}
async function verifyJwt(tokens) {
  assert.equal(tokens.expires_in, 600)
  const [h, p, s] = tokens.id_token.split('.')
  const parse = (x) => JSON.parse(Buffer.from(x, 'base64url'))
  assert.equal(parse(h).alg, 'RS256')
  const jwk = (await http('/jwks')).data.keys.find((k) => k.kid === parse(h).kid)
  assert.ok(jwk && !jwk.d && jwk.use === 'sig')
  const pub = createPublicKey({ key: jwk, format: 'jwk' })
  assert.ok(verify('RSA-SHA256', Buffer.from(h + '.' + p), pub, Buffer.from(s, 'base64url')))
  const v = parse(p)
  assert.equal(v.iss, issuer)
  assert.equal(v.aud, 'rp')
  assert.equal(v.nonce, params.nonce)
  assert.equal(v.exp, v.iat + 300)
  assert.ok(v.exp > Date.now() / 1000)
  assert.equal(
    v.auth_time,
    db.prepare('select max(auth_time) t from sessions where user_id is not null').get().t,
  )
  assert.equal(v.email_verified, true)
  for (const m of ['GET', 'POST']) {
    const r = await info(tokens.access_token, m)
    assert.equal(r.status, 200)
    assert.equal(r.data.sub, v.sub)
    assert.equal(r.data.email, v.email)
  }
  if (process.env.RP_TEST_PIPE === '1' && !process.stdout.isTTY) {
    const sample = { n: jwk.n, e: jwk.e, jwt: tokens.id_token, auth_time: v.auth_time }
    process.stdout.write(JSON.stringify(sample) + '\n')
  }
  return parse(h).kid
}
try {
  token = cli(['init', 'admin', 'admin@example.test'])
  db = new DatabaseSync(dir + '/data/tkid.db')
  clientSecret = cli([
    'client',
    'add',
    'rp',
    '--name',
    '시험 앱',
    '--redirect',
    uri,
    '--redirect',
    local,
    '--scope',
    params.scope,
  ])
  cli(['client', 'rotate-secret', 'rp'], false)
  if (run('redirect')) {
    for (const bad of [
      'http://127.0.0.1/cb',
      'http://localhost.example/cb',
      'https://user@rp.example/cb',
      'https://*.example/cb',
      'https://rp.example/cb#frag',
    ])
      cli(['client', 'add', 'invalid', '--name', 'test', '--redirect', bad], false)
  }
  cli(['client', 'set', 'rp', '--skip-consent', 'true'], false)
  await start()
  if (run('themes')) {
    // AI 용 테마 안내서는 로그인 없이 공개
    const guide = await http('/docs/theme.md')
    assert.equal(guide.status, 200)
    assert.ok(guide.headers.get('content-type').startsWith('text/markdown'))
    assert.ok(guide.data.includes('schema_version = 2'))
    const llms = await http('/llms.txt')
    assert.equal(llms.status, 200)
    assert.ok(llms.data.includes('/docs/theme.md'))
    assert.ok(llms.data.includes('/docs/image.md'))
    assert.ok(guide.data.includes('/docs/image.md'))
    const images = await http('/docs/image.md')
    assert.equal(images.status, 200)
    assert.match(images.headers.get('content-type'), /^text\/markdown\b/)
    assert.ok(images.data.includes('/docs/theme.md'))
    const paths = new Set(images.data.match(/\/docs\/img\/[a-z0-9-]+\.png/g))
    assert.equal(paths.size, 9)
    let bytes = 0
    for (const path of paths) {
      const png = await fetch('http://' + listen + path, { redirect: 'manual' })
      assert.equal(png.status, 200, path)
      assert.equal(png.headers.get('content-type'), 'image/png')
      const body = Buffer.from(await png.arrayBuffer())
      assert.deepEqual(body, readFileSync('.' + path))
      assert.ok(body.length <= 320 * 1024)
      bytes += body.length
    }
    assert.ok(bytes <= 2 * 1024 * 1024)
    for (const name of ['unknown.png', 'nested/center-map.png', '..%2Ftheme.md'])
      assert.equal((await http('/docs/img/' + name)).status, 404)
  }
  await session()
  assert.match((await http('/')).headers.get('content-security-policy'), /frame-ancestors 'none'/)
  await api(redeem, { token }, 403, { origin: 'https://bad.test' })
  await api(redeem, { token }, 403, { 'x-csrf-token': 'wrong' })
  await api(redeem, { token })
  await session()
  const enroll = (await api(reg + 'options', {})).data
  assert.equal(enroll.publicKey.authenticatorSelection.residentKey, 'required')
  await api(reg + 'finish', device.respond(enroll))
  await session()
  cli(['init', 'other', 'a@example.test'], false)
  cli(['user', 'disable', 'admin'], false)
  cli(['user', 'verify-email', 'admin', '--evidence', 'fixture'])
  if (group === 'themes') {
    const preview = '/admin/preview?theme=default&screen=login&mode=light'
    assert.equal((await http(preview)).status, 403)
    const editor = 'admin/themes'
    async function forbidden() {
      assert.equal((await http('/admin/theme')).status, 403)
      for (const suffix of ['', '/default', '/default/export'])
        await api(editor + suffix, undefined, 403)
      await api(editor, { action: 'reset' }, 403)
    }
    await forbidden()
    const current = async () => (await api('theme')).data.id
    assert.equal(await current(), 'default')
    const id = cli(['theme', 'import', resolve('examples/themes/noir')])
    assert.ok(cli(['theme', 'list']).includes(id))
    assert.equal((await http('/themes/' + id + '/style.css')).status, 403)
    cli(['theme', 'publish', id], false)
    await authenticate()
    assert.equal((await http('/admin/theme')).status, 200)
    assert.ok((await api(editor)).data.some((t) => t.active && t.id === 'default'))
    assert.equal(
      (
        await http('/api/v1/' + editor, {
          method: 'POST',
          headers: { origin: issuer, 'content-type': 'application/json' },
          body: '{"action":"reset"}',
        })
      ).status,
      403,
    )
    await api(editor, { action: 'reset' }, 403, { origin: 'https://bad.test' })
    for (const kind of ['image', 'font']) {
      await api(
        editor,
        { action: 'upload', kind, data: Buffer.from('<svg/>').toString('base64') },
        400,
      )
    }
    await api(editor, { action: 'import', data: 'bm9wZQ==' }, 400)
    mkdirSync(dir + '/legacy')
    writeFileSync(dir + '/legacy/theme.toml', "schema_version=1\nname='old'")
    const legacy = cli(['theme', 'import', dir + '/legacy'])
    await api(editor, { action: 'publish', id: legacy })
    assert.equal(await current(), legacy)
    const theme = (await api(editor + '/' + legacy)).data
    assert.equal(theme.motion.success, 'none')
    theme.schema_version = 2
    theme.motion.speed = 201
    await api(editor, { action: 'save', theme, base: legacy }, 400)
    theme.motion.speed = 100
    const draft = (await api(editor, { action: 'save', theme, base: legacy })).data.id
    assert.notEqual(draft, legacy)
    await api(editor, { action: 'publish', id: draft })
    for (const key of [legacy, draft]) await api(editor, { action: 'delete', id: key }, 409)
    db.exec('UPDATE sessions SET auth_time=auth_time-301')
    for (const change of [{ action: 'publish', id }, { action: 'rollback' }, { action: 'reset' }])
      await api(editor, change, 428)
    assert.equal(await current(), draft)
    await authenticate()
    await api(editor, { action: 'rollback' })
    assert.equal(await current(), legacy)
    await api(editor, { action: 'reset' })
    await api(editor, { action: 'delete', id: draft })
    assert.equal(
      db
        .prepare("SELECT COUNT(*) n FROM audit_events WHERE event='theme-delete' AND result='ok'")
        .get().n,
      1,
    )
    for (const screen of ['login', 'enroll', 'consent', 'error', 'account']) {
      assert.equal(
        (await http('/admin/preview?theme=' + id + '&screen=' + screen + '&mode=dark')).status,
        200,
      )
    }
    assert.equal((await http('/themes/' + id + '/style.css')).status, 200)
    cli(['theme', 'publish', id])
    assert.equal(await current(), id)
    cli(['theme', 'rollback'])
    assert.equal(await current(), 'default')
    cli(['theme', 'rollback'])
    assert.equal(await current(), id)
    cli(['theme', 'reset'])
    assert.equal(await current(), 'default')
    cli(['theme', 'publish', id])
    db.exec("UPDATE themes SET manifest='broken'")
    assert.equal(await current(), 'default')
    cli(['theme', 'publish', id], false)
    const grant = cli(['user', 'invite', 'viewer', 'viewer@example.test'])
    await api(redeem, { token: grant })
    await session()
    const viewer = new Authenticator(issuer)
    await api(reg + 'finish', viewer.respond((await api(reg + 'options', {})).data))
    await session()
    await authenticate({}, {}, 200, viewer)
    assert.equal((await http(preview)).status, 403)
    await forbidden()
    await api('theme?theme=default', undefined, 403)
    db.exec("UPDATE instance_state SET theme='default'")
    assert.equal((await http('/themes/' + id + '/style.css')).status, 403)
  }
  if (group === 'backup_restore') {
    await authenticate()
    const code = callback(await consent(await flow(await authorize(), 'consent'), true))
    const jwks = (await http('/jwks')).data
    const theme = cli(['theme', 'import', resolve('examples/themes/valley')])
    cli(['theme', 'publish', theme])
    const archive = cli(['backup', dir + '/backups'])
    cli(['restore', archive], false)
    await stop()
    db.close()
    db = null
    writeFileSync(dir + '/wrong', Buffer.alloc(32, 7))
    env.TKID_ROOT_KEY_FILE = dir + '/wrong'
    cli(['restore', archive], false)
    env.TKID_ROOT_KEY_FILE = dir + '/fixture'
    assert.ok(cli(['user', 'list']).includes('admin'))
    rmSync(env.TKID_DATA_DIR, { recursive: true })
    cli(['restore', archive])
    db = new DatabaseSync(dir + '/data/tkid.db')
    await start()
    assert.deepEqual((await http('/jwks')).data, jwks)
    assert.equal((await api('theme')).data.id, theme)
    assert.equal(
      (await http('/themes/' + theme + '/image')).headers.get('content-type'),
      'image/png',
    )
    assert.equal((await session()).login, null)
    assert.equal((await exchange(code)).data.error, 'invalid_grant')
    await authenticate()
    const result = await exchange(callback(await authorize()))
    assert.equal(result.status, 200)
    await verifyJwt(result.data)
    await stop()
    db.close()
    db = null
    writeFileSync(env.TKID_DATA_DIR + '/sentinel', 'previous')
    cli(['restore', archive])
    const oldDirs = readdirSync(dir).filter((s) => s.startsWith('tkid-before-restore-'))
    assert.equal(oldDirs.length, 2)
    assert.ok(
      oldDirs.some(
        (d) =>
          readdirSync(dir + '/' + d).includes('sentinel') &&
          readFileSync(dir + '/' + d + '/sentinel', 'utf8') === 'previous',
      ),
    )
    assert.ok(!readdirSync(env.TKID_DATA_DIR).includes('sentinel'))
    writeFileSync(archive + '.sha256', 'invalid')
    cli(['restore', archive], false)
  }
  if (group === 'logout') {
    await authenticate()
    const code = callback(await consent(await flow(await authorize(), 'consent'), true))
    const access = (await exchange(code)).data.access_token
    const old = { ...cookies }
    const headers = { origin: issuer, 'content-type': 'application/json' }
    assert.equal((await http('/logout', { method: 'POST', headers })).status, 403)
    assert.equal((await session()).login, 'admin')
    const out = await http('/logout', {
      method: 'POST',
      headers: { ...headers, 'x-csrf-token': csrf },
    })
    assert.equal(out.status, 200)
    assert.equal(out.headers.getSetCookie().filter((h) => h.includes('Max-Age=0')).length, 2)
    assert.equal(db.prepare('SELECT count(*) n FROM sessions WHERE user_id IS NOT NULL').get().n, 0)
    assert.equal((await info(access)).status, 401)
    cookies = old
    assert.equal((await session()).login, null)
  }
  if (group === 'account_view') {
    await authenticate()
    const code = callback(await consent(await flow(await authorize(), 'consent'), true))
    const access = (await exchange(code)).data.access_token
    assert.equal((await info(access)).status, 200)
    const view = (await api('passkeys')).data
    assert.equal(view.user.login, 'admin')
    assert.equal(view.user.admin, true)
    assert.equal(view.user.verified, true)
    assert.match(view.user.email, /@/)
    assert.deepEqual(
      view.apps.map((a) => [a.id, a.name]),
      [['rp', '시험 앱']],
    )
    assert.ok(view.activity.some((e) => e.event === 'consent' && e.ok && e.app === '시험 앱'))
    assert.ok(view.activity.some((e) => e.event === 'login' && e.ok))
    for (const e of view.activity)
      assert.equal(Object.keys(e).sort().join(), 'agent,app,at,detail,event,ip,ok')
    const signed = view.activity.find((e) => e.event === 'login')
    assert.equal(signed.ip, '127.0.0.1')
    assert.equal(signed.detail, view.items[0].name)
    assert.equal(signed.agent, null) // 시험 클라이언트는 브라우저가 아니다
    await api('consents/rp', {}, 403, { 'x-csrf-token': 'wrong' }, 'DELETE')
    await api('consents/unknown', {}, 400, {}, 'DELETE')
    assert.equal((await info(access)).status, 200)
    await api('consents/rp', {}, 200, {}, 'DELETE')
    await api('consents/rp', {}, 400, {}, 'DELETE')
    assert.equal((await info(access)).status, 401)
    const after = (await api('passkeys')).data
    assert.equal(after.apps.length, 0)
    assert.equal(after.activity[0].event, 'consent-revoke')
    await flow(await authorize(), 'consent')
  }
  if (group === 'password') {
    const good = 'correct horse battery staple',
      byPassword = { login: 'admin', password: good }
    // 기본은 꺼짐: 설정도 로그인도 막힌다.
    await authenticate()
    assert.equal((await session()).password, false)
    assert.deepEqual((await api('passkeys')).data.password, {
      enabled: false,
      set: false,
      changed: null,
      current: false,
    })
    await api('password', { password: good }, 400, {}, 'PUT')
    await api('login/password', byPassword, 400)
    await start('', { TKID_PASSWORD_LOGIN: 'true' })
    await authenticate()
    assert.equal((await session()).password, true)
    await api('password', { password: 'too short' }, 400, {}, 'PUT')
    await api('password', {}, 400, {}, 'DELETE')
    await api('password', { password: good }, 200, {}, 'PUT')
    const stored = db.prepare('SELECT hash FROM passwords').get().hash
    assert.match(stored, /^\$argon2id\$v=19\$m=65536,t=3,p=4\$/)
    assert.ok(!stored.includes(good))
    const mine = cookies
    // 다른 브라우저에서 비밀번호로 로그인한다.
    cookies = {}
    await session()
    await api('login/password', { login: 'admin', password: good + '!' }, 400)
    await api('login/password', byPassword, 429)
    await sleep(2100)
    await api('login/password', { login: 'nobody', password: good }, 400)
    await sleep(2100)
    await api('login/password', byPassword)
    assert.equal((await session()).login, 'admin')
    const view = (await api('passkeys')).data
    assert.equal(view.recent, false)
    assert.equal(view.password.set, true)
    assert.deepEqual(
      view.activity.slice(0, 2).map((e) => [e.event, e.ok, e.detail]),
      [
        ['login', true, '비밀번호'],
        ['login', false, '비밀번호'],
      ],
    )
    // 약한 세션: 앱 로그인은 되지만 키·비밀번호·관리 화면은 안 된다.
    await api(reg + 'options', {}, 400)
    await api('password', { password: good + ' 2' }, 400, {}, 'PUT')
    await api('password', {}, 400, {}, 'DELETE')
    assert.equal((await http('/admin/theme')).status, 403)
    const code = callback(await consent(await flow(await authorize(), 'consent'), true))
    assert.equal((await exchange(code)).status, 200)
    // 계정 잠금: 연속 5번 틀린 뒤에는 맞는 비밀번호도 기다려야 한다.
    const weak = cookies
    cookies = {}
    await session()
    db.prepare('UPDATE passwords SET failures=5,failed=unixepoch()').run()
    const locked = await api('login/password', byPassword, 429)
    assert.ok(Number(locked.headers.get('retry-after')) > 50)
    db.prepare('UPDATE passwords SET failures=0,failed=NULL').run()
    // 패스키로 다시 인증해 비밀번호를 바꾸면 비밀번호 세션이 끊긴다.
    cookies = mine
    await session()
    await sleep(1100)
    await authenticate()
    await api('password', { password: good + ' 2' }, 200, {}, 'PUT')
    cookies = weak
    assert.equal((await session()).login, null)
    cookies = mine
    await session()
    await api('password', {}, 200, {}, 'DELETE')
    assert.equal(db.prepare('SELECT count(*) n FROM passwords').get().n, 0)
    const events = (await api('passkeys')).data.activity.map((e) => e.event)
    assert.deepEqual(events.slice(0, 2), ['password-remove', 'password-set'])
    cookies = {}
    await session()
    await api('login/password', { login: 'admin', password: good + ' 2' }, 400)
    // 초대받은 사람이 패스키 없이 비밀번호만으로 등록한다.
    await sleep(1100)
    const invited = cli(['user', 'invite', 'guest', 'guest@example.test'])
    // 초대는 7일, 관리자 재등록은 10분. 토큰을 넣은 뒤의 등록 세션은 한 시간이다.
    const left = (sql) => db.prepare(sql).get().n - Math.floor(Date.now() / 1000)
    const week = left("SELECT expires n FROM enrollments WHERE login='guest'")
    assert.ok(week > 604700 && week <= 604800)
    await api(redeem, { token: invited })
    await session()
    const hour = left("SELECT expires n FROM sessions WHERE method='enroll' AND revoked IS NULL")
    assert.ok(hour > 3500 && hour <= 3600)
    await api('enrollments/password', { password: 'too short' }, 400)
    await api('enrollments/password', { password: good })
    assert.equal((await session()).login, null)
    await api('enrollments/password', { password: good }, 400)
    await api('login/password', { login: 'guest', password: good })
    await session()
    let guest = (await api('passkeys')).data
    assert.equal(guest.items.length, 0)
    assert.equal(guest.recent, true)
    assert.equal(guest.password.current, true)
    // 패스키가 없으니 지금 비밀번호를 대고 바꾼다. 지금 세션은 남는다. 지울 수는 없다.
    await api('password', { password: good + ' 3' }, 400, {}, 'PUT')
    await api('password', { password: good + ' 3', current: good + '!' }, 400, {}, 'PUT')
    await api('password', { password: good + ' 3', current: good }, 200, {}, 'PUT')
    assert.equal((await session()).login, 'guest')
    await api('password', {}, 400, {}, 'DELETE')
    // 방금 로그인한 비밀번호 세션에서 첫 패스키를 추가한다. 그 뒤로는 다시 약한 세션이다.
    const first = new Authenticator(issuer)
    await api(reg + 'finish', first.respond((await api(reg + 'options', {})).data))
    guest = (await api('passkeys')).data
    assert.equal(guest.items.length, 1)
    assert.equal(guest.recent, false)
    assert.equal(guest.password.current, false)
    await api(reg + 'options', {}, 400)
    await api('password', { password: good, current: good + ' 3' }, 400, {}, 'PUT')
    // 관리자 재등록 토큰으로는 비밀번호를 정할 수 없다.
    await api(redeem, { token: cli(['user', 'enroll', 'admin']) })
    await session()
    const short = left("SELECT max(expires) n FROM enrollments WHERE login='admin'")
    assert.ok(short > 500 && short <= 600)
    await api('enrollments/password', { password: good }, 400)
  }
  if (group === 'account_keys') {
    const second = new Authenticator(issuer)
    await api(reg + 'options', {}, 400)
    await authenticate()
    const options = (await api(reg + 'options', {})).data
    assert.equal(options.publicKey.excludeCredentials[0].id, device.raw.toString('base64url'))
    db.exec('UPDATE sessions SET auth_time=auth_time-301')
    await api(reg + 'options', {}, 400)
    await api(reg + 'finish', second.respond(options), 400)
    await start()
    await authenticate({ login: 'admin' })
    await api(reg + 'finish', second.respond((await api(reg + 'options', {})).data))
    assert.equal((await api('passkeys')).data.items.length, 2)
    await api(reg + 'finish', second.respond((await api(reg + 'options', {})).data), 400)
    await start()
    await authenticate({}, {}, 200, second)
    const keyPath = 'passkeys/' + second.raw.toString('base64url')
    await api(keyPath, { name: 'Phone' }, 200, {}, 'PATCH')
    assert.ok(cli(['user', 'passkeys', 'admin']).includes('Phone'))
    const saved = { ...cookies }
    cookies = {}
    await session()
    await api(redeem, { token: cli(['user', 'invite', 'other', 'other@example.test']) })
    await session()
    const guest = new Authenticator(issuer)
    await api(reg + 'finish', guest.respond((await api(reg + 'options', {})).data))
    await session()
    await authenticate({}, {}, 200, guest)
    await api(keyPath, { name: 'other' }, 400, {}, 'PATCH')
    await api(keyPath, {}, 400, {}, 'DELETE')
    cookies = saved
    await session()
    db.exec('UPDATE sessions SET auth_time=auth_time-301')
    await api(keyPath, {}, 400, {}, 'DELETE')
    await authenticate()
    await api(keyPath, {}, 200, {}, 'DELETE')
    await api('passkeys/' + device.raw.toString('base64url'), {}, 400, {}, 'DELETE')
    await authenticate({}, {}, 400, second)
  }
  if (group === 'user_enroll') {
    const cancelled = cli(['user', 'enroll', 'admin'])
    await api(redeem, { token: cancelled })
    await session()
    const pending = (await api(reg + 'options', {})).data
    cli(['user', 'enroll', 'admin'])
    await api(reg + 'finish', new Authenticator(issuer).respond(pending), 400)
    await start()
    for (const replace of [false, true]) {
      const newDevice = new Authenticator(issuer)
      const grant = cli(['user', 'enroll', 'admin', ...(replace ? ['--revoke-others'] : [])])
      await api(redeem, { token: grant })
      await session()
      await api('passkeys', undefined, 400)
      assert.equal(JSON.parse(cli(['user', 'passkeys', 'admin'])).length, replace ? 2 : 1)
      await api(reg + 'finish', newDevice.respond((await api(reg + 'options', {})).data))
      await session()
      await authenticate({}, {}, 200, newDevice)
      assert.equal((await api('passkeys')).data.items.length, replace ? 1 : 2)
      await api(redeem, { token: grant }, 400)
      await start()
      await authenticate({}, {}, replace ? 400 : 200)
    }
  }
  if (
    run(
      'oidc_flow',
      'redirect',
      'pkce',
      'code_reuse',
      'client_auth',
      'claims',
      'prompt',
      'session_csrf',
    )
  ) {
    const doc = (await http('/.well-known/openid-configuration')).data
    assert.equal(doc.issuer, issuer)
    assert.deepEqual(doc.code_challenge_methods_supported, ['S256'])
    callback(await authorize({ prompt: 'none' }), 'login_required')
    if (run('claims')) {
      // claims 파라미터는 지원하지 않지만 거절하지 않는다(invalid_request 가 아니라 정상 흐름)
      const claims = JSON.stringify({ userinfo: { name: { essential: true } } })
      callback(await authorize({ prompt: 'none', claims }), 'login_required')
    }
    if (run('redirect')) {
      for (const redirect_uri of [
        uri.replace('test', 'test.invalid'),
        uri.replace('/callback', ':443/callback'),
        uri + '2',
        encodeURIComponent(uri),
        local.replace('3030', '3031'),
      ]) {
        const r = await authorize({ redirect_uri })
        assert.equal(r.status, 400)
        assert.equal(r.loc, null)
        assert.ok(r.data.includes('<main data-error="redirect_uri">'))
      }
      const broken = await http('/authorize?' + new URLSearchParams(params), {
        method: 'POST',
        headers: { 'content-type': 'application/x-www-form-urlencoded' },
        body: 'x=1',
      })
      assert.equal(broken.status, 400)
      assert.ok(broken.data.includes('<main data-error="request">'))
      assert.ok(
        (await authorize({ redirect_uri: local, prompt: 'none' })).loc.startsWith(local + '?'),
      )
    }
    if (run('pkce')) {
      for (const extra of [
        { prompt: 'none login' },
        { max_age: '-1' },
        { code_challenge: null },
        { code_challenge_method: null },
        { code_challenge_method: 'plain' },
        { code_challenge: 'wrong' },
      ])
        callback(await authorize(extra), 'invalid_request')
    }
    callback(await authorize({ scope: 'openid offline_access' }), 'invalid_scope')
    const duplicate = await http('/authorize?' + new URLSearchParams(params) + '&client_id=rp')
    assert.equal(duplicate.status, 400)
    assert.equal(duplicate.loc, null)
    const fid = await flow(await authorize({}, true), 'login')
    await authenticate({ flow: fid }, { count: 1 })
    const need = await flow(await http('/continue/' + fid), 'consent')
    callback(await authorize({ prompt: 'none' }), 'consent_required')
    callback(await consent(need, false), 'access_denied')
    if (run('claims')) {
      const small = callback(
        await consent(
          await flow(await authorize({ scope: 'openid', nonce: null }), 'consent'),
          true,
        ),
      )
      const minimal = (await exchange(small)).data
      const payload = JSON.parse(Buffer.from(minimal.id_token.split('.')[1], 'base64url'))
      for (const k of ['nonce', 'email', 'name', 'preferred_username']) assert.ok(!(k in payload))
      assert.deepEqual(Object.keys((await info(minimal.access_token)).data), ['sub'])
      callback(await authorize({ prompt: 'none' }), 'consent_required')
    }
    const code = callback(await consent(await flow(await authorize(), 'consent'), true))
    if (run('pkce')) {
      for (const extra of [
        { code_verifier: 'b'.repeat(43) },
        { code_verifier: null },
        { redirect_uri: local },
      ]) {
        assert.equal((await exchange(code, extra)).data.error, 'invalid_grant')
      }
    }
    if (run('client_auth')) {
      assert.equal(
        (await exchange(code, { client_secret: clientSecret })).data.error,
        'invalid_client',
      )
      assert.equal((await exchange(code, {}, clientSecret, 'post')).data.error, 'invalid_client')
    }
    const issued = await exchange(code)
    assert.equal(issued.status, 200)
    const kid = run('oidc_flow') && (await verifyJwt(issued.data))
    if (run('code_reuse')) {
      assert.equal((await exchange(code)).data.error, 'invalid_grant')
      assert.equal((await info(issued.data.access_token)).status, 401)
      const expired = callback(await authorize())
      db.exec('UPDATE authorization_codes SET expires=0 WHERE exchanged IS NULL')
      assert.equal((await exchange(expired)).data.error, 'invalid_grant')
      const concurrent = callback(await authorize({ prompt: 'none' }))
      const results = await Promise.all([exchange(concurrent), exchange(concurrent)])
      assert.deepEqual(results.map((x) => x.status).sort(), [200, 400])
      assert.equal(
        (await info(results.find((r) => r.status === 200).data.access_token)).status,
        401,
      )
      assert.equal(
        db.prepare("SELECT count(*) n FROM audit_events WHERE event='code-reuse'").get().n,
        2,
      )
    }
    if (group === 'pkce') {
      // 관리자가 PKCE 생략을 허용한 RP: 아예 안 보낸 요청만 통과, 일부라도 보내면 끝까지 검사
      const bare = { code_challenge: null, code_challenge_method: null }
      callback(await authorize(bare), 'invalid_request')
      cli(['client', 'set', 'rp', '--pkce-optional', 'true'])
      assert.ok(cli(['client', 'list']).includes('pkce_optional=true'))
      const noPkce = callback(await consent(await flow(await authorize(bare), 'consent'), true))
      assert.equal((await exchange(noPkce)).data.error, 'invalid_grant')
      const plainCode = callback(await authorize({ ...bare, prompt: 'none' }))
      const plainToken = await exchange(plainCode, { code_verifier: null })
      assert.equal(plainToken.status, 200)
      assert.equal((await info(plainToken.data.access_token)).status, 200)
      callback(await authorize({ code_challenge_method: 'plain' }), 'invalid_request')
      callback(await authorize({ code_challenge: null }), 'invalid_request')
      callback(await authorize({ code_challenge_method: null }), 'invalid_request')
      const strict = callback(await authorize({ prompt: 'none' }))
      assert.equal((await exchange(strict, { code_verifier: null })).data.error, 'invalid_grant')
      cli(['client', 'set', 'rp', '--pkce-optional', 'false'])
      callback(await authorize(bare), 'invalid_request')
      cli(['client', 'set', 'rp', '--auth', 'none'], false)
      // 앱 끄기: 이미 받은 토큰·새 로그인·코드 교환 모두 막힌다
      const before = await exchange(
        callback(await consent(await flow(await authorize(), 'consent'), true)),
      )
      assert.equal(before.status, 200)
      const pending = callback(await authorize({ prompt: 'none' }))
      cli(['client', 'disable', 'rp'])
      assert.ok(cli(['client', 'list']).includes('active=false'))
      cli(['client', 'disable', 'rp'], false)
      assert.equal((await info(before.data.access_token)).status, 401)
      assert.equal((await exchange(pending)).data.error, 'invalid_client')
      const gone = await authorize()
      assert.equal(gone.status, 400)
      assert.ok(gone.data.includes('<main data-error="redirect_uri">'))
    }
    if (run('prompt')) {
      await flow(await authorize({ max_age: 0 }), 'login')
      await flow(await authorize({ prompt: 'login select_account consent' }), 'login')
      callback(await authorize({ prompt: 'none', max_age: 0 }), 'login_required')
      callback(await authorize({ prompt: 'none', id_token_hint: issued.data.id_token }))
      callback(await authorize({ id_token_hint: issued.data.id_token + 'x' }), 'invalid_request')
    }
    if (run('client_auth', 'session_csrf', 'oidc_flow', 'prompt')) {
      cli([
        'client',
        'set',
        'rp',
        '--first-party',
        'true',
        '--skip-consent',
        'true',
        '--auth',
        'client_secret_post',
      ])
      const postCode = callback(await authorize({ prompt: 'none' }))
      assert.equal((await exchange(postCode)).data.error, 'invalid_client')
      if (run('oidc_flow')) {
        const next = cli(['key', 'rotate'])
        assert.equal((await http('/jwks')).data.keys.length, 2)
        cli(['key', 'rotate', '--activate', next])
        cli(['key', 'rotate', '--remove', kid], false)
        assert.equal(
          await verifyJwt((await exchange(postCode, {}, clientSecret, 'post')).data),
          next,
        )
      }
      await flow(await authorize({ prompt: 'consent' }), 'consent')
      if (run('session_csrf')) {
        const oldCookies = { ...cookies }
        const previousToken = (
          await exchange(callback(await authorize()), {}, clientSecret, 'post')
        ).data
        await authenticate({ login: 'admin' }, { count: 2, handle: null })
        assert.ok(cookies['__Host-tkid'] !== oldCookies['__Host-tkid'])
        assert.equal((await info(previousToken.access_token)).status, 401)
        const adminCookies = { ...cookies }
        cookies = oldCookies
        assert.equal((await session()).login, null)
        cookies = adminCookies
        await session()
        const privateFlow = await flow(await authorize({ prompt: 'consent' }), 'consent')
        const invitation = cli(['user', 'invite', 'guest', 'guest@example.test'])
        cookies = {}
        await session()
        await api('flows/' + privateFlow, undefined, 400)
        await api(redeem, { token: invitation })
        await session()
        const guest = new Authenticator(issuer)
        await api(reg + 'finish', guest.respond((await api(reg + 'options', {})).data))
        await session()
        await authenticate({}, {}, 200, guest)
        callback(
          await authorize({ prompt: 'none', id_token_hint: issued.data.id_token }),
          'interaction_required',
        )
        await api('flows/' + privateFlow + '/consent', { allow: true }, 400)
        const guestToken = (await exchange(callback(await authorize()), {}, clientSecret, 'post'))
          .data
        assert.equal((await info(guestToken.access_token)).data.email_verified, false)
        assert.ok(cli(['user', 'list']).includes('guest'))
        cli(['user', 'disable', 'guest'])
        assert.equal((await info(guestToken.access_token)).status, 401)
        callback(await authorize({ prompt: 'none' }), 'login_required')
        cookies = adminCookies
        assert.equal((await session()).login, 'admin')
      }
      if (run('client_auth')) {
        const outdated = callback(await authorize())
        cli(['client', 'set', 'rp', '--redirect', uri])
        assert.equal(
          (await exchange(outdated, {}, clientSecret, 'post')).data.error,
          'invalid_grant',
        )
        const newCode = callback(await authorize())
        const rotated = cli(['client', 'rotate-secret', 'rp'])
        assert.equal(
          (await exchange(newCode, {}, clientSecret, 'post')).data.error,
          'invalid_client',
        )
        assert.equal((await exchange(newCode, {}, rotated, 'post')).data.error, 'invalid_grant')
        assert.ok(!cli(['client', 'list']).includes(rotated))
      }
    }
    assert.ok(
      ![
        token,
        clientSecret,
        issued.data.access_token,
        issued.data.id_token,
        params.state,
        code,
      ].some((v) => logs.includes(v)),
    )
  }
  if (group && run('passkeys', 'backoff_proxy')) {
    await authenticate({}, { count: 1 })
    await authenticate({ login: 'admin' }, { count: 2 })
  }
  if (run('passkeys', 'backoff_proxy')) {
    const stale = device.respond((await api(login + 'options', {})).data, { count: 3 })
    await start('127.0.0.1')
    assert.equal((await http('/')).status, 403)
    for (const ip of ['bad', '192.0.2.1, 192.0.2.2']) {
      assert.equal((await http('/', { headers: { 'cf-connecting-ip': ip } })).status, 403)
    }
    proxy = { 'cf-connecting-ip': '192.0.2.200' }
    await api(login + 'finish', stale, 400)
    if (run('passkeys')) {
      let n = 0
      for (const wrong of [
        { origin: 'https://sub.op.example.test' },
        { rp: 'example.test' },
        { crossOrigin: true },
        { uv: false },
        { count: 1 },
        { count: 2 },
        { handle: Buffer.alloc(16).toString('base64url') },
      ]) {
        proxy = { 'cf-connecting-ip': '192.0.2.' + ++n }
        await authenticate({}, { count: 3, ...wrong }, 400)
      }
      assert.equal(db.prepare('SELECT counter FROM passkeys').get().counter, 2)
    }

    if (run('backoff_proxy')) {
      const blocked = await api(redeem, { token }, 429)
      assert.ok(Number(blocked.headers.get('retry-after')) >= 1)
      proxy = { 'cf-connecting-ip': '192.0.2.100' }
      await api(redeem, { token }, 400)
      await sleep(1050)
      await api(redeem, { token }, 400)
      assert.equal((await api(redeem, { token }, 429)).headers.get('retry-after'), '2')
      await start('192.0.2.1')
      assert.equal((await http('/')).status, 403)
      await start()
      await api(redeem, { token }, 400)
      proxy = { 'cf-connecting-ip': '192.0.2.101', 'x-forwarded-for': '127.0.0.2' }
      await api(redeem, { token }, 429)
    }
  }
  await stop()
  writeFileSync(dir + '/wrong', Buffer.alloc(32, 7))
  env.TKID_ROOT_KEY_FILE = dir + '/wrong'
  cli(['user', 'list'], false)
} finally {
  await stop()
  db?.close()
  rmSync(dir, { recursive: true, force: true })
}
