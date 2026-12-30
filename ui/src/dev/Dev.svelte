<script>
  import Preview from '../Preview.svelte'
  // 기본 테마와 examples/themes 를 서버의 테마 해석 결과 그대로 담은 파일.
  // 테마를 고치면 TKID_UPDATE_DEV=1 cargo test dev_preview_themes 로 다시 만든다.
  import themes from '../../dev/themes.json'

  const assets = import.meta.glob('../../../examples/themes/*/assets/*', {
    query: '?url',
    import: 'default',
    eager: true,
  })
  const params = new URLSearchParams(location.search)
  let id = $state(themes[params.get('theme')] ? params.get('theme') : 'default')
  let mode = $state(matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
  let locale = $state(navigator.language.startsWith('en') ? 'en' : 'ko')
  let image = $state(null)
  const theme = $derived(themes[id])

  $effect(() => {
    const name = theme.background.kind === 'image' ? theme.background.image : null
    const url = name && assets[`../../../examples/themes/${id}/assets/${name}`]
    let live = true
    image = null
    if (url)
      fetch(url)
        .then((r) => r.blob())
        .then(createImageBitmap)
        .then((bitmap) => (live ? (image = bitmap) : bitmap.close()))
        .catch(() => {})
    history.replaceState(null, '', id === 'default' ? location.pathname : '?theme=' + id)
    return () => (live = false)
  })
</script>

<div class="dev">
  <header>
    <strong>tkid 화면 미리보기</strong>
    <span>개발용 · 가짜 데이터 · ui/src 의 CSS·Svelte 를 저장하면 바로 바뀝니다</span>
    <select aria-label="테마" bind:value={id}>
      {#each Object.keys(themes) as k}<option value={k}>{themes[k].name} ({k})</option>{/each}
    </select>
  </header>
  {#key id}<Preview {theme} bind:mode bind:locale {image} />{/key}
</div>

<style>
  .dev {
    display: flex;
    flex-direction: column;
    height: 100svh;
  }
  .dev :global(.preview) {
    flex: 1;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 24px;
    font: 14px system-ui;
    color: #425375;
    background: #fff;
    border-bottom: 1px solid #dbe2ef;
  }
  header span {
    flex: 1;
    color: #6b7a96;
  }
  select {
    font: 600 14px system-ui;
    color: #425375;
    height: 36px;
    padding: 0 10px;
    border: 1px solid #dbe2ef;
    border-radius: 10px;
    background: #fff;
    width: auto;
  }
</style>
