const $ = id => document.getElementById(id)
const mic = $('mic'), label = $('status'), paper = $('paper')
let transcript = '', draft = '', fadeTimer
const canvas = document.querySelector('canvas'), pen = canvas.getContext('2d')
const reduced = matchMedia('(prefers-reduced-motion: reduce)')
let level = 0, live = false, stream, context, node, clock, elapsed = 0

const preferences = $('preferences'), hotwords = $('hotwords'), hotwordError = $('hotword-error')
const storageKey = 'soundline.hotwords'
function parseHotwords(input) {
  const words = [...new Set(input.split(/\r?\n/).map(line => line.trim()).filter(Boolean))]
  if (words.length > 64) throw Error('Keep up to 64 entries.')
  if (words.some(word => [...word].length > 64)) throw Error('Keep each entry to 64 characters or fewer.')
  if (words.some(word => /\p{Cc}/u.test(word))) throw Error('Remove tabs and other control characters.')
  const header = encodeURIComponent(JSON.stringify(words))
  if (header.length > 6000) throw Error('The list is too long. Shorten or remove a few entries.')
  return {text:words.join('\n'), headers:words.length ? {'X-Hotwords':header} : {}}
}
let saved = parseHotwords('')
try {
  saved = parseHotwords(localStorage.getItem(storageKey) || '')
} catch {
  hotwordError.textContent = 'Could not load hotwords. Check browser storage settings.'
}
$('settings').onclick = () => {
  hotwords.value = saved.text
  preferences.showModal()
}
$('cancel').onclick = () => preferences.close()
preferences.onclose = () => hotwordError.textContent = ''
$('hotword-form').onsubmit = event => {
  event.preventDefault()
  let next
  try {
    next = parseHotwords(hotwords.value)
  } catch (error) {
    hotwordError.textContent = error.message
    hotwords.focus()
    return
  }
  try {
    localStorage.setItem(storageKey, next.text)
  } catch {
    hotwordError.textContent = 'Allow site storage in this browser to save hotwords.'
    return
  }
  saved = next
  preferences.close()
}

function draw(t) {
  const w = canvas.clientWidth, h = canvas.clientHeight, scale = devicePixelRatio
  if (canvas.width !== Math.round(w*scale) || canvas.height !== Math.round(h*scale)) {
    canvas.width = Math.round(w*scale)
    canvas.height = Math.round(h*scale)
  }
  pen.setTransform(scale,0,0,scale,w/2*scale,h/2*scale)
  pen.clearRect(-w/2,-h/2,w,h)
  const edge = mic.offsetWidth/2 + 38, gap = w < 600 ? 7 : 10
  pen.lineCap = 'round'
  pen.lineWidth = gap * .56
  for (let side of [-1,1]) {
    for (let i=0;edge+i*gap<w/2;i++) {
      const x = edge+i*gap, f = 1-(x-edge)/(w/2-edge)
      const phase = i*1.74 + side*2 + (reduced.matches ? 0 : t*.002)
      const y = f*(.28+.72*Math.sin(phase)**2)*(.55+.45*Math.cos(i*.38)) *
        (live && !reduced.matches ? 24+level*h*.37 : 55)
      pen.strokeStyle = 'rgba(0,184,148,' + f*(live ? .92 : .58) + ')'
      pen.beginPath()
      pen.moveTo(side*x,-y)
      pen.lineTo(side*x,y)
      pen.stroke()
    }
  }
  level *= .89
  if (live && !reduced.matches) requestAnimationFrame(draw)
}
window.onresize = () => { if (!live || reduced.matches) draw(0) }
draw(0)

function showCaption(text, final) {
  clearTimeout(fadeTimer)
  paper.classList.remove('fade')
  // Ignore provisional punctuation until the next sentence starts.
  const current = text.split(/(?<=[.!?])\s+(?=[A-Z])/).pop()
  if (paper.textContent !== current) paper.textContent = current
  if (final) fadeTimer = setTimeout(() => paper.classList.add('fade'), 1800)
}
function update() {
  $('copy').disabled = !(transcript || draft)
  $('clear').disabled = live || busy || $('copy').disabled
}
$('copy').onclick = async () => {
  const caption = $('copy').querySelector('span')
  try {
    await navigator.clipboard.writeText(transcript + draft)
    caption.textContent = 'Copied'
  } catch { caption.textContent = 'Copy failed' }
  setTimeout(() => caption.textContent = 'Copy all', 1500)
}
$('clear').onclick = () => {
  transcript = draft = ''
  showCaption('', false)
  elapsed = 0
  showTime(0)
  label.textContent = 'Click the mic to start'
  update()
}
function showTime(seconds) {
  $('timer').textContent = [Math.floor(seconds/60), Math.floor(seconds%60)]
    .map(n => String(n).padStart(2,'0')).join(':')
}

const rate = 16000, audio = new Int16Array(rate*9)
let length = 0, silence = 0, voiced = 0, preview = 0
let busy = false, queue = [], started
function reset() {
  length = silence = voiced = preview = 0
}
function finish() {
  if (voiced >= rate*.08) {
    queue = queue.filter(job => job.final)
    queue.push({pcm:audio.slice(0,length), final:true})
    pump()
  }
  reset()
}
function capture(samples) {
  if (!live) return
  let energy = 0
  for (const s of samples) {
    energy += s*s
    audio[length++] = Math.round(Math.max(-1,Math.min(1,s))*32767)
  }
  const rms = Math.sqrt(energy/samples.length)
  level = Math.max(level,Math.min(1,rms*12))
  if (rms > .009) {
    voiced += samples.length
    silence = 0
  } else silence += samples.length
  // Keep a little lead-in so quiet consonants survive the speech threshold.
  if (!voiced && length > rate*.25) {
    audio.copyWithin(0,length-rate*.2,length)
    length = rate*.2
  }
  if (length >= rate*8 || (voiced && silence >= rate*.42) ||
      (length >= rate*5 && silence >= rate*.16)) finish()
  else if (voiced >= rate*.1 && silence < rate*.12 && length-preview >= rate*(preview ? .32 : .6)) {
    preview = length
    queue = queue.filter(job => job.final)
    queue.push({pcm:audio.slice(0,length), final:false})
    pump()
  }
}

async function pump() {
  if (busy) return
  busy = true
  try {
    while (queue.length) {
      const job = queue.shift()
      const response = await fetch('/asr', {method:'POST', body:job.pcm,
        headers:{'Content-Type':'application/octet-stream', ...saved.headers}, signal:AbortSignal.timeout(35000)})
      if (!response.ok) throw Error('Transcription failed')
      const {text} = await response.json()
      draft = ''
      if (text) {
        const phrase = (transcript ? ' ' : '') + text
        showCaption(text, job.final)
        if (job.final) transcript += phrase
        else draft = phrase
      } else if (job.final) showCaption('', false)
      update()
    }
  } catch {
    queue = []
    if (live) release()
    reset()
    draft = ''
    showCaption('', false)
    label.textContent = 'Transcription failed. Check the local server and try again.'
    return
  } finally {
    busy = false
    mic.disabled = false
    update()
  }
  if (!live) ready()
}
function ready() {
  label.textContent = transcript ? 'Click the mic to continue' : 'No speech detected. Try again.'
  mic.disabled = false
  update()
}
function release() {
  live = false
  clearInterval(clock)
  if (node) node.port.onmessage = null
  stream?.getTracks().forEach(track => track.stop())
  context?.close()
  stream = context = node = null
  document.body.classList.remove('live')
  mic.setAttribute('aria-label','Start recording')
}
function stop() {
  elapsed += (performance.now()-started)/1000
  showTime(elapsed)
  release()
  finish()
  if (busy) {
    label.textContent = 'Finishing transcript…'
    mic.disabled = true
  } else ready()
}
mic.onclick = async () => {
  if (live) return stop()
  mic.disabled = true
  label.textContent = 'Waiting for microphone…'
  try {
    context = new AudioContext({sampleRate:rate})
    await context.resume()
    stream = await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,noiseSuppression:true}})
    await context.audioWorklet.addModule('/mic.js')
    node = new AudioWorkletNode(context,'microphone')
    node.port.onmessage = event => capture(event.data)
    context.createMediaStreamSource(stream).connect(node).connect(context.destination)
    stream.getAudioTracks()[0].onended = () => { if (live) stop() }
    started = performance.now()
    clock = setInterval(() => showTime(elapsed+(performance.now()-started)/1000),250)
    live = true
    document.body.classList.add('live')
    label.textContent = 'Listening…'
    mic.setAttribute('aria-label','Stop recording')
    requestAnimationFrame(draw)
    update()
  } catch (error) {
    release()
    label.textContent = error.name === 'NotAllowedError' ?
      'Allow microphone access in your browser and try again.' :
      'Check your microphone and try again in Chrome or Edge.'
    console.error(error)
  } finally { mic.disabled = false }
}
