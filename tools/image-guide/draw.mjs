// Executed in Chromium. All artwork is drawn here in canvas coordinates.
export async function draw({ kind, source, placement, rows, safe, x, y, examples }) {
  const canvas = document.createElement('canvas')
  const [w, h] = source || [1200, 1000]
  canvas.width = w
  canvas.height = h
  const c = canvas.getContext('2d')
  const ink = '#172e46',
    paper = '#f5f8fb',
    white = '#ffffff',
    mint = '#73f1c0',
    gold = '#ffe399'
  function rect(x, y, w, h, color) {
    c.fillStyle = color
    c.fillRect(x, y, w, h)
  }
  function line(x, y, X, Y, color, width = 2) {
    c.strokeStyle = color
    c.lineWidth = width
    c.beginPath()
    c.moveTo(x, y)
    c.lineTo(X, Y)
    c.stroke()
  }
  function label(str, x, y, size, color = ink, align = 'center', weight = 600) {
    c.font = weight + ' ' + size + 'px system-ui,sans-serif'
    c.textAlign = align
    c.textBaseline = 'middle'
    c.fillStyle = color
    c.fillText(str, x, y)
  }
  if (kind === 'grid') {
    rect(0, 0, w, h, '#18334f')
    for (let i = 0; i < 10; i++)
      for (let j = 0; j < 10; j++) {
        const a = (w * i) / 10,
          b = (h * j) / 10
        if ((i + j) % 2 === 0) rect(a, b, w / 10, h / 10, '#20405e')
        line(a, b, a + w / 10, b, '#6485a0')
        line(a, b, a, b + h / 10, '#6485a0')
        line(a - 7, b, a + 7, b, white, 3)
        line(a, b - 7, a, b + 7, white, 3)
        label(i * 10 + ' · ' + j * 10, a + 13, b + 25, 24, '#c7dfed', 'left')
      }
    line(w / 2, 0, w / 2, h, mint, 4)
    line(0, h / 2, w, h / 2, mint, 4)
    c.strokeStyle = mint
    c.beginPath()
    c.arc(w / 2, h / 2, 45, 0, Math.PI * 2)
    c.stroke()
    for (const i of [0, 1])
      for (const j of [0, 1]) {
        const a = i * w,
          b = j * h
        rect(a, b, i ? -100 : 100, j ? -10 : 10, gold)
        rect(a, b, i ? -10 : 10, j ? -100 : 100, gold)
        label((j ? 'B' : 'T') + (i ? 'R' : 'L'), a + (i ? -49 : 49), b + (j ? -48 : 68), 36, gold)
      }
  }
  if (kind === 'map') {
    const split = placement === 'split'
    const W = 960,
      H = (W * h) / w,
      left = 80,
      top = 150
    canvas.width = 1490
    canvas.height = top + H + 78
    rect(0, 0, canvas.width, canvas.height, paper)
    label(
      'tkid   /   ' + placement.toUpperCase() + '      ' + w + ' × ' + h,
      38,
      42,
      35,
      ink,
      'left',
      750,
    )
    label(
      'cover   ·   align center   ·   mobile ' +
        (split ? 'top' : 'center') +
        '   ·   login   ·   motion off',
      40,
      88,
      23,
      ink,
      'left',
      400,
    )
    const box = ([x, y, w, h]) => [
      left + (x * W) / 100,
      top + (y * H) / 100,
      (w * W) / 100,
      (h * H) / 100,
    ]
    rect(left, top, W, H, white)
    for (let n = 0; n <= 100; n += 10) {
      const a = left + (n * W) / 100,
        b = top + (n * H) / 100
      line(a, top, a, top + H, '#dbe4eb')
      line(left, b, left + W, b, '#dbe4eb')
      label(n + '%', a, top + H + 29, 18)
      label(n + '%', left - 12, b, 18, ink, 'right')
    }
    const swatch = 1092
    function hatch(rects) {
      c.save()
      c.beginPath()
      for (const r of rects) c.rect(...r)
      c.clip()
      rect(0, 0, canvas.width, canvas.height, '#f5e7e4')
      for (let i = -canvas.height; i < canvas.width; i += 14)
        line(i, canvas.height, i + canvas.height, 0, '#c57868', 2)
      c.restore()
    }
    hatch(rows.filter((r) => r.mask).map((r) => box(r.mask)))
    for (const zone of safe) {
      const [a, b, width, height] = box(zone)
      rect(a, b, width, height, mint)
      label('SAFE', a + width / 2, b + height / 2, 22)
    }
    label('보이는 범위  /  Visible crop', swatch, top + 5, 24, ink, 'left')
    const devices = [
      [0, '#ad3c92', '375 · 390 · 430 (폰)'],
      [3, '#ce6209', '768 × 1024'],
      [4, '#004fbe', '1024 × 768'],
      [5, '#00828b', '1280 × 800 · 1440 × 900'],
      [7, '#5241aa', '1920 × 1080'],
    ]
    // Coincident edges are shared. Paint widest first, then the inner limits.
    for (const [index, color] of devices.toReversed()) {
      c.lineWidth = 5
      c.strokeStyle = color
      c.strokeRect(...box(rows[index].crop))
    }
    devices.forEach(([, color, name], i) => {
      const y = top + 64 + i * 48
      line(swatch, y, swatch + 40, y, color, 6)
      label(name, swatch + 59, y, 21, ink, 'left', 500)
    })
    hatch([[swatch, top + 305, 42, 28]])
    label('카드에 가림  /  Card', swatch + 59, top + 318, 22, ink, 'left')
    rect(swatch, top + 360, 42, 28, mint)
    label('추천 영역  /  Safe', swatch + 59, top + 373, 22, ink, 'left')
    label(split ? 'X  20–80%' : 'X  40–60%', swatch + 59, top + 429, 24, ink, 'left')
    label(split ? 'Y  30–48%' : 'Y  3–11%  /  89–97%', swatch + 59, top + 471, 24, ink, 'left')
    label('원본 왼쪽 위가 (0, 0)', swatch, top + 544, 21, ink, 'left', 400)
    label('X →     Y ↓', swatch, top + 579, 20, ink, 'left', 400)
  }
  if (kind === 'landscape') {
    // Original night scene. Only the moon position varies.
    const sky = c.createLinearGradient(0, 0, 0, h)
    sky.addColorStop(0, '#101e47')
    sky.addColorStop(0.62, '#477d97')
    sky.addColorStop(0.86, '#ffb18c')
    sky.addColorStop(1, '#e1786e')
    rect(0, 0, w, h, sky)
    for (let i = 1; i < 175; i++) {
      const a = (i * 1193) % w,
        b = (i * i * 71) % 610
      const s = i % 6 === 0 ? 5 : 2
      line(a - s, b, a + s, b, '#f4ece2aa', 1.6)
      line(a, b - s, a, b + s, '#f4ece2aa', 1.6)
    }
    const mx = (w * x) / 100,
      my = (h * y) / 100
    const glow = c.createRadialGradient(mx, my, 30, mx, my, 140)
    glow.addColorStop(0, '#ffe89f66')
    glow.addColorStop(1, '#ffe89f00')
    rect(mx - 140, my - 140, 280, 280, glow)
    c.fillStyle = gold
    c.beginPath()
    c.arc(mx, my, 31, 0, 2 * Math.PI)
    c.fill()
    for (const [i, color] of ['#915e7b', '#564d78', '#26385c', '#132744'].entries()) {
      c.fillStyle = color
      c.beginPath()
      c.moveTo(0, h)
      for (let j = 0; j <= 24; j++) {
        c.lineTo(
          (j * w) / 24,
          810 + 64 * i + 50 * Math.sin(i * 12 + j * 0.83) + 27 * Math.cos(j * 3 + i),
        )
      }
      c.lineTo(w, h)
      c.fill()
    }
  }
  if (kind === 'examples') {
    const load = async (data) => {
      const im = new Image()
      im.src = 'data:image/png;base64,' + data
      await im.decode()
      return im
    }
    rect(0, 0, w, h, paper)
    label('center    /    1920 × 1080   →   375 × 812', 24, 40, 28, ink, 'left', 750)
    for (const [i, { image, shot }] of examples.entries()) {
      const a = i * 394 + 26
      label(
        ['보임   (50%, 8%)', '카드 뒤   (50%, 50%)', '잘림   (20%, 8%)'][i],
        a,
        101,
        26,
        i ? '#ac4836' : '#00664d',
        'left',
      )
      c.drawImage(await load(image), a, 132, 360, 202.5)
      c.lineWidth = 2
      c.strokeStyle = mint
      const visible = (202.5 * 375) / 812
      c.strokeRect(a + 180 - visible / 2, 133, visible, 200.5)
      c.drawImage(await load(shot), a + 36, 354, 288, 624)
    }
  }
  return canvas.toDataURL().split(',')[1]
}
