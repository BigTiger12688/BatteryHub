import { invoke } from "@tauri-apps/api/core"

const audioTypes = ".wav,.mp3,.ogg,.flac,.m4a,.aac,.opus,.webm"
export type SoundFile = { id: string; name: string; duration: number; bytes: number; repaired?: boolean }
export type Library = { folder: string | null; entries: SoundFile[]; waves?:Record<string,[number[],number]> }

const rate = 24000
const maxSamples = rate * 8

// Open the native picker with the main window as owner. An empty response
// means Cancel. Only a basename and the selected file's bytes cross IPC.
export async function pickSound() {
  const data = await invoke<ArrayBuffer>("pick_sound")
  if (data.byteLength === 0) return
  if (data.byteLength < 3) throw "sound_invalid"
  const n = new DataView(data).getUint16(0, true)
  if (!n || 2+n >= data.byteLength) throw "sound_invalid"
  const name = new TextDecoder().decode(new Uint8Array(data,2,n))
  return new File([new Uint8Array(data,2+n)], name)
}

// Import once. The monitor can play the resulting PCM when all WebViews
// are closed, even after the user moves the original sound.
export async function importSound(file: File) {
  if (!audioTypes.split(",").some(ext => file.name.toLowerCase().endsWith(ext))) throw "sound_invalid"
  if (!file.size || file.size > 12 * 1024 * 1024) throw "sound_size"
  const bytes = await file.arrayBuffer()
  const context = new OfflineAudioContext(1, 1, rate)
  const decoded = await context.decodeAudioData(bytes.slice(0)).catch(() => { throw "sound_invalid" })
  const samples = Math.min(decoded.length, maxSamples)
  if (!samples) throw "sound_invalid"
  const name = new TextEncoder().encode(file.name)
  if (name.length > 768) throw "sound_invalid"
  const payload = new Uint8Array(6 + name.length + bytes.byteLength + samples * 2)
  const writer = new DataView(payload.buffer)
  writer.setUint16(0, name.length, true)
  writer.setUint32(2, bytes.byteLength, true)
  payload.set(name, 6)
  payload.set(new Uint8Array(bytes), 6 + name.length)
  const offset = 6 + name.length + bytes.byteLength
  const source = Array.from({length: decoded.numberOfChannels}, (_, i) => decoded.getChannelData(i))
  // Fade out a truncated clip. Do not normalise deliberately quiet input.
  const fade = Math.min(samples, Math.floor(rate * .03))
  for (let i = 0; i < samples; i++) {
    let value = 0
    for (const plane of source) value += plane[i]
    value /= source.length
    if (decoded.length > maxSamples && i >= samples - fade) value *= (samples - 1 - i) / fade
    writer.setInt16(offset + 2 * i, Math.round(Math.max(-1, Math.min(1, value)) * 32767), true)
  }
  const item = await invoke<SoundFile>("import_sound", payload)
  return { item, clipped: decoded.length > maxSamples }
}
