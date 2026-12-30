<script>
  import { onMount, onDestroy } from 'svelte'
  import { interact } from './webauthn.js'
  import { colors, limits, ratio } from './palette.js'
  import Preview from './Preview.svelte'
  import Choice from './Choice.svelte'
  import Slider from './Slider.svelte'

  const root = '/api/v1/admin/themes'
  const tabs = ['움직임', '색상', '배경', '레이아웃', '글꼴', '문구']
  const words = { title: ['제목', 48], welcome: ['환영 문구', 160], help: ['도움말', 120] }
  let themes = $state([]),
    base = $state('default'),
    theme = $state(),
    saved = $state('')
  let session,
    pending = $state(null),
    busy = $state(false),
    notice = $state(''),
    failed = $state(false)
  let mode = $state('light'),
    locale = $state('ko'),
    tab = $state('움직임')
  let image = $state(null),
    face = $state(null),
    uploads = $state({}),
    imageId = $state(''),
    fontId = $state('')
  const p = $derived(theme?.colors[mode])
  const version = $derived(themes.find((v) => v.id === base))
  const dirty = $derived(
    theme &&
      (saved !== JSON.stringify(theme) ||
        !!uploads.image ||
        !!uploads.font ||
        (theme.background.kind === 'image' && theme.background.image !== imageId) ||
        (theme.typography.font !== 'system' && theme.typography.font !== fontId)),
  )
  const reason = $derived.by(() => {
    if (!theme) return ''
    if (!theme.name.trim() || [...theme.name].length > 64) return '이름을 1~64자로 입력하세요.'
    for (const key of ['light', 'dark']) {
      for (const [k, min] of Object.entries(limits)) {
        if (ratio(theme.colors[key], k) < min)
          return (
            (key === 'light' ? '밝게' : '어둡게') +
            ' · ' +
            (colors[k] ?? '포인트') +
            ' 대비가 ' +
            min +
            ' 미만입니다.'
          )
      }
    }
    if (theme.background.kind === 'image' && !image) return '배경 이미지를 올려 주세요.'
    const validId = (id) => /^[A-Za-z0-9_-]{1,48}$/.test(id)
    if (theme.background.kind === 'image' && !validId(imageId)) return '그림 ID를 확인하세요.'
    if (theme.typography.font !== 'system') {
      if (!validId(fontId) || fontId === 'system') return '글꼴 ID를 확인하세요.'
      if (theme.background.kind === 'image' && imageId === fontId)
        return '그림과 글꼴 ID를 다르게 지정하세요.'
    }
    if (theme.motion.background === 'kenburns' && theme.background.kind !== 'image')
      return '확대 이동에는 그림 배경이 필요합니다.'
    for (const lang of ['ko', 'en'])
      for (const [key, [label, max]] of Object.entries(words))
        if ([...(theme.copy[lang][key] ?? '')].length > max)
          return lang + ' ' + label + '을 줄여 주세요.'
    return ''
  })
  async function task(fn) {
    if (busy) return
    busy = true
    notice = ''
    failed = false
    try {
      await fn()
    } catch (e) {
      failed = true
      notice = e.name === 'Error' ? e.message : '작업을 마치지 못했습니다. 다시 시도하세요.'
    } finally {
      busy = false
    }
  }
  async function request(url, body) {
    const r = await fetch(
      url,
      body
        ? {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': session.csrf },
            body: JSON.stringify(body),
          }
        : {},
    )
    if (!r.ok) {
      if (r.status === 428) pending = body
      throw Error(
        r.status === 428
          ? '최근 5분 안의 패스키 인증이 필요합니다.'
          : r.status === 403
            ? '관리자 세션을 확인하세요.'
            : r.status === 409
              ? '게시 중이거나 직전 버전은 삭제할 수 없습니다.'
              : '파일 형식·크기와 테마 설정을 확인하세요.',
      )
    }
    return r
  }
  async function json(url, data) {
    return (await request(url, data)).json()
  }
  async function load(id, clone = false) {
    const next = await json(root + '/' + id)
    next.schema_version = 2
    const asset = (k) => request('/themes/' + id + '/' + k)
    const bitmap = next.background.image
      ? await createImageBitmap(await (await asset('image')).blob())
      : null
    const font = next.typography.font !== 'system' ? await makeFont(await asset('font')) : null
    image?.close()
    image = bitmap
    setFont(font)
    imageId = next.background.image || 'background'
    fontId = next.typography.font === 'system' ? 'typeface' : next.typography.font
    uploads = {}
    base = id
    saved = JSON.stringify(next)
    if (clone)
      next.name = id === 'default' ? '새 테마' : [...next.name].slice(0, 59).join('') + ' 복제'
    theme = next
    pending = null
  }
  function safeSwitch() {
    return !dirty || confirm('저장하지 않은 변경을 버릴까요?')
  }
  async function refresh(id) {
    themes = await json(root)
    await load(id ?? themes.find((t) => t.active)?.id ?? 'default')
  }
  onMount(() => {
    document.title = '테마 편집 · tkid'
    task(async () => {
      session = await json('/api/v1/session')
      try {
        await refresh()
      } catch (e) {
        if (!themes.length) throw e
        await load('default')
        failed = true
        notice = '게시 버전을 불러오지 못해 기본 테마를 열었습니다.'
      }
    })
  })
  onDestroy(() => {
    image?.close()
    setFont(null)
  })
  async function save() {
    const data = $state.snapshot(theme)
    if (data.background.kind !== 'image') data.background.image = null
    else data.background.image = imageId
    if (data.typography.font !== 'system') data.typography.font = fontId
    const { id } = await json(root, {
      action: 'save',
      base,
      theme: data,
      image: data.background.image ? uploads.image : null,
      font: data.typography.font === 'system' ? null : uploads.font,
    })
    await refresh(id)
    notice = '새 초안을 저장했습니다.'
  }
  async function change(body) {
    const { id } = await json(root, body)
    await refresh(body.action === 'delete' ? undefined : id)
    notice = body.action === 'delete' ? '초안을 삭제했습니다.' : '게시 테마를 변경했습니다.'
  }
  async function reauth() {
    const options = await json('/api/v1/login/passkey/options', {
      login: session.login,
      flow: null,
    })
    const result = await interact(options, false, false)
    await json('/api/v1/login/passkey/finish', result)
    session = await json('/api/v1/session')
    await change(pending)
  }
  function apply(action) {
    if (action === 'delete' && !confirm('이 초안을 삭제할까요?')) return
    if (!safeSwitch()) return
    task(() =>
      change(action === 'delete' || action === 'publish' ? { action, id: base } : { action }),
    )
  }
  function setFont(f) {
    if (face) document.fonts.delete(face)
    face = f
    if (face) document.fonts.add(face)
  }
  async function makeFont(r) {
    return new FontFace('PreviewFont', await r.arrayBuffer()).load()
  }
  async function upload(kind, file) {
    if (!file) return
    if (file.size > { image: 6, font: 2, archive: 8.1 }[kind] * 1048576)
      throw Error('파일 크기 제한을 넘었습니다.')
    const data = await new Promise((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(reader.result.split(',')[1])
      reader.onerror = reject
      reader.readAsDataURL(file)
    })
    if (kind === 'archive') {
      if (!safeSwitch()) return
      const { id } = await json(root, { action: 'import', data })
      await refresh(id)
      notice = '테마를 초안으로 가져왔습니다.'
      return
    }
    const r = await request(root, { action: 'upload', kind, data })
    if (kind === 'image') {
      const bitmap = await createImageBitmap(await r.blob())
      image?.close()
      image = bitmap
      if (imageId === fontId) imageId = fontId === 'background' ? 'art' : 'background'
      theme.background.kind = 'image'
      theme.background.image = imageId
    } else {
      setFont(await makeFont(r))
      if (fontId === imageId) fontId = imageId === 'typeface' ? 'face' : 'typeface'
      theme.typography.font = fontId
    }
    uploads[kind] = data
    notice = '파일 검증을 통과했습니다. 초안을 저장해 주세요.'
  }
</script>

{#snippet drop(kind, label, accept)}
  <label
    class="drop"
    ondragover={(e) => e.preventDefault()}
    ondrop={(e) => {
      e.preventDefault()
      task(() => upload(kind, e.dataTransfer.files[0]))
    }}
  >
    <b>↑ {label}</b>
    <input
      type="file"
      {accept}
      onchange={(e) => {
        const file = e.target.files[0]
        e.target.value = ''
        task(() => upload(kind, file))
      }}
    />
  </label>
{/snippet}

<div class="studio">
  <div class="head">
    <b>
      <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true">
        <path
          d="M8 0h12l8 8v12a8 8 0 0 1-8 8H8a8 8 0 0 1-8-8V8a8 8 0 0 1 8-8z"
          fill="currentColor"
        /><path
          d="M14 7a4.2 4.2 0 0 1 2.4 7.65L17.9 21h-7.8l1.5-6.35A4.2 4.2 0 0 1 14 7z"
          fill="white"
        />
      </svg>tkid
    </b>
    <h1>테마 편집</h1>
    <a href="/account">내 계정 ↗</a>
  </div>
  {#if theme}
    <div class="desk">
      <div class="rail">
        <div class="scroll">
          <fieldset disabled={busy || !!pending}>
            <div class="library">
              <select
                aria-label="테마 목록"
                value={base}
                onchange={(e) => {
                  const id = e.target.value
                  e.target.value = base
                  if (safeSwitch()) task(() => load(id))
                }}
              >
                {#each themes as t}
                  <option value={t.id}>
                    {t.active ? '● 게시 중 · ' : t.previous ? '직전 · ' : ''}{t.name}
                    {t.created
                      ? ' · ' + new Date(t.created * 1000).toLocaleString('ko-KR')
                      : ' · 기본'}
                  </option>
                {/each}
              </select>
              <div class="row">
                <button
                  onclick={() => {
                    if (safeSwitch()) task(() => load('default', true))
                  }}
                >
                  ＋ 새로 만들기
                </button>
                <button
                  onclick={() => {
                    if (safeSwitch()) task(() => load(base, true))
                  }}
                >
                  복제
                </button>
                <button
                  disabled={base === 'default' || version?.active || version?.previous}
                  onclick={() => apply('delete')}
                >
                  삭제
                </button>
                <button
                  onclick={() => (tab = tab === '파일' ? '움직임' : '파일')}
                  aria-pressed={tab === '파일'}
                >
                  파일
                </button>
              </div>
              <label>테마 이름<input bind:value={theme.name} maxlength="64" /></label>
            </div>
            <nav>
              {#each tabs as item}<button aria-pressed={tab === item} onclick={() => (tab = item)}>
                  {item}
                </button>{/each}
            </nav>
            <div class="fields">
              {#if tab === '움직임'}
                <Choice
                  label="배경 움직임"
                  values={{
                    none: ['없음', '–'],
                    drift: ['흐름', ''],
                    aurora: ['오로라', ''],
                    kenburns: ['확대 이동', '⌕'],
                    particles: ['빛 입자', '✦ ˚ ⋆'],
                    waves: ['물결', ''],
                  }}
                  locked={theme.background.kind !== 'image' ? 'kenburns' : ''}
                  bind:value={theme.motion.background}
                />
                <Slider label="속도" min={50} max={200} unit="%" bind:value={theme.motion.speed} />
                <Slider
                  label="세기"
                  min={1}
                  max={100}
                  unit="%"
                  bind:value={theme.motion.intensity}
                />
                <Choice
                  label="등장"
                  values={{
                    none: ['없음', '–'],
                    fade: ['페이드', 'Aa'],
                    rise: ['올라옴', '↑'],
                    scale: ['확대', '↗'],
                    blur: ['흐림', 'Aa'],
                  }}
                  bind:value={theme.motion.entrance}
                />
                <label>
                  <input type="checkbox" bind:checked={theme.motion.stagger} /> 순차 등장
                </label>
                <Choice
                  label="상호작용"
                  values={{ calm: ['차분하게', '─'], lively: ['활기차게', '✧'] }}
                  bind:value={theme.motion.interaction}
                />
                <Choice
                  label="패스키 대기"
                  values={{ none: ['없음', '–'], pulse: ['맥박', '◎'], ring: ['회전', '◔'] }}
                  bind:value={theme.motion.waiting}
                />
                <Choice
                  label="성공"
                  values={{ none: ['없음', '–'], check: ['체크', '✓'], burst: ['폭죽', '✷'] }}
                  bind:value={theme.motion.success}
                />
              {:else if tab === '색상'}
                <div class="row">
                  <button aria-pressed={mode === 'light'} onclick={() => (mode = 'light')}>
                    밝게
                  </button><button aria-pressed={mode === 'dark'} onclick={() => (mode = 'dark')}>
                    어둡게
                  </button>
                </div>
                {#each Object.entries(colors) as [k, label]}
                  <label class="color">
                    <input type="color" bind:value={p[k]} />{label} <code>{p[k]}</code>
                    {#if limits[k]}<span class={{ low: ratio(p, k) < limits[k] }}>
                        {ratio(p, k).toFixed(2)} / {limits[k]}
                      </span>{/if}
                  </label>
                {/each}
                <label class="color">
                  <input
                    type="color"
                    value={p.mark ?? p.accent}
                    oninput={(e) => (p.mark = e.currentTarget.value)}
                  />포인트 <code>{p.mark ?? '강조와 같음'}</code>
                  <span class={{ low: ratio(p, 'mark') < limits.mark }}>
                    {ratio(p, 'mark').toFixed(2)} / {limits.mark}
                  </span>
                </label>
                {#if p.mark}
                  <button onclick={() => delete p.mark}>포인트를 강조색과 같게</button>
                {/if}
                <small>카드와의 대비 / 최소 기준 · 버튼 글자색은 자동으로 정합니다.</small>
              {:else if tab === '배경'}
                <Choice
                  label="배경 종류"
                  values={{
                    solid: ['단색', ''],
                    gradient: ['그라데이션', ''],
                    image: ['그림', ''],
                  }}
                  bind:value={theme.background.kind}
                />
                {@render drop(
                  'image',
                  '그림 놓기 또는 선택 · PNG, JPEG, WebP 6 MiB',
                  'image/png,image/jpeg,image/webp',
                )}
                {#if image && theme.background.kind === 'image'}
                  <label>
                    그림 ID · {image.width} × {image.height}<input
                      bind:value={imageId}
                      maxlength="48"
                    />
                  </label>
                {/if}
                <Choice
                  label="정렬"
                  values={{
                    left: ['왼쪽', '←'],
                    center: ['중앙', '·'],
                    right: ['오른쪽', '→'],
                    top: ['위', '↑'],
                    bottom: ['아래', '↓'],
                  }}
                  bind:value={theme.background.align}
                />
                <Choice
                  label="맞춤"
                  values={{ cover: ['채우기', '▰'], contain: ['전체 보기', '▭'] }}
                  bind:value={theme.background.fit}
                />
                <Slider
                  label="검정 오버레이"
                  min={0}
                  max={80}
                  unit="%"
                  bind:value={theme.background.overlay}
                />
              {:else if tab === '레이아웃'}
                <Choice
                  label="데스크톱"
                  values={{ center: ['중앙', '▣'], split: ['좌우 분할', '◧'] }}
                  bind:value={theme.layout.placement}
                />
                <Choice
                  label="모바일"
                  values={{ center: ['중앙', '⊡'], top: ['위', '⊼'] }}
                  bind:value={theme.layout.mobile}
                />
                <Slider
                  label="카드 폭"
                  min={340}
                  max={560}
                  unit="px"
                  bind:value={theme.layout.width}
                />
                <Slider
                  label="안쪽 여백"
                  min={16}
                  max={48}
                  unit="px"
                  bind:value={theme.layout.padding}
                />
                <Slider
                  label="모서리 반경"
                  min={0}
                  max={36}
                  unit="px"
                  bind:value={theme.layout.radius}
                />
              {:else if tab === '글꼴'}
                {@render drop('font', '글꼴 놓기 또는 선택 · WOFF2 2 MiB', '.woff2')}
                <div class="row">
                  <button
                    aria-pressed={theme.typography.font === 'system'}
                    onclick={() => (theme.typography.font = 'system')}
                  >
                    시스템 글꼴
                  </button>
                  {#if face}<button
                      aria-pressed={theme.typography.font !== 'system'}
                      onclick={() => (theme.typography.font = fontId)}
                    >
                      업로드한 글꼴
                    </button>{/if}
                </div>
                {#if theme.typography.font !== 'system'}
                  <label>글꼴 ID<input bind:value={fontId} maxlength="48" /></label>
                {/if}
                <Slider
                  label="크기"
                  min={14}
                  max={20}
                  unit="px"
                  bind:value={theme.typography.size}
                />
                <Choice
                  label="굵기"
                  values={{ 400: ['400', 'Aa'], 500: ['500', 'Aa'], 600: ['600', 'Aa'] }}
                  bind:value={theme.typography.weight}
                />
                <Slider
                  label="행간"
                  min={1.35}
                  max={1.9}
                  step={0.01}
                  bind:value={theme.typography.leading}
                />
              {:else if tab === '문구'}
                <div class="row">
                  <button aria-pressed={locale === 'ko'} onclick={() => (locale = 'ko')}>
                    한국어
                  </button><button aria-pressed={locale === 'en'} onclick={() => (locale = 'en')}>
                    English
                  </button>
                </div>
                {#each Object.entries(words) as [k, [label, limit]]}
                  <label>
                    {label}<span>{[...(theme.copy[locale][k] ?? '')].length} / {limit}</span>
                    <input
                      value={theme.copy[locale][k] ?? ''}
                      placeholder="기본 문구 사용"
                      oninput={(e) => (theme.copy[locale][k] = e.target.value || null)}
                    />
                  </label>
                {/each}
              {:else}
                <strong>선택한 저장 버전</strong>
                <a class="download" href={root + '/' + base + '/export'} download>
                  theme.tar 내보내기 ↓
                </a>
                {@render drop('archive', 'theme.tar 놓기 또는 가져오기', '.tar')}
                <small>theme.toml과 assets/ 파일이 든 비압축 tar 묶음을 사용합니다.</small>
              {/if}
            </div>
          </fieldset>
        </div>
        <div class="foot">
          {#if notice}<div role="status" class={{ low: failed }}>{notice}</div>{/if}
          {#if pending}
            <div class="row">
              <button
                onclick={() => {
                  pending = null
                  notice = ''
                }}
                disabled={busy}
              >
                취소
              </button><button class="solid" disabled={busy} onclick={() => task(reauth)}>
                다시 인증
              </button>
            </div>
          {:else}
            {#if reason}<div class="low">{reason}</div>{/if}
            <div class="row">
              <button class="solid" disabled={busy || !!reason} onclick={() => task(save)}>
                새 초안 저장
              </button>
              <button disabled={busy || dirty || version?.active} onclick={() => apply('publish')}>
                {version?.active && !dirty ? '게시 중' : '게시'}
              </button>
            </div>
            <div class="row minor">
              <button
                disabled={busy || !themes.some((t) => t.previous)}
                onclick={() => apply('rollback')}
              >
                ↶ 직전으로 되돌리기
              </button>
              <button
                disabled={busy || themes.some((t) => t.active && t.id === 'default')}
                onclick={() => apply('reset')}
              >
                기본으로 복귀
              </button>
            </div>
          {/if}
        </div>
      </div>
      <Preview
        {theme}
        bind:mode
        bind:locale
        image={theme.background.kind === 'image' ? image : null}
      />
    </div>
  {:else}
    <p>{notice || '테마를 불러오는 중…'}</p>
  {/if}
</div>

<style>
  .studio {
    background: white;
    font:
      14px/1.5 system-ui,
      sans-serif;
    color: #192945;
    --border: #dce3ef;
  }
  .head,
  .head b,
  .row,
  nav,
  .color {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head {
    height: 64px;
    padding: 0 28px;
    border-bottom: 1px solid var(--border);
  }
  .head b {
    color: var(--accent);
    font-size: 22px;
    letter-spacing: -0.04em;
  }
  .head h1 {
    font-size: 17px;
    margin-left: 10px;
    border-left: 1px solid var(--border);
    padding-left: 18px;
  }
  a {
    margin: 0 0 0 auto;
    color: #435577;
    text-decoration: none;
    font-weight: 600;
    font-size: 14px;
  }
  .desk {
    display: grid;
    grid-template-columns: 408px minmax(0, 1fr);
    height: calc(100svh - 64px);
  }
  .rail {
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .scroll {
    overflow: auto;
    flex: 1;
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  .library,
  .fields,
  .foot {
    padding: 22px 24px;
    display: grid;
    gap: 18px;
    grid-template-columns: minmax(0, 1fr);
  }
  .library {
    gap: 12px;
    padding-bottom: 12px;
  }
  label {
    font-weight: 600;
  }
  input:not([type='checkbox']),
  select {
    margin: 6px 0 0;
    padding: 10px 12px;
    background: white;
    font: 500 14px system-ui;
    color: var(--text);
    border: 1px solid #cdd7e7;
    border-radius: 9px;
    width: 100%;
  }
  select {
    margin: 0;
    cursor: pointer;
    font-weight: 650;
  }
  button {
    background: white;
    color: #415273;
    border: 1px solid var(--border);
    font: 600 14px system-ui;
    padding: 9px 7px;
    border-radius: 9px;
  }
  button:hover,
  button[aria-pressed='true'] {
    background: #edf3ff;
    color: var(--accent);
    filter: none;
  }
  button:disabled {
    cursor: default;
    opacity: 0.48;
  }
  .library button {
    font-size: 13px;
    padding: 7px 5px;
  }
  .library button:first-child {
    min-width: 106px;
  }
  nav {
    padding: 0 20px;
    gap: 0;
    border-bottom: 1px solid var(--border);
    position: sticky;
    top: 0;
    z-index: 1;
    background: white;
  }
  nav button {
    padding: 13px 6px;
    width: auto;
    flex: 1 0 auto;
    border-radius: 0;
    border: none;
    color: #526686;
    border-bottom: 3px solid transparent;
  }
  nav button[aria-pressed='true'] {
    background: white;
    border-color: var(--accent);
  }
  .foot {
    border-top: 1px solid var(--border);
    padding: 16px 24px 10px;
    gap: 8px;
    background: white;
    box-shadow: 0 -6px 14px #121b3605;
    color: var(--accent);
    font-size: 13px;
    z-index: 2;
  }
  .solid {
    background: var(--accent);
    color: white;
    border-color: var(--accent);
  }
  .solid:hover {
    background: #193fa8;
    color: white;
  }
  .minor button {
    font-size: 13px;
    border: 0;
    padding: 6px 0;
  }
  span {
    float: right;
    font-weight: 500;
    color: #516685;
  }
  .low {
    color: #b42233;
    font-weight: 650;
  }
  input[type='checkbox'] {
    width: 17px;
    height: 17px;
    vertical-align: middle;
    margin: 0;
    accent-color: var(--accent);
  }
  .color input[type='color'] {
    width: 56px;
    height: 42px;
    padding: 1px 3px;
    margin: 0;
    cursor: pointer;
  }
  .color span {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }
  code {
    color: #596986;
    font-size: 13px;
  }
  .drop,
  .download {
    text-align: center;
    position: relative;
    background: #f3f7ff;
    color: var(--accent);
    border: 1px dashed #97afe3;
    border-radius: 10px;
    padding: 24px 12px;
    cursor: pointer;
    margin: 0;
  }
  .drop input[type='file'] {
    position: absolute;
    inset: 0;
    height: 100%;
    opacity: 0;
    margin: 0;
    cursor: pointer;
  }
  .drop:focus-within {
    outline: 3px solid var(--accent);
  }
  small {
    color: #4d617f;
    font-size: 13px;
  }
  @media (max-width: 850px) {
    .head {
      height: 54px;
      padding: 0 15px;
    }
    .desk {
      display: flex;
      flex-direction: column-reverse;
      height: auto;
    }
    .rail {
      border-top: 1px solid var(--border);
    }
    .scroll {
      overflow: visible;
    }
    nav {
      padding: 0 8px;
    }
    nav button {
      font-size: 13px;
      padding: 12px 4px;
    }
    .foot {
      position: static;
      bottom: 0;
      padding: 10px 15px 5px;
    }
    .library,
    .fields {
      padding: 16px;
    }
  }
</style>
