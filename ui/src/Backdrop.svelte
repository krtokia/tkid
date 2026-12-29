<script>
  let { motion, image } = $props()
  let backdrop = $state()
  let canvas = $state()
  let art = $state()
  let visible = $state(false)
  let hidden = $state(document.hidden)
  const media = matchMedia('(prefers-reduced-motion: reduce)')
  let reduced = $state(media.matches)
  const paused = $derived(hidden || !visible)

  $effect(() => {
    const changed = () => (reduced = media.matches)
    media.addEventListener('change', changed)
    const observer = new IntersectionObserver(([entry]) => (visible = entry.isIntersecting))
    observer.observe(backdrop)
    return () => {
      media.removeEventListener('change', changed)
      observer.disconnect()
    }
  })

  // Uploaded previews use only server-decoded pixels. No data/blob URLs.
  $effect(() => {
    if (art && image) art.getContext('2d').drawImage(image, 0, 0)
  })

  $effect(() => {
    if (!canvas || paused || reduced) return
    const node = canvas
    const ctx = node.getContext('2d')
    const speed = motion.speed / 100
    const power = motion.intensity / 100
    const stars = Array.from({ length: Math.ceil(24 + 48 * power) }, (_, i) => ({
      x: Math.random(),
      y: Math.random(),
      depth: Math.random() + 0.4,
      color: ['#fff', '#9affff', '#ffb3ff', '#ffffbc'][i % 4],
    }))
    const resize = new ResizeObserver(() => {
      node.width = Math.min(1440, node.clientWidth)
      node.height = Math.min(1200, node.clientHeight)
    })
    resize.observe(node)
    let frame
    function paint(time) {
      const t = time * 0.001 * speed
      const { width: w, height: h } = node
      ctx.clearRect(0, 0, w, h)
      for (const [i, s] of stars.entries()) {
        const x = s.x * w + Math.sin(t * s.depth + i) * 14
        const y = h - ((s.y * h + t * s.depth * 30) % h)
        const glow = 0.65 + 0.35 * Math.sin(i + t * 3)
        const radius = s.depth * (1 + power) * glow
        ctx.fillStyle = s.color
        ctx.globalAlpha = glow
        ctx.beginPath()
        ctx.arc(x, y, radius, 0, Math.PI * 2)
        ctx.fill()
        if (i % 4 === 0) {
          ctx.fillRect(x - radius * 3, y - 0.5, radius * 6, 1)
          ctx.fillRect(x - 0.5, y - radius * 3, 1, radius * 6)
        }
      }
      frame = requestAnimationFrame(paint)
    }
    frame = requestAnimationFrame(paint)
    return () => {
      resize.disconnect()
      cancelAnimationFrame(frame)
    }
  })
</script>

<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />
<div
  class={['backdrop', { paused, hiddenTab: hidden }]}
  data-sky={motion.background}
  bind:this={backdrop}
  aria-hidden="true"
>
  <div class="art">
    {#if image}<canvas bind:this={art} width={image.width} height={image.height}></canvas>{/if}
  </div>
  <div class="lights"></div>
  {#if motion.background === 'particles' && !reduced}<canvas bind:this={canvas}></canvas>{/if}
</div>
