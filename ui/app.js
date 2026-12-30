'use strict'
const $ = (id) => document.getElementById(id)
const invoke = (name, args) => window.__TAURI__.core.invoke(name, args)
const act = (op, args = {}) => invoke('action', { request: { op, ...args } })
const audio = $('sound')
let page = 'Library',
  selected,
  group = '',
  tab = 'Transcript',
  settings,
  calendar = 'gregory'
let all = [],
  filtered = [],
  matches = new Map(),
  mode = 0,
  count = 0,
  session = false,
  revision = 0,
  lastSource = ''
let key = '',
  api,
  peaks = [],
  timer,
  searchTimer,
  currentAudio,
  audioJob = 0
const esc = (s) =>
  String(s ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  )
const clips = (n) => n + (n === 1 ? ' clip' : ' clips')
const clock = (seconds) =>
  [Math.floor(seconds / 60), Math.floor(seconds % 60)].map((n) => String(n).padStart(2, '0')).join(':')
const date = (e) =>
  new Date(e.date).toLocaleDateString('en-US', {
    calendar,
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })
const day = (e) => e.date.slice(0, 10)
const title = (e) => e.person || e.app
const button = (id, text) => '<button id="' + id + '" type="button">' + text + '</button>'
const on = (id, callback) => ($(id).onclick = callback)
const hint = (text) => '<p class="hint">' + esc(text) + '</p>'
const empty = (heading, copy) =>
  '<div class="empty"><svg aria-hidden="true"><use href="#mark"/></svg><h2>' +
  esc(heading) +
  '</h2><p>' +
  esc(copy) +
  '</p></div>'

function message(text, delay = 6000) {
  clearTimeout(timer)
  $('message').textContent = String(text)
  $('message').hidden = false
  timer = setTimeout(() => ($('message').hidden = true), delay)
}
window.onunhandledrejection = (event) => message(event.reason)
for (let i = 0; i < 78; i++) {
  const bar = document.createElement('i')
  bar.style.height =
    7 +
    55 * Math.abs(Math.sin(i * 0.18) * Math.cos(0.086 * i)) * (0.4 + 0.6 * Math.sin(i * 4.7) ** 2) +
    '%'
  document.querySelector('.field').append(bar)
}

function modal(heading, fields, submit, save) {
  $('heading').textContent = heading
  $('fields').innerHTML = fields + '<p role="alert" id="formError"></p>'
  $('submit').textContent = submit
  $('submit').disabled = false
  $('modal').showModal()
  $('form').onsubmit = async (event) => {
    event.preventDefault()
    const label = $('submit').textContent
    $('submit').disabled = true
    $('submit').textContent = 'Working…'
    $('formError').textContent = ''
    try {
      await save()
      $('modal').close()
    } catch (e) {
      $('formError').textContent = String(e)
    } finally {
      $('submit').disabled = false
      $('submit').textContent = label
    }
  }
}
document.querySelectorAll('.close').forEach(
  (b) =>
    (b.onclick = () => {
      if (!$('submit').disabled) $('modal').close()
    }),
)
$('modal').oncancel = (e) => {
  if ($('submit').disabled) e.preventDefault()
}
$('modal').onclose = () => {
  $('fields').replaceChildren()
  $('form').onsubmit = null
}

async function syncStatus() {
  const s = await invoke('status')
  mode = s.mode
  if (s.error) message(s.error, 14000)
  if (!session) {
    $('welcome').textContent = s.exists ? 'Unlock archive' : 'Create your archive'
    $('intro').textContent = s.exists
      ? 'Enter your passphrase to access recordings on this computer.'
      : 'Choose at least 12 characters to protect your recordings and notes.'
    $('again').hidden = s.exists
    $('confirm').required = !s.exists
    $('enter').textContent = s.exists ? 'Unlock' : 'Create encrypted archive'
    $('enter').disabled = false
    return
  }
  if (!s.usage) return
  if (mode === 1 && !audio.paused) audio.pause()
  $('size').textContent = clips(s.usage[0]) + ' · ' + (s.usage[1] / 1e6).toFixed(1) + ' MB'
  $('mode').textContent = $('status').textContent = ['Idle', 'Recording', 'Paused', 'Saving…'][mode]
  $('status').classList.toggle('live', mode === 1)
  $('transport').hidden = !mode
  $('record').hidden = !!mode
  $('pause').textContent = mode === 2 ? 'Resume' : 'Pause'
  $('pause').disabled = $('stop').disabled = mode === 3
  $('lockBtn').disabled = !!mode
  if (count !== s.usage[0]) {
    count = s.usage[0]
    await load()
  }
}
$('unlock').onsubmit = async (e) => {
  e.preventDefault()
  if ($('confirm').required && $('password').value !== $('confirm').value)
    return message('Passphrases do not match')
  $('enter').disabled = true
  try {
    await act('unlock', { password: $('password').value })
    $('unlock').reset()
    session = true
    settings = await act('settings')
    $('gate').hidden = true
    $('workspace').hidden = false
    await load()
    await syncStatus()
    setInterval(() => syncStatus().catch(message), 1500)
  } finally {
    $('enter').disabled = false
  }
}
on('lockBtn', async () => {
  await act('lock')
  key = ''
  session = false
  api = null
  clearAudio()
  $('workspace').hidden = true
  location.reload()
})
for (const cmd of ['pause', 'stop'])
  on(cmd, async () => {
    await invoke('control', { cmd })
    await syncStatus()
  })
const contacts = () =>
  [...new Set([...Object.keys(settings.profiles), ...all.map((e) => e.person).filter(Boolean)])].sort()
const contactField = (name) =>
  '<label>Contact name<input id="person" list="contacts" dir="auto" maxlength="120" value="' +
  esc(name) +
  '" placeholder="Optional"></label><datalist id="contacts">' +
  contacts()
    .map((n) => '<option value="' + esc(n) + '"></option>')
    .join('') +
  '</datalist>'
on('record', async () => {
  const apps = await act('apps')
  const filtered = settings.excluded.length > 0
  modal(
    'Record playback',
    '<label>Audio source<select id="source"><option value="">' +
      (filtered ? 'Active apps except exclusions' : 'All apps on default output') +
      '</option>' +
      apps
        .filter((n) => !settings.excluded.includes(n))
        .map((n) => '<option>' + esc(n) + '</option>')
        .join('') +
      '</select></label>' +
      contactField('') +
      hint(
        'Playback only. Notify everyone and obtain any required consent. Other apps can include private audio.',
      ) +
      (filtered
        ? hint(
            'Excluded: ' +
              settings.excluded.join(', ') +
              '. Only eligible apps already playing when capture starts can join the mix.',
          )
        : ''),
    'Start recording',
    async () => {
      clearAudio()
      lastSource = $('source').value
      await act('record', { app: lastSource, person: $('person').value.trim() })
      await syncStatus()
    },
  )
  if (apps.includes(lastSource) && !settings.excluded.includes(lastSource))
    $('source').value = lastSource
})
on('import', () =>
  modal(
    'Import a WAV',
    contactField('') +
      hint(
        'Select a 16-bit PCM WAV up to one hour. Creates encrypted five-minute clips. The original remains in place.',
      ),
    'Choose WAV',
    async () => {
      const id = await act('import', { person: $('person').value.trim() })
      if (id) {
        reset('Library')
        selected = id
        await load()
        message('Recording imported')
      }
    },
  ),
)
on('settings', async () => {
  const apps = await act('apps')
  modal(
    'Settings',
    '<label>Excluded apps · one name per line<textarea id="exclude" dir="auto">' +
      esc(settings.excluded.join('\n')) +
      '</textarea></label>' +
      '<select aria-label="Add app exclusion" id="addApp"><option value="">Add running app…</option>' +
      apps.map((n) => '<option>' + esc(n) + '</option>').join('') +
      '</select>' +
      hint(
        'Exclusions apply to desktop capture. With exclusions, only active apps selected at the start are included.',
      ) +
      '<label>Stop recording at MB · 0 for no limit<input id="limit" type="number" min="0" max="10000000" required value="' +
      settings.limit_mb +
      '"></label>' +
      hint('Checked after saving a clip. No recordings are automatically deleted.') +
      '<label>OpenAI API key · optional<input id="key" type="password" autocomplete="off" placeholder="Only kept until lock or quit"></label>' +
      hint(
        'Only the OpenAI button sends a transcript. Local speech, search and speaker models work without a key.',
      ) +
      button('apiToggle', '') +
      '<div id="apiInfo"></div>' +
      hint(
        'Read-only loopback access. Anyone with this token can read recordings until you disable access or lock. This switch takes effect immediately.',
      ),
    'Save settings',
    async () => {
      const next = {
        ...settings,
        excluded: [
          ...new Set(
            $('exclude')
              .value.split('\n')
              .map((s) => s.trim())
              .filter(Boolean),
          ),
        ],
        limit_mb: Number($('limit').value),
      }
      await act('configure', { settings: next })
      settings = next
      key = $('key').value.trim()
    },
  )
  $('key').value = key
  $('addApp').onchange = () => {
    if ($('addApp').value)
      $('exclude').value = [$('exclude').value, $('addApp').value].filter(Boolean).join('\n')
    $('addApp').value = ''
  }
  function apiStatus() {
    $('apiToggle').textContent = api ? 'Disable local API' : 'Enable local API'
    $('apiInfo').textContent = api ? api.url + '\nAuthorization: Bearer ' + api.token : ''
  }
  on('apiToggle', async () => {
    try {
      api = await act('api', { enabled: !api })
      apiStatus()
    } catch (e) {
      $('formError').textContent = e
    }
  })
  apiStatus()
})

async function load() {
  all = await act('search', { query: '' })
  count = all.length
  await filter()
}
async function filter() {
  const token = ++revision,
    query = $('query').value.trim()
  let rows = all
  if (query && $('kind').value === 'semantic') {
    message('Comparing meanings locally…', 60000)
    const ranked = await act('semantic', { query })
    if (token !== revision) return
    matches = new Map(ranked.map(([id, second]) => [id, second]))
    rows = ranked.map(([id]) => all.find((e) => e.id === id)).filter(Boolean)
    $('message').hidden = true
  } else {
    if (query) rows = await act('search', { query })
    if (token !== revision) return
    matches.clear()
    if (query) {
      const norm = (s) =>
        s
          .normalize('NFKD')
          .replace(/ك/g, 'ک')
          .replace(/[يى]/g, 'ی')
          .replace(/[ـً-ٟ]/g, '')
          .replace(/‌/g, ' ')
          .replace(/[۰-۹٠-٩]/g, (d) => String(d.charCodeAt(0) % 16))
          .toLowerCase()
      const terms = norm(query).trim().split(/\s+/)
      for (const row of rows) {
        const hit = row.lines.find((l) => terms.every((t) => norm(l.text).includes(t)))
        if (hit) matches.set(row.id, hit.second)
      }
    }
  }
  filtered = rows.filter((e) => !$('day').value || day(e) === $('day').value)
  render()
}
function reset(next) {
  revision++
  clearTimeout(searchTimer)
  $('query').placeholder = 'Search archive'
  page = next
  group = ''
  selected = null
  tab = 'Transcript'
  $('query').value = ''
  $('day').value = ''
  $('kind').value = 'words'
  matches.clear()
  filtered = all
}
document.querySelectorAll('nav button').forEach(
  (b) =>
    (b.onclick = () => {
      reset(b.dataset.page)
      render()
    }),
)
on('clear', () => {
  reset(page)
  render()
})
on('calendarBtn', () => {
  calendar = calendar === 'gregory' ? 'persian' : 'gregory'
  $('calendarBtn').textContent = calendar === 'gregory' ? 'Jalali' : 'Gregorian'
  render()
})
$('day').onchange = $('kind').onchange = () => filter()
$('query').oninput = () => {
  clearTimeout(searchTimer)
  if ($('kind').value === 'words' || !$('query').value) searchTimer = setTimeout(() => filter(), 220)
}
$('query').onkeydown = (e) => {
  if (e.key === 'Enter') {
    clearTimeout(searchTimer)
    filter()
  }
}
$('kind').addEventListener('change', () => {
  $('query').placeholder =
    $('kind').value === 'words'
      ? 'Search transcripts, contacts or apps'
      : 'Search by meaning · press Enter'
})
function openClip(id) {
  page = 'Library'
  selected = id
  tab = 'Transcript'
  render()
}
function render() {
  document
    .querySelectorAll('nav button')
    .forEach((b) => b.classList.toggle('active', b.dataset.page === page))
  $('page').textContent = page
  $('count').textContent = clips(filtered.length)
  $('items').replaceChildren()
  $('detail').replaceChildren()
  $('detail').scrollTop = 0
  if (page !== 'Library') return groups()
  if (!filtered.length) {
    clearAudio()
    $('detail').innerHTML = all.length
      ? empty('No matching clips', 'Change the date or try a shorter search.')
      : empty(
          'Your first recording',
          'Start a recording or import a WAV. Your timeline and Persian notes will appear here.',
        )
    return
  }
  if (!filtered.some((e) => e.id === selected)) selected = filtered[0].id
  for (const e of filtered) {
    const sec = matches.get(e.id)
    const preview = e.lines.find((l) => l.second === sec)?.text || e.summary || 'No speech detected'
    item(
      title(e),
      date(e) + ' · ' + e.date.slice(11, 16),
      clock(e.seconds),
      preview,
      e.id === selected,
      () => openClip(e.id),
    )
  }
  details(filtered.find((e) => e.id === selected))
}
function item(name, subtitle, tag, preview, active, click) {
  const b = document.createElement('button')
  b.className = 'item' + (active ? ' selected' : '')
  b.innerHTML =
    '<span class="meta">' +
    esc(subtitle) +
    '<span>' +
    esc(tag) +
    '</span></span><strong dir="auto">' +
    esc(name) +
    '</strong><p dir="auto">' +
    esc(preview) +
    '</p>'
  b.onclick = click
  $('items').append(b)
}
function exportNotes(entries) {
  modal(
    'Export plaintext',
    hint(
      'Save ' +
        clips(entries.length) +
        ', transcripts and follow-ups to an unencrypted Markdown file. Choose an Obsidian vault or a private folder.',
    ),
    'Choose folder',
    async () => {
      if (await act('export', { ids: entries.map((e) => e.id) })) message('Markdown saved')
    },
  )
}
function groups() {
  clearAudio()
  const byPerson = page === 'Contacts'
  const groups = new Map()
  if (byPerson && !$('query').value && !$('day').value)
    for (const name of contacts()) groups.set(name, [])
  for (const e of filtered) {
    const label = byPerson ? e.person : day(e)
    if (!label) continue
    if (!groups.has(label)) groups.set(label, [])
    groups.get(label).push(e)
  }
  if (!groups.has(group)) group = groups.keys().next().value
  if (!group) {
    $('detail').innerHTML = byPerson
      ? empty('No contacts yet', 'Choose Labels on a recording to assign a contact.')
      : empty('No daily notes', 'Record or import audio to create a digest.')
    return
  }
  for (const [name, list] of groups)
    item(
      byPerson ? name : date(list[0]),
      clips(list.length),
      clock(list.reduce((t, e) => t + e.seconds, 0)),
      byPerson
        ? settings.profiles[name] || 'Contact history'
        : list.reduce((t, e) => t + e.tasks.length, 0) + ' follow-ups',
      group === name,
      () => {
        group = name
        render()
      },
    )
  const list = groups.get(group)
  $('detail').innerHTML =
    '<div class="heading"><small>' +
    (byPerson ? 'CONTACT PROFILE' : 'DAILY DIGEST') +
    '</small><h2 dir="auto">' +
    esc(byPerson ? group : date(list[0])) +
    '</h2><p dir="auto">' +
    esc(
      byPerson
        ? settings.profiles[group] || ''
        : clips(list.length) + ' · ' + list.reduce((t, e) => t + e.tasks.length, 0) + ' follow-ups',
    ) +
    '</p></div><div class="row">' +
    (byPerson ? button('profile', 'Edit profile') : '') +
    button('export', 'Export Markdown') +
    '</div>'
  if (byPerson)
    on('profile', () =>
      modal(
        'Contact profile',
        '<label>' +
          esc(group) +
          '<textarea id="bio" dir="auto" placeholder="Phone, role, context">' +
          esc(settings.profiles[group]) +
          '</textarea></label>',
        'Save profile',
        async () => {
          const next = { ...settings, profiles: { ...settings.profiles, [group]: $('bio').value } }
          await act('configure', { settings: next })
          settings = next
          render()
        },
      ),
    )
  on('export', () => exportNotes(list))
  for (const e of list) {
    const el = document.createElement('article')
    el.className = 'digest'
    el.innerHTML =
      '<button>' +
      esc((byPerson ? date(e) : title(e)) + ' · ' + e.date.slice(11, 16)) +
      '</button><p class="prose" dir="auto">' +
      esc(e.summary || 'No speech detected') +
      '</p>' +
      e.tasks.map((t) => '<p dir="auto">' + esc(t) + '</p>').join('')
    el.querySelector('button').onclick = () => openClip(e.id)
    $('detail').append(el)
  }
}
function details(e) {
  const keep = currentAudio === e.id
  if (!keep) clearAudio()
  $('detail').innerHTML =
    '<div class="heading"><span class="meta">' +
    esc(date(e) + ' · ' + e.date.slice(11, 16) + ' · ' + e.app) +
    '</span><h2 dir="auto">' +
    esc(title(e)) +
    '</h2></div>' +
    '<div class="row">' +
    button('labels', 'Labels') +
    button('speakers', 'Speakers') +
    button('ai', 'OpenAI notes') +
    button('export', 'Export') +
    '</div>' +
    '<div class="player"><button id="play" aria-label="Play or pause">▶</button><div class="track"><canvas id="wave" width="700" height="100"></canvas><input id="seek" type="range" min="0" max="' +
    e.seconds +
    '" step=".1" value="0" aria-label="Playback position"></div><time id="elapsed"></time></div>' +
    '<div class="tabs">' +
    ['Transcript', 'Summary', 'Follow-ups']
      .map((name) => '<button class="' + (tab === name ? 'active' : '') + '">' + name + '</button>')
      .join('') +
    '</div><div id="body"></div>'
  document.querySelectorAll('.tabs button').forEach(
    (b) =>
      (b.onclick = () => {
        tab = b.textContent
        details(e)
      }),
  )
  const body = $('body')
  if (tab === 'Transcript') {
    if (!e.lines.length) body.textContent = 'No speech detected'
    for (const l of e.lines) {
      const b = document.createElement('button')
      b.className = 'line'
      b.dataset.sec = l.second
      b.innerHTML =
        '<time>' +
        clock(l.second) +
        '</time><span dir="auto"><b dir="auto">' +
        esc(l.speaker) +
        '</b>' +
        esc(l.text) +
        '</span>'
      b.onclick = () => playAt(l.second)
      body.append(b)
    }
  } else if (tab === 'Summary') {
    body.innerHTML = '<p class="prose" dir="auto">' + esc(e.summary || 'No speech detected') + '</p>'
  } else {
    body.innerHTML =
      hint('Check suggested actions against the recording.') +
      (e.tasks.length
        ? e.tasks.map((t) => '<p class="prose" dir="auto">' + esc(t) + '</p>').join('')
        : hint('No follow-ups found.'))
  }
  on('labels', () =>
    modal(
      'Recording labels',
      contactField(e.person) +
        hint('Correct speaker labels by timestamp.') +
        e.lines
          .map(
            (l, i) =>
              '<label>' +
              clock(l.second) +
              ' · ' +
              esc(l.text.slice(0, 40)) +
              '<input id="who' +
              i +
              '" dir="auto" maxlength="100" value="' +
              esc(l.speaker) +
              '"></label>',
          )
          .join(''),
      'Save labels',
      async () => {
        await act('label', {
          id: e.id,
          person: $('person').value.trim(),
          speakers: e.lines.map((_, i) => $('who' + i).value.trim()),
        })
        await load()
      },
    ),
  )
  on('speakers', () =>
    modal(
      'Separate speakers',
      hint(
        'Local models estimate speaker turns for this clip. This replaces existing speaker labels. Install optional models first. No audio leaves your computer.',
      ),
      'Label turns',
      async () => {
        await act('speakers', { id: e.id })
        tab = 'Transcript'
        await load()
      },
    ),
  )
  on('ai', () =>
    modal(
      'Send transcript to OpenAI?',
      hint(
        'This sends the selected transcript, including speaker labels, to OpenAI using your key. API charges may apply. Audio stays local. The new summary and actions replace the current ones.',
      ) +
        '<label>OpenAI API key<input id="once" type="password" autocomplete="off" placeholder="' +
        (key ? 'Use key from Settings' : 'Enter key for this request') +
        '"></label>',
      'Send transcript',
      async () => {
        const secret = $('once').value.trim() || key
        if (!secret) throw Error('Enter an API key first.')
        await act('openai', { id: e.id, key: secret })
        tab = 'Summary'
        await load()
      },
    ),
  )
  on('export', () => exportNotes([e]))
  on('play', () => (audio.paused ? playAt(audio.currentTime) : audio.pause()))
  $('seek').oninput = () => {
    audio.currentTime = Number($('seek').value)
  }
  if (keep) {
    if (matches.has(e.id) && audio.paused) audio.currentTime = matches.get(e.id)
    paint()
    return
  }
  $('play').disabled = $('seek').disabled = true
  $('elapsed').textContent = 'Loading'
  const job = ++audioJob
  invoke('audio', { id: e.id })
    .then((bytes) => {
      if (job !== audioJob) return
      const buffer = bytes instanceof ArrayBuffer ? bytes : Uint8Array.from(bytes).buffer
      const samples = new Int16Array(buffer, 44)
      peaks = Array.from({ length: 100 }, (_, i) => {
        let peak = 0
        for (let j = Math.floor((i * samples.length) / 100); j < ((i + 1) * samples.length) / 100; j++)
          peak = Math.max(peak, Math.abs(samples[j]))
        return peak
      })
      const top = Math.max(1, ...peaks)
      peaks = peaks.map((value) => Math.max(4, Math.sqrt(value / top) * 96))
      currentAudio = e.id

      audio.onloadedmetadata = () => {
        if (job !== audioJob) return
        $('play').disabled = $('seek').disabled = false
        $('seek').max = audio.duration
        if (matches.has(e.id)) audio.currentTime = matches.get(e.id)
        paint()
      }
      audio.src = URL.createObjectURL(new Blob([buffer], { type: 'audio/wav' }))
      paint()
    })
    .catch((err) => {
      if (job === audioJob) {
        $('elapsed').textContent = 'Error'
        message(err)
      }
    })
}
function clearAudio() {
  audioJob++
  audio.pause()
  if (audio.src) URL.revokeObjectURL(audio.src)
  audio.removeAttribute('src')
  audio.load()
  currentAudio = null
  peaks = []
}
async function playAt(sec) {
  if (mode === 1) return message('Pause recording before playback to avoid recording the archive.')
  if (!currentAudio) return message('Audio is loading.')
  audio.currentTime = sec
  await audio.play()
}
function paint() {
  if (!$('wave') || !currentAudio) return
  const time = audio.currentTime,
    duration = audio.duration || Number($('seek').max)
  $('seek').value = time
  $('elapsed').textContent = clock(time) + '\n' + clock(duration)
  $('play').textContent = audio.paused ? '▶' : 'Ⅱ'
  const ctx = $('wave').getContext('2d')
  ctx.clearRect(0, 0, 700, 100)
  peaks.forEach((v, i) => {
    ctx.fillStyle = i / 100 <= time / duration ? '#bbfb87' : '#87ad9d'
    ctx.fillRect(7 * i, 50 - v / 2, 4, v)
  })
  const lines = Array.from(document.querySelectorAll('.line'))
  const active = lines.filter((b) => Number(b.dataset.sec) <= time).pop()
  lines.forEach((b) => b.classList.toggle('playing', b === active))
}
audio.ontimeupdate = audio.onplay = audio.onpause = paint
audio.onerror = () => {
  if (currentAudio) message('Could not decode this recording.')
}
syncStatus()
  .then(() => $('password').focus())
  .catch(message)
