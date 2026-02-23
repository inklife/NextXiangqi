// Composable for playing sound effects
// Sound files must be placed in res/sounds/

export type SoundEvent = 'move' | 'capture' | 'check' | 'start' | 'stop'

const _audioCache: Map<string, HTMLAudioElement> = new Map()

function getAudio(name: SoundEvent): HTMLAudioElement {
  if (_audioCache.has(name)) return _audioCache.get(name)!
  const audio = new Audio(`/sounds/${name}.mp3`)
  audio.preload = 'auto'
  _audioCache.set(name, audio)
  return audio
}

export function useSound() {
  function play(event: SoundEvent) {
    try {
      const audio = getAudio(event)
      // Reset to start to allow rapid replays
      audio.currentTime = 0
      audio.play().catch(() => {
        // Ignore errors caused by missing file or browser restrictions
      })
    } catch {
      // Silently ignore
    }
  }

  function preload(...events: SoundEvent[]) {
    events.forEach(e => getAudio(e))
  }

  return { play, preload }
}
