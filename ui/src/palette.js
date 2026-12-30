export const colors = {
  background: '배경',
  surface: '카드',
  text: '본문',
  accent: '강조',
  error: '오류',
  focus: '포커스',
}
// mark(포인트)는 선택 항목이다. 비어 있으면 강조색을 쓴다.
export const limits = { text: 4.5, accent: 4.5, error: 4.5, focus: 3, mark: 3 }

function luminance(hex) {
  const [r, g, b] = hex
    .slice(1)
    .match(/../g)
    .map((pair) => {
      const x = parseInt(pair, 16) / 255
      return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4
    })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

export function ratio(p, key) {
  const x = luminance(p.surface) + 0.05,
    y = luminance(p[key] ?? p.accent) + 0.05
  return Math.max(x, y) / Math.min(x, y)
}

// Only values from native pickers, bounded controls and server-checked manifests.
// This stylesheet is local to the editor preview. No style attributes or URLs.
export function previewStyle(rule, theme, mode, scale, height) {
  const p = theme.colors[mode],
    f = theme.typography,
    l = theme.layout,
    b = theme.background
  const props = {
    ...p,
    mark: p.mark ?? p.accent,
    'button-text': luminance(p.accent) > 0.179 ? '#000' : '#fff',
    line: 'color-mix(in srgb,var(--text) 15%,var(--surface))',
    muted: 'var(--text)',
    'control-radius': 'min(.75rem,var(--radius))',
    art:
      b.kind === 'gradient'
        ? 'linear-gradient(135deg,var(--background),color-mix(in srgb,var(--accent) 24%,var(--background)))'
        : 'none',
    align: b.align,
    fit: b.fit,
    overlay: b.overlay + '%',
    size: f.size + 'px',
    weight: f.weight,
    leading: f.leading,
    font: f.font === 'system' ? 'system-ui,sans-serif' : 'PreviewFont,system-ui,sans-serif',
    width: l.width + 'px',
    padding: 'min(' + l.padding + 'px,6cqw)',
    radius: l.radius + 'px',
    power: theme.motion.intensity / 100,
    tempo: 100 / theme.motion.speed,
    'frame-height': height + 'px',
  }
  for (const [k, v] of Object.entries(props)) rule.setProperty('--' + k, v)
  rule.zoom = scale
}
