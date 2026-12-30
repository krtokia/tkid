<script>
  import { onMount } from 'svelte'
  import Backdrop from './Backdrop.svelte'
  import './motion.css'
  import { interact } from './webauthn.js'

  let { demo = null, phase = '' } = $props()
  let selected = $state({})
  const motion = $derived(demo?.theme.motion ?? selected.motion ?? {})
  const layout = $derived(demo?.theme.layout ?? selected.layout ?? {})
  const animated = $derived(!!motion.success && motion.success !== 'none')
  let verifying = $state(false)
  let registered = $state(false)
  let session = $state({}),
    flow = $state({}),
    stage = $state('loading')
  let token = $state(''),
    login = $state(''),
    error = $state(''),
    busy = $state(false),
    named = $state(false),
    typed = $state(false),
    secret = $state(''),
    before = $state('')
  let account = $state({ items: [] })
  const who = $derived(account.user ?? { login: session.login ?? '', name: session.login ?? '' })
  let controller
  const path = location.pathname
  const preview = $derived(!!demo || path === '/admin/preview')
  const params = new URLSearchParams(location.search)
  const english = $derived(demo ? demo.locale === 'en' : navigator.language.startsWith('en'))
  const copy = $derived((demo?.theme.copy ?? selected.copy)?.[english ? 'en' : 'ko'] ?? {})
  const id = path.startsWith('/flow/') ? path.split('/')[2] : null
  // 서버가 앱으로 돌려보내지 못한 오류의 종류(고정 값)
  const reason = document.querySelector('main')?.dataset.error

  async function api(url, data, method = 'POST') {
    if (preview && !url.startsWith('theme?')) throw new Error('미리보기')
    const res = await fetch(
      url === 'logout' ? '/logout' : '/api/v1/' + url,
      data === undefined
        ? {}
        : {
            method,
            headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': session.csrf },
            body: JSON.stringify(data),
          },
    )
    if (!res.ok)
      throw new Error(
        res.status === 429
          ? (res.headers.get('Retry-After') || '120') + '초 후에 다시 시도해 주세요.'
          : '요청을 확인할 수 없습니다. 다시 시도해 주세요.',
      )
    return res.json()
  }
  async function applyTheme() {
    const query = preview ? '?theme=' + encodeURIComponent(params.get('theme')) : ''
    const settings = await api('theme' + query)
    const sheet = document.createElement('link')
    sheet.rel = 'stylesheet'
    sheet.href = '/themes/' + settings.id + '/style.css'
    if (preview) document.documentElement.dataset.mode = params.get('mode')
    await new Promise((resolve, reject) => {
      sheet.onload = resolve
      sheet.onerror = reject
      document.head.appendChild(sheet)
    })
    selected = settings
  }
  async function start() {
    try {
      session = await api('session')
      if (id) {
        flow = await api('flows/' + id)
        if (['authenticated', 'allowed', 'denied'].includes(flow.stage)) return proceed()
        stage = flow.stage
      } else if (path === '/enroll') stage = 'enroll'
      else if ((path === '/account' || path === '/') && session.login) {
        account = await api('passkeys')
        stage = 'account'
      } else if (path === '/' || path === '/account') stage = 'login'
      else stage = 'error'
      if (
        stage === 'login' &&
        (await window.PublicKeyCredential?.isConditionalMediationAvailable?.().catch(
          () => false,
        )) &&
        !busy
      ) {
        authenticate(true)
      }
    } catch {
      stage = 'error'
    }
  }
  async function initialize() {
    try {
      await applyTheme()
    } catch {
      if (preview) {
        stage = 'error'
        return
      }
    }
    if (!preview) return start()
    simulate(params.get('screen'))
  }
  function simulate(screen) {
    stage = screen
    flow = {}
    session = { issuer: location.origin, login: 'minji' }
    if (screen === 'consent' || screen === 'login')
      flow = {
        app: '모아 노트',
        host: 'notes.example.test',
        login: 'minji',
        scopes: 'openid profile email',
      }
    account = {
      recent: true,
      items: [
        { id: 'example', name: '내 휴대폰', created: 1780272000, last_used: 1798156800 },
        { id: 'laptop', name: '노트북', created: 1787616000, last_used: 1797984000 },
      ],
      user: { login: 'minji', name: '김민지', email: 'minji@example.test', verified: true },
      password: { enabled: true, set: true, changed: 1787616000 },
      apps: [
        { id: 'notes', name: '모아 노트', scopes: 'openid profile email', granted: 1787616000 },
        { id: 'photos', name: '사진첩', scopes: 'openid profile', granted: 1793664000 },
      ],
      activity: [
        { event: 'login', ok: true, at: 1798156800, detail: '내 휴대폰', agent: 'Safari · iOS', ip: '203.0.113.24' },
        { event: 'consent', ok: true, at: 1793664000, app: '사진첩', agent: 'Chrome · macOS', ip: '198.51.100.7' },
        { event: 'passkey-rename', ok: true, at: 1787619600, detail: '노트북', agent: 'Chrome · macOS', ip: '198.51.100.7' },
        { event: 'register', ok: true, at: 1787616000, agent: 'Chrome · macOS', ip: '198.51.100.7' },
        { event: 'consent', ok: false, at: 1785024000, app: '가계부' },
      ],
    }
  }
  $effect(() => {
    if (!demo) return
    simulate(demo.screen)
    verifying = busy = phase === 'waiting'
    registered = demo.screen === 'enroll'
    if (phase === 'success') stage = 'done'
  })
  onMount(() => {
    if (!demo) initialize()
    return () => controller?.abort()
  })
  function proceed() {
    location.replace('/continue/' + id)
  }

  async function authenticate(conditional = false, useLogin = false, add = false) {
    controller?.abort()
    controller = new AbortController()
    const signal = controller.signal
    const create = add || stage === 'register'
    const endpoint = create ? 'passkeys/register/' : 'login/passkey/'
    if (!conditional) {
      verifying = busy = true
      error = ''
    }
    try {
      const options = await api(endpoint + 'options', { flow: id, login: useLogin ? login : null })
      if (signal.aborted) return
      const result = await interact(options, create, conditional, signal)
      if (signal.aborted) return
      busy = true
      await api(endpoint + 'finish', result)
      verifying = false
      registered = create
      if (motion.success && motion.success !== 'none') {
        stage = 'done'
        if (
          (id || create || path === '/account') &&
          !document.hidden &&
          !matchMedia('(prefers-reduced-motion: reduce)').matches
        ) {
          await new Promise((resolve) => {
            const finish = () => {
              clearTimeout(timer)
              document.removeEventListener('visibilitychange', finish)
              resolve()
            }
            const timer = setTimeout(finish, 720)
            document.addEventListener('visibilitychange', finish)
          })
        }
      }
      if (path === '/account' || add) return await start()
      if (create) {
        location.replace('/')
        return
      }
      if (id) return proceed()
      stage = 'done'
    } catch (e) {
      if (add) await start()
      if (!conditional && !signal.aborted)
        error = e.name === 'Error' ? e.message : '패스키를 사용할 수 없거나 인증이 취소되었습니다.'
    } finally {
      if (!signal.aborted) verifying = busy = false
    }
  }
  function date(t) {
    return t ? new Date(t * 1000).toLocaleDateString() : '—'
  }
  async function changeKey(item, remove) {
    if (remove && !confirm(item.name + ' 패스키를 삭제할까요?')) return
    busy = true
    error = ''
    try {
      await api('passkeys/' + item.id, { name: item.name }, remove ? 'DELETE' : 'PATCH')
      account = await api('passkeys')
    } catch (e) {
      error = e.message
      await start()
    } finally {
      busy = false
    }
  }
  // 선택 기능: 서버 설정에서 켠 인스턴스에서만 보인다.
  async function signIn() {
    busy = true
    error = ''
    try {
      await api('login/password', { login, password: secret, flow: id })
      secret = ''
      controller?.abort()
      if (id) return proceed()
      await start()
    } catch (e) {
      error = e.message.includes('초 후') ? e.message : '로그인명이나 비밀번호가 맞지 않습니다.'
    } finally {
      busy = false
    }
  }
  // 초대받은 사람이 패스키 대신 비밀번호로 등록을 마친다.
  async function enrollPassword() {
    busy = true
    error = ''
    try {
      await api('enrollments/password', { password: secret })
      secret = ''
      location.replace('/')
    } catch (e) {
      error = e.message
      busy = false
    }
  }
  async function password(remove) {
    if (remove && !confirm('비밀번호를 삭제할까요? 패스키로만 로그인하게 됩니다.')) return
    busy = true
    error = ''
    try {
      if (remove) await api('password', {}, 'DELETE')
      else await api('password', { password: secret, current: before || undefined }, 'PUT')
      secret = before = ''
      account = await api('passkeys')
    } catch (e) {
      error = e.message
      await start()
    } finally {
      busy = false
    }
  }
  async function revoke(app) {
    if (!confirm(app.name + ' 앱에 준 허용을 취소할까요? 다음에 로그인할 때 다시 묻습니다.')) return
    busy = true
    error = ''
    try {
      await api('consents/' + encodeURIComponent(app.id), {}, 'DELETE')
      account = await api('passkeys')
    } catch (e) {
      error = e.message
    } finally {
      busy = false
    }
  }
  const events = {
    login: '로그인',
    logout: '로그아웃',
    register: '패스키 등록',
    'passkey-rename': '패스키 이름 변경',
    'passkey-delete': '패스키 삭제',
    'password-set': '비밀번호 설정',
    'password-remove': '비밀번호 삭제',
  }
  function happened(e) {
    const app = e.app ?? '앱'
    if (e.event === 'consent') return app + (e.ok ? ' 허용' : ' 거절')
    if (e.event === 'consent-revoke') return app + ' 허용 취소'
    return (events[e.event] ?? e.event) + (e.ok ? '' : ' 실패')
  }
  // 어느 패스키로, 어느 브라우저에서, 어느 주소에서 했는지. 옛 기록에는 없을 수 있다.
  function origin(e) {
    return [e.detail, e.agent, e.ip].filter(Boolean).join(' · ')
  }
  function moment(t) {
    return new Date(t * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
  }
  async function logout() {
    busy = true
    try {
      await api('logout', {})
      location.replace('/')
    } catch (e) {
      error = e.message
      busy = false
    }
  }
  async function redeem() {
    busy = true
    error = ''
    try {
      await api('enrollments/redeem', { token: token.trim() })
      token = ''
      session = await api('session')
      stage = 'register'
    } catch (e) {
      error = e.message
    } finally {
      busy = false
    }
  }
  async function decide(allow) {
    busy = true
    try {
      await api('flows/' + id + '/consent', { allow })
      proceed()
    } catch (e) {
      error = e.message
      busy = false
    }
  }
  const labels = {
    openid: '계정 식별자',
    email: '이메일 주소와 확인 여부',
    profile: '이름과 로그인명',
  }
</script>

{#snippet accountPage()}
  <div class="who">
    <div class="avatar" aria-hidden="true">{[...who.name][0]?.toUpperCase()}</div>
    <div class="who-text">
      <h1>{who.name}</h1>
      <p>{who.login}{#if who.email}&nbsp;· {who.email}{/if}</p>
    </div>
    <div class="tags">
      {#if who.verified}<span class="tag">이메일 확인됨</span>{/if}
      {#if session.admin}<a class="chip" href="/admin/theme">테마 편집</a>{/if}
    </div>
  </div>

  <div class="block">
    <h2>패스키 <span class="count">{account.items.length}</span></h2>
    <p class="hint">이 계정으로 로그인할 수 있는 기기입니다.</p>
    {#each account.items as item (item.id)}
      <article class="key">
        <div class="key-icon" aria-hidden="true">
          <svg
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <circle cx="8" cy="15" r="4.5" /><path d="m11.2 11.8 8.3-8.3M16 7l3 3M13.5 9.5l2 2" />
          </svg>
        </div>
        <label>이름<input bind:value={item.name} maxlength="48" /></label>
        <dl>
          <div><dt>만든 날</dt><dd>{date(item.created)}</dd></div>
          <div><dt>마지막 사용</dt><dd>{date(item.last_used)}</dd></div>
        </dl>
        <div class="actions">
          <button
            class="secondary"
            disabled={busy || !item.name.trim()}
            onclick={() => changeKey(item, false)}
          >
            이름 저장
          </button>
          <button
            class="secondary"
            disabled={busy || !account.recent || account.items.length === 1}
            onclick={() => changeKey(item, true)}
          >
            삭제
          </button>
        </div>
      </article>
    {/each}
    {#if account.recent}
      <button disabled={busy} onclick={() => authenticate(false, false, true)}>패스키 추가</button>
    {:else if !account.items.length}
      <p class="hint">패스키를 추가하려면 로그아웃한 뒤 다시 로그인하세요.</p>
    {:else}
      <p class="hint">추가하거나 삭제하려면 다시 인증하세요.</p>
      <button
        disabled={busy}
        onclick={() => {
          login = session.login
          authenticate(false, true)
        }}
      >
        다시 인증
      </button>
    {/if}
  </div>

  {#if account.password?.enabled || account.password?.set}
    <div class="block">
      <h2>비밀번호</h2>
      <p class="hint">
        패스키를 쓸 수 없는 기기에서 로그인명과 비밀번호로 로그인합니다. 패스키보다 약하니 다른
        곳에서 쓰지 않는 긴 비밀번호를 쓰세요. 패스키가 있는 계정은 비밀번호로 로그인한 상태에서
        패스키와 비밀번호를 바꿀 수 없습니다.
      </p>
      <div class="line">
        <div class="line-text">
          <strong>{account.password.set ? '설정됨' : '설정하지 않음'}</strong>
          {#if account.password.set}<span>{date(account.password.changed)} 변경</span>{/if}
        </div>
        {#if account.password.set && account.items.length}
          <button
            class="secondary"
            disabled={busy || !account.recent}
            onclick={() => password(true)}
          >
            삭제
          </button>
        {/if}
      </div>
      {#if !account.recent && !account.password.current}
        <p class="hint">설정하거나 삭제하려면 위에서 패스키로 다시 인증하세요.</p>
      {:else if account.password.enabled}
        <form
          class="pass"
          onsubmit={(e) => {
            e.preventDefault()
            password(false)
          }}
        >
          <input hidden autocomplete="username" value={who.login} readonly />
          {#if account.password.current}
            <label>
              지금 비밀번호
              <input
                required
                type="password"
                maxlength="128"
                autocomplete="current-password"
                bind:value={before}
              />
            </label>
          {/if}
          <label>
            {account.password.set ? '새 비밀번호' : '비밀번호'} (12자 이상)
            <input
              required
              type="password"
              minlength="12"
              maxlength="128"
              autocomplete="new-password"
              bind:value={secret}
            />
          </label>
          <button class="secondary" disabled={busy}>
            {account.password.set ? '비밀번호 변경' : '비밀번호 설정'}
          </button>
        </form>
      {/if}
    </div>
  {/if}

  <div class="block">
    <h2>허용한 앱 <span class="count">{account.apps?.length ?? 0}</span></h2>
    <p class="hint">내 계정 정보를 받아 가도록 허용한 앱입니다.</p>
    {#each account.apps ?? [] as app (app.id)}
      <div class="line">
        <div class="app-icon" aria-hidden="true">{[...app.name][0].toUpperCase()}</div>
        <div class="line-text">
          <strong>{app.name}</strong>
          <span>
            {app.scopes
              .split(' ')
              .map((s) => labels[s] ?? s)
              .join(', ')}
          </span>
          <span>{date(app.granted)} 허용</span>
        </div>
        <button class="secondary" disabled={busy} onclick={() => revoke(app)}>허용 취소</button>
      </div>
    {:else}
      <p class="empty">아직 허용한 앱이 없습니다.</p>
    {/each}
  </div>

  <div class="block">
    <h2>최근 활동</h2>
    <p class="hint">이 계정에서 일어난 최근 일입니다. 모르는 기록이 있으면 관리자에게 알리세요.</p>
    {#each account.activity ?? [] as e}
      <div class="line log">
        <i class={{ bad: !e.ok }} aria-hidden="true"></i>
        <span class="line-text">
          {happened(e)}
          {#if origin(e)}<span>{origin(e)}</span>{/if}
        </span>
        <time>{moment(e.at)}</time>
      </div>
    {:else}
      <p class="empty">기록이 없습니다.</p>
    {/each}
  </div>

  <button class="text" disabled={busy} onclick={logout}>로그아웃</button>
{/snippet}

<div
  class={[
    'scene',
    {
      split: layout.placement === 'split' && stage !== 'account',
      top: layout.mobile === 'top' && stage !== 'account',
      wide: stage === 'account',
      stagger: motion.stagger,
      verifying,
      press: phase === 'press',
    },
  ]}
  data-enter={motion.entrance}
  data-feel={motion.interaction}
  data-wait={motion.waiting}
>
  <Backdrop {motion} image={demo?.image} />
  {#key stage}
    <div class={['panel', { ready: stage !== 'loading', page: stage === 'account' }]} inert={preview}>
      <header>
        <div class="brand">
          <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true">
            <path
              d="M8 0h12l8 8v12a8 8 0 0 1-8 8H8a8 8 0 0 1-8-8V8a8 8 0 0 1 8-8z"
              fill="var(--mark, currentColor)"
            />
            <path
              d="M14 7a4.2 4.2 0 0 1 2.4 7.65L17.9 21h-7.8l1.5-6.35A4.2 4.2 0 0 1 14 7z"
              fill="var(--surface)"
            />
          </svg>tkid
        </div>
        <span>{session.issuer || location.origin}</span>
      </header>
      {#if flow.app}
        <aside>
          <div class="app-icon" aria-hidden="true">{[...flow.app][0].toUpperCase()}</div>
          <div><strong>{flow.app}</strong><span>{flow.host}</span></div>
        </aside>
      {/if}
      <section class={{ consent: stage === 'consent' }} aria-live="polite">
        {#if stage === 'loading'}
          <div class="state">
            <span class="spinner" aria-hidden="true"></span>
            <p>요청을 확인하고 있습니다.</p>
          </div>
        {:else if stage === 'login'}
          <h1>{copy.title ?? (english ? 'Sign in with a passkey' : '패스키로 로그인')}</h1>
          <p>
            {copy.welcome ??
              (english
                ? 'Choose an account and unlock your device.'
                : '기기에서 계정을 선택하고 잠금을 해제하세요.')}
          </p>
          <button class="primary" disabled={busy} onclick={() => authenticate()}>
            <svg
              aria-hidden="true"
              width="22"
              height="22"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linejoin="round"
              stroke-linecap="round"
            >
              <circle cx="9" cy="7" r="3.5" /><path
                d="M2 20v-2a6 6 0 0 1 10-4.5M18 15v7l2-2-2-2 2-2"
              /><circle cx="18" cy="11.5" r="3.5" />
            </svg>
            {verifying ? '패스키 확인 중…' : '패스키 사용'}
          </button>
          <button class="text" aria-expanded={named} onclick={() => (named = !named)}>
            로그인명으로 찾기
          </button>
          {#if named}
            <form
              onsubmit={(e) => {
                e.preventDefault()
                authenticate(false, true)
              }}
            >
              <label>
                로그인명<input required bind:value={login} autocomplete="username webauthn" />
              </label>
              <button disabled={busy} class="secondary">이 계정으로 인증</button>
            </form>
          {/if}
          {#if session.password}
            <button class="text" aria-expanded={typed} onclick={() => (typed = !typed)}>
              비밀번호로 로그인
            </button>
            {#if typed}
              <form
                onsubmit={(e) => {
                  e.preventDefault()
                  signIn()
                }}
              >
                <label>
                  로그인명<input required bind:value={login} autocomplete="username" />
                </label>
                <label>
                  비밀번호<input
                    required
                    type="password"
                    maxlength="128"
                    bind:value={secret}
                    autocomplete="current-password"
                  />
                </label>
                <button disabled={busy} class="secondary">로그인</button>
              </form>
            {/if}
          {/if}
          {#if copy.help}<p class="help">{copy.help}</p>{/if}
          {#if !id && !preview}<a href="/enroll">초대받은 계정 등록</a>{/if}
        {:else if stage === 'enroll'}
          <h1>계정 등록</h1>
          <p>관리자가 전달한 일회용 등록 토큰을 입력하세요.</p>
          <form
            onsubmit={(e) => {
              e.preventDefault()
              redeem()
            }}
          >
            <label>
              등록 토큰<input required type="password" bind:value={token} autocomplete="off" />
            </label>
            <button disabled={busy}>계속</button>
          </form>
        {:else if stage === 'register'}
          <h1>패스키 만들기</h1>
          <p>이 기기에 패스키를 저장하세요. 등록 후 새 패스키로 다시 로그인합니다.</p>
          <button disabled={busy} onclick={() => authenticate()}>패스키 등록</button>
          {#if session.password}
            <button class="text" aria-expanded={typed} onclick={() => (typed = !typed)}>
              패스키를 쓸 수 없나요? 비밀번호로 등록
            </button>
            {#if typed}
              <form
                onsubmit={(e) => {
                  e.preventDefault()
                  enrollPassword()
                }}
              >
                <label>
                  비밀번호 (12자 이상)
                  <input
                    required
                    type="password"
                    minlength="12"
                    maxlength="128"
                    autocomplete="new-password"
                    bind:value={secret}
                  />
                </label>
                <button disabled={busy} class="secondary">비밀번호로 등록</button>
              </form>
              <p class="hint">
                비밀번호는 패스키보다 약합니다. 나중에 계정 페이지에서 패스키를 추가할 수 있습니다.
              </p>
            {/if}
          {/if}
        {:else if stage === 'consent'}
          <h1>계정 정보 공유</h1>
          <p><strong>{flow.login}</strong> 계정의 다음 정보를 앱에 제공해도 될까요?</p>
          <ul>
            {#each flow.scopes.split(' ') as scope}<li>{labels[scope]}</li>{/each}
          </ul>
          <div class="actions">
            <button class="secondary" disabled={busy} onclick={() => decide(false)}>거절</button>
            <button disabled={busy} onclick={() => decide(true)}>허용</button>
          </div>
        {:else if stage === 'account'}
          {@render accountPage()}
        {:else if stage === 'done'}
          <div class="state">
            <div
              class={['seal', { still: !animated, burst: motion.success === 'burst' }]}
              aria-hidden="true"
            >
              <svg width="48" height="48" viewBox="0 0 48 48">
                <path
                  d="M10 25l9 9 19-21"
                  stroke="currentColor"
                  stroke-width="5"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  fill="none"
                />
              </svg>
            </div>
            <h1 class="complete">{registered ? '등록 완료' : '로그인 완료'}</h1>
            <p>
              {registered
                ? '새 패스키를 저장했습니다.'
                : id
                  ? '앱으로 돌아가는 중입니다.'
                  : '이 기기에서 로그인했습니다.'}
            </p>
          </div>
          {#if !id && !registered && path !== '/account'}<a href="/account">내 패스키 관리</a>{/if}
        {:else if reason === 'redirect_uri'}
          <div class="badge" aria-hidden="true">
            <svg
              width="28"
              height="28"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path d="M12 8v5m0 3.5v.01M10.3 3.9 2.6 17.2A2 2 0 0 0 4.3 20h15.4a2 2 0 0 0 1.7-2.8L13.7 3.9a2 2 0 0 0-3.4 0z" />
            </svg>
          </div>
          <h1>앱으로 돌아갈 수 없습니다</h1>
          <p>
            등록되지 않은 앱이거나, 돌아갈 주소(redirect_uri)가 등록된 주소와 다릅니다. 안전을 위해
            앱으로 돌려보내지 않았습니다.
          </p>
          <p><small>invalid client_id or redirect_uri</small></p>
        {:else}
          <div class="badge" aria-hidden="true">
            <svg
              width="28"
              height="28"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path d="M12 8v5m0 3.5v.01M10.3 3.9 2.6 17.2A2 2 0 0 0 4.3 20h15.4a2 2 0 0 0 1.7-2.8L13.7 3.9a2 2 0 0 0-3.4 0z" />
            </svg>
          </div>
          <h1>요청을 처리할 수 없습니다</h1>
          <p>요청이 잘못되었거나 만료되었습니다. 사용하던 앱에서 다시 시작하세요.</p>
        {/if}
        {#if error}<p role="alert">{error}</p>{/if}
      </section>
    </div>
  {/key}
</div>
