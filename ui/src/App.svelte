<script>
  import { onMount } from 'svelte'
  import Backdrop from './Backdrop.svelte'
  import './motion.css'
  import { interact } from './webauthn.js'

  let { demo = null, phase = '' } = $props()
  let selected = $state({})
  const motion = $derived(demo?.theme.motion ?? selected.motion ?? {})
  const layout = $derived(demo?.theme.layout ?? selected.layout ?? {})
  let verifying = $state(false)
  let registered = $state(false)
  let session = $state({}),
    flow = $state({}),
    stage = $state('loading')
  let token = $state(''),
    login = $state(''),
    error = $state(''),
    busy = $state(false),
    named = $state(false)
  let account = $state({ items: [] })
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
      items: [{ id: 'example', name: '내 휴대폰', created: 1780272000, last_used: 1798156800 }],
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

<div
  class={[
    'scene',
    {
      split: layout.placement === 'split',
      top: layout.mobile === 'top',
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
    <div class={['panel', { ready: stage !== 'loading' }]} inert={preview}>
      <header>
        <div class="brand">
          <svg width="28" height="28" viewBox="0 0 28 28" fill="none" aria-hidden="true">
            <rect width="28" height="28" rx="8" fill="currentColor" />
            <path
              d="M8 14h12m-6-6v12m-5-2 5 4 5-4"
              stroke="var(--button-text)"
              stroke-width="2.4"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>tkid
        </div>
        <span>{session.issuer || location.origin}</span>
      </header>
      {#if flow.app}
        <aside>
          <div class="app-icon">
            <svg
              aria-hidden="true"
              width="20"
              height="20"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
            >
              <rect x="3" y="3" width="7" height="7" rx="2" /><rect
                x="14"
                y="3"
                width="7"
                height="7"
                rx="2"
              /><rect x="3" y="14" width="7" height="7" rx="2" /><rect
                x="14"
                y="14"
                width="7"
                height="7"
                rx="2"
              />
            </svg>
          </div>
          <div><strong>{flow.app}</strong><span>{flow.host}</span></div>
        </aside>
      {/if}
      <section class={{ consent: stage === 'consent' }} aria-live="polite">
        {#if stage === 'loading'}
          <p>요청을 확인하고 있습니다.</p>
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
          <h1>{session.login}의 패스키</h1>
          {#if session.admin}<a href="/admin/theme">테마 편집</a>{/if}
          {#each account.items as item (item.id)}
            <article>
              <label>이름<input bind:value={item.name} maxlength="48" /></label>
              <p>만든 날 {date(item.created)} · 마지막 사용 {date(item.last_used)}</p>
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
            <button disabled={busy} onclick={() => authenticate(false, false, true)}>
              패스키 추가
            </button>
          {:else}
            <p>추가하거나 삭제하려면 다시 인증하세요.</p>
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
          <button class="text" disabled={busy} onclick={logout}>로그아웃</button>
        {:else if stage === 'done'}
          {#if motion.success && motion.success !== 'none'}
            <div class={['seal', { burst: motion.success === 'burst' }]} aria-hidden="true">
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
          {/if}
          <h1 class="complete">{registered ? '등록 완료' : '로그인 완료'}</h1>
          {#if !id && !registered && path !== '/account'}<a href="/account">내 패스키 관리</a>{/if}
        {:else if reason === 'redirect_uri'}
          <h1>앱으로 돌아갈 수 없습니다</h1>
          <p>
            등록되지 않은 앱이거나, 돌아갈 주소(redirect_uri)가 등록된 주소와 다릅니다. 안전을 위해
            앱으로 돌려보내지 않았습니다.
          </p>
          <p><small>invalid client_id or redirect_uri</small></p>
        {:else}
          <h1>요청을 처리할 수 없습니다</h1>
          <p>요청이 잘못되었거나 만료되었습니다. 사용하던 앱에서 다시 시작하세요.</p>
        {/if}
        {#if error}<p role="alert">{error}</p>{/if}
      </section>
    </div>
  {/key}
</div>
