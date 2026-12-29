<script>
  import App from './App.svelte'
  import { previewStyle } from './palette.js'
  import { onDestroy } from 'svelte'
  let { theme, mode = $bindable(), locale = $bindable(), image } = $props()
  let screen = $state('login'),
    phone = $state(true),
    phase = $state(''),
    run = $state(0)
  let width = $state(0),
    height = $state(0)
  let timers = []
  const sheet = new CSSStyleSheet()
  sheet.insertRule('.viewport {}')
  document.adoptedStyleSheets.push(sheet)
  const screens = {
    login: '로그인',
    enroll: '등록',
    consent: '동의',
    error: '오류',
    account: '계정',
  }
  const h = $derived(phone ? 812 : 760)
  $effect(() => {
    const scale = Math.min(1, (width || 1) / (phone ? 375 : 1120), (height || 1) / h)
    previewStyle(sheet.cssRules[0].style, theme, mode, scale, h)
  })
  function stop() {
    timers.forEach(clearTimeout)
    timers = []
    phase = ''
  }
  function replay() {
    stop()
    run++
    if (screen === 'login' || screen === 'enroll') {
      timers = [
        setTimeout(() => (phase = 'press'), 800),
        setTimeout(() => (phase = 'waiting'), 950),
        setTimeout(() => (phase = 'success'), 2250),
        setTimeout(stop, 3750),
      ]
    }
  }
  onDestroy(() => {
    stop()
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet)
  })
</script>

<div class="preview">
  <div class="bar">
    <select aria-label="미리 볼 화면" bind:value={screen} onchange={stop}>
      {#each Object.entries(screens) as [k, v]}<option value={k}>{v}</option>{/each}
    </select>
    <div class="pair">
      <button aria-pressed={mode === 'light'} onclick={() => (mode = 'light')}>밝게</button>
      <button aria-pressed={mode === 'dark'} onclick={() => (mode = 'dark')}>어둡게</button>
    </div>
    <div class="pair">
      <button aria-pressed={phone} onclick={() => (phone = true)}>폰</button>
      <button aria-pressed={!phone} onclick={() => (phone = false)}>데스크톱</button>
    </div>
    <button class="again" onclick={replay}>
      <svg
        width="16"
        height="16"
        viewBox="0 0 24 24"
        stroke="currentColor"
        fill="none"
        stroke-width="2"
      >
        <path d="M3 4v6h6M4 10a8 8 0 1 1 1 7" />
      </svg> 다시 재생
    </button>
  </div>
  <div class="space" bind:clientWidth={width} bind:clientHeight={height}>
    <div class={['viewport', { phone }]}>
      {#key run}<App demo={{ theme, locale, screen, image }} {phase} />{/key}
    </div>
  </div>
  <div class="caption">
    미리보기 · {screens[screen]} · {phone ? '375 × 812' : '1120 × 760'}
    <button onclick={() => (locale = locale === 'ko' ? 'en' : 'ko')}>
      {locale === 'ko' ? '한국어' : 'English'}
    </button>
  </div>
</div>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 20px;
    padding: 20px 24px 12px;
    background:
      radial-gradient(#d7deea 0.9px, transparent 1px) 0 0 / 16px 16px,
      #eef2f8;
  }
  .bar,
  .pair,
  .caption,
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .bar {
    gap: 12px;
    flex-wrap: wrap;
  }
  .pair,
  select,
  .again {
    background: #fff;
    border: 1px solid #dbe2ef;
    border-radius: 12px;
    padding: 3px;
    box-shadow: 0 2px 5px #10275508;
  }
  .pair {
    gap: 0;
  }
  button,
  select {
    font: 600 14px system-ui;
    color: #425375;
    cursor: pointer;
    width: auto;
  }
  button {
    background: transparent;
    padding: 7px 13px;
    border-radius: 9px;
  }
  button[aria-pressed='true'] {
    color: #204dbf;
    background: #e9efff;
  }
  button:hover {
    background: #edf2fc;
  }
  select,
  .again {
    height: 42px;
    padding: 0 14px;
  }
  .again,
  .caption button {
    color: var(--accent);
  }
  .space {
    display: grid;
    place-items: center;
    flex: 1;
    min-height: 0;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
  }
  .viewport {
    width: 1120px;
    height: var(--frame-height);
    border-radius: 16px;
    overflow: auto;
    box-shadow:
      0 16px 46px #20356229,
      0 0 0 1px #1627461c;
    background: var(--background);
  }
  .phone {
    width: 375px;
    border-radius: 36px;
    box-shadow:
      0 16px 52px #20356233,
      0 0 0 6px #26334d;
  }
  .viewport :global(.scene) {
    min-height: var(--frame-height);
  }
  .phone :global(.scene.split) {
    padding-top: calc(var(--frame-height) * 0.18);
  }
  .phone :global(.split .backdrop) {
    height: calc(var(--frame-height) * 0.34);
  }
  .caption {
    font-size: 13px;
    color: #51617f;
  }
  .caption button {
    padding: 3px 8px;
    font-size: 13px;
  }
  @media (max-width: 850px) {
    .preview {
      height: min(80svh, 730px);
      min-height: 500px;
      padding: 12px;
      gap: 14px;
    }
    .bar {
      gap: 5px;
    }
    button,
    select {
      font-size: 12px;
      padding: 7px;
    }
    .again,
    select {
      height: 38px;
    }
  }
</style>
