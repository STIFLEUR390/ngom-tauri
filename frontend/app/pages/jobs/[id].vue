<script setup lang="ts">
import type { DubbingJob } from '~/types/dubbing'

const route = useRoute()
const config = useRuntimeConfig()
const jobId = computed(() => String(route.params.id))

const job = ref<DubbingJob | null>(null)
const isSaving = ref(false)
const isRendering = ref(false)
const isCancelling = ref(false)
const isRetrying = ref(false)
const regeneratingSegId = ref<number | null>(null)
const segmentAudioUrls = ref<Record<number, string>>({})
const isClipping = ref(false)
const autoClips = ref<Array<{ index: number; title: string; start: number; end: number; duration: number; score: number; media_url: string }>>([])
const errorMsg = ref<string | null>(null)

const dubbedVideoEl = ref<HTMLVideoElement | null>(null)
const originalVideoEl = ref<HTMLVideoElement | null>(null)
let eventSource: EventSource | null = null
let pollTimer: ReturnType<typeof setInterval> | null = null
let sseReconnectTimer: ReturnType<typeof setTimeout> | null = null

const isJobActive = computed(() =>
  Boolean(
    job.value &&
      !['completed', 'failed', 'ready_for_review'].includes(job.value.status),
  ),
)

function extractError(err: unknown, fallback: string): string {
  if (err && typeof err === 'object') {
    const e = err as { data?: unknown; statusMessage?: unknown; message?: unknown }
    if (typeof e.data === 'string' && e.data.trim()) return e.data
    if (typeof e.statusMessage === 'string' && e.statusMessage.trim()) return e.statusMessage
    if (typeof e.message === 'string' && e.message.trim()) return e.message
  }
  return fallback
}

function stopPolling() {
  if (pollTimer) {
    clearInterval(pollTimer)
    pollTimer = null
  }
}

function startPollingFallback() {
  if (pollTimer || typeof window === 'undefined') return
  pollTimer = setInterval(async () => {
    await fetchJob()
    if (!isJobActive.value) {
      stopPolling()
    }
  }, 3000)
}

async function fetchJob() {
  try {
    const data = await $fetch<DubbingJob>(`${config.public.apiBase}/api/jobs/${jobId.value}`)
    job.value = data
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Impossible de charger la tâche.')
  }
}

function connectSse() {
  if (typeof window === 'undefined' || eventSource) return
  const sseUrl = `${config.public.apiBase}/api/jobs/${jobId.value}/events`
  eventSource = new EventSource(sseUrl)

  eventSource.addEventListener('job_update', (event: MessageEvent) => {
    try {
      const updated = JSON.parse(event.data) as DubbingJob
      job.value = updated
      if (['completed', 'failed', 'ready_for_review'].includes(updated.status)) {
        stopPolling()
      }
    } catch {
      // ignore malformed payloads
    }
  })

  eventSource.onerror = () => {
    eventSource?.close()
    eventSource = null
    startPollingFallback()
    if (!sseReconnectTimer && isJobActive.value) {
      sseReconnectTimer = setTimeout(() => {
        sseReconnectTimer = null
        connectSse()
      }, 4000)
    }
  }
}

async function saveEdits() {
  if (!job.value) return
  isSaving.value = true
  errorMsg.value = null
  try {
    const updated = await $fetch<DubbingJob>(
      `${config.public.apiBase}/api/jobs/${jobId.value}/segments`,
      {
        method: 'PATCH',
        body: {
          speakers: job.value.speakers,
          segments: job.value.segments,
        },
      },
    )
    job.value = updated
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur lors de la sauvegarde.')
  } finally {
    isSaving.value = false
  }
}

async function startRender() {
  if (!job.value) return
  await saveEdits()
  isRendering.value = true
  errorMsg.value = null
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${jobId.value}/render`, {
      method: 'POST',
    })
    if (!eventSource) connectSse()
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur au lancement du rendu.')
  } finally {
    isRendering.value = false
  }
}

async function cancelJob() {
  if (!job.value) return
  isCancelling.value = true
  errorMsg.value = null
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${jobId.value}/cancel`, {
      method: 'POST',
    })
    await fetchJob()
  } catch (err: unknown) {
    errorMsg.value = extractError(err, "Erreur lors de l'annulation.")
  } finally {
    isCancelling.value = false
  }
}

async function retryJob() {
  if (!job.value) return
  isRetrying.value = true
  errorMsg.value = null
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${jobId.value}/retry`, {
      method: 'POST',
    })
    await fetchJob()
    if (!eventSource) connectSse()
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur lors de la relance.')
  } finally {
    isRetrying.value = false
  }
}

function removeSegment(segId: number) {
  if (!job.value) return
  job.value.segments = job.value.segments.filter((s) => s.id !== segId)
}

async function regenerateSegment(segId: number) {
  if (!job.value) return
  await saveEdits()
  regeneratingSegId.value = segId
  errorMsg.value = null
  try {
    const res = await $fetch<{ segment_id: number; audio_url: string }>(
      `${config.public.apiBase}/api/jobs/${jobId.value}/segments/${segId}/regenerate`,
      { method: 'POST' },
    )
    segmentAudioUrls.value[segId] = `${mediaUrl(res.audio_url)}?t=${Date.now()}`
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur lors de la régénération audio.')
  } finally {
    regeneratingSegId.value = null
  }
}

function seekTo(seconds: number) {
  if (dubbedVideoEl.value) {
    dubbedVideoEl.value.currentTime = seconds
    dubbedVideoEl.value.play().catch(() => {})
  }
  if (originalVideoEl.value) {
    originalVideoEl.value.currentTime = seconds
  }
}

function mediaUrl(relOrApiPath: string | null) {
  if (!relOrApiPath) return ''
  if (relOrApiPath.startsWith('http')) return relOrApiPath
  if (relOrApiPath.startsWith('/api/')) return `${config.public.apiBase}${relOrApiPath}`
  return `${config.public.apiBase}/api/jobs/${jobId.value}/media/${relOrApiPath}`
}

function formatTime(sec: number) {
  const m = Math.floor(sec / 60)
  const s = (sec % 60).toFixed(1).padStart(4, '0')
  return `${m}:${s}`
}

onMounted(async () => {
  await fetchJob()
  connectSse()
})

onUnmounted(() => {
  eventSource?.close()
  eventSource = null
  stopPolling()
  if (sseReconnectTimer) {
    clearTimeout(sseReconnectTimer)
    sseReconnectTimer = null
  }
})
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <NuxtLink to="/" class="text-xs text-primary-400 hover:underline">
          ← Nouvelle traduction
        </NuxtLink>
        <h1 class="mt-1 text-2xl font-bold text-white">Studio de doublage</h1>
      </div>

      <div v-if="job" class="flex flex-wrap items-center gap-2">
        <UBadge color="primary" variant="subtle" size="lg">
          {{ job.status }} ({{ job.progress }}%)
        </UBadge>
        <UButton
          v-if="isJobActive"
          type="button"
          color="error"
          variant="soft"
          size="sm"
          icon="i-lucide-square"
          :loading="isCancelling"
          @click="cancelJob"
        >
          Annuler
        </UButton>
        <UButton
          v-if="job.status === 'failed'"
          type="button"
          color="warning"
          variant="soft"
          size="sm"
          icon="i-lucide-rotate-ccw"
          :loading="isRetrying"
          @click="retryJob"
        >
          Relancer
        </UButton>
      </div>
    </div>

    <UAlert
      v-if="errorMsg || job?.error"
      color="error"
      variant="soft"
      icon="i-lucide-alert-circle"
      :title="errorMsg || job?.error || 'Erreur'"
      role="alert"
    />

    <!-- Progress Card -->
    <UCard v-if="job" class="bg-gray-900 border-gray-800">
      <div class="space-y-2">
        <div class="flex items-center justify-between text-sm">
          <span class="font-medium text-gray-200">{{ job.current_step }}</span>
          <span class="text-gray-400">{{ job.progress }}%</span>
        </div>
        <UProgress v-model="job.progress" />
      </div>
    </UCard>

    <!-- Completed Video Preview -->
    <UCard v-if="job?.status === 'completed' && job.dubbed_video_url" class="bg-gray-900 border-gray-800">
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-lg font-semibold text-white">Résultat final</h2>
          <div class="flex flex-wrap items-center gap-2">
            <UButton
              :href="`${mediaUrl(job.dubbed_video_url)}?download=1`"
              download="dubbed.mp4"
              icon="i-lucide-download"
              color="primary"
              size="sm"
            >
              Télécharger MP4
            </UButton>
            <UButton
              v-if="job.audio_wav_url"
              :href="`${mediaUrl(job.audio_wav_url)}?download=1`"
              download="mixed_dub.wav"
              icon="i-lucide-music"
              variant="outline"
              size="sm"
            >
              Audio seul (.WAV)
            </UButton>
            <UButton
              v-if="job.subtitle_srt_url"
              :href="`${mediaUrl(job.subtitle_srt_url)}?download=1`"
              download="dubbed.srt"
              icon="i-lucide-captions"
              variant="outline"
              size="sm"
            >
              Sous-titres .SRT
            </UButton>
            <UButton
              type="button"
              color="secondary"
              variant="soft"
              size="sm"
              icon="i-lucide-scissors"
              :loading="isClipping"
              @click="async () => {
                isClipping = true
                errorMsg = null
                try {
                  const res = await $fetch<{ clips: typeof autoClips.value }>(`${config.public.apiBase}/api/jobs/${jobId}/autoclip`, {
                    method: 'POST',
                    body: { max_clips: 3, min_duration_sec: 15, max_duration_sec: 60, burn_subtitles: true },
                  })
                  autoClips = res.clips ?? []
                } catch (err) {
                  errorMsg = extractError(err, 'Erreur Auto-Clip 9:16.')
                } finally {
                  isClipping = false
                }
              }"
            >
              Auto-Clip 9:16
            </UButton>
          </div>
        </div>
      </template>

      <div v-if="autoClips.length" class="mb-4 rounded-lg border border-gray-800 bg-gray-950/60 p-3 space-y-3">
        <div class="text-xs font-semibold text-primary-400">Clips verticaux 9:16 générés ({{ autoClips.length }})</div>
        <div class="grid gap-3 md:grid-cols-3">
          <div v-for="clip in autoClips" :key="clip.index" class="rounded border border-gray-800 bg-gray-900 p-2 space-y-2">
            <div class="flex items-center justify-between text-xs">
              <span class="font-medium text-white">{{ clip.title }}</span>
              <span class="text-gray-400">{{ clip.duration }}s</span>
            </div>
            <video controls class="w-full rounded bg-black max-h-64" :src="mediaUrl(clip.media_url)" />
            <UButton :href="`${mediaUrl(clip.media_url)}?download=1`" :download="`clip_${clip.index}.mp4`" size="xs" variant="soft" icon="i-lucide-download" block>
              Télécharger
            </UButton>
          </div>
        </div>
      </div>

      <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <div class="space-y-1.5">
          <p class="text-xs font-medium text-primary-400">Version doublée ({{ job.target_lang }})</p>
          <video
            ref="dubbedVideoEl"
            controls
            class="w-full rounded-lg border border-gray-800 bg-black max-h-[420px]"
            :src="mediaUrl(job.dubbed_video_url)"
          />
        </div>
        <div v-if="job.original_video_url" class="space-y-1.5">
          <p class="text-xs font-medium text-gray-400">Version originale ({{ job.source_lang }})</p>
          <video
            ref="originalVideoEl"
            controls
            class="w-full rounded-lg border border-gray-800 bg-black max-h-[420px]"
            :src="mediaUrl(job.original_video_url)"
          />
        </div>
      </div>
    </UCard>

    <!-- Speakers Panel -->
    <UCard v-if="job && job.speakers.length > 0" class="bg-gray-900 border-gray-800">
      <template #header>
        <h2 class="text-lg font-semibold text-white">
          Voix détectées ({{ job.speakers.length }}) — Échantillons NeuTTS
        </h2>
      </template>

      <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
        <div
          v-for="spk in job.speakers"
          :key="spk.id"
          class="rounded-lg border border-gray-800 bg-gray-950/60 p-4 space-y-3"
        >
          <div class="flex items-center justify-between gap-2">
            <UInput v-model="spk.label" size="sm" class="font-medium" />
            <span class="text-xs text-gray-400">{{ spk.total_duration_sec }}s de parole</span>
          </div>
          <audio
            v-if="spk.reference_audio_url"
            controls
            class="w-full h-9"
            :src="mediaUrl(spk.reference_audio_url)"
          />
          <p v-if="spk.reference_text" class="text-xs text-gray-400 italic">
            « {{ spk.reference_text }} »
          </p>
        </div>
      </div>
    </UCard>

    <!-- Segments Editor -->
    <UCard v-if="job && job.segments.length > 0" class="bg-gray-900 border-gray-800">
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-lg font-semibold text-white">
            Timeline &amp; Traductions ({{ job.segments.length }} segments)
          </h2>
          <div class="flex gap-2">
            <UButton
              type="button"
              variant="outline"
              color="neutral"
              icon="i-lucide-save"
              :loading="isSaving"
              @click="saveEdits"
            >
              Sauvegarder
            </UButton>
            <UButton
              type="button"
              color="primary"
              icon="i-lucide-play"
              :loading="isRendering"
              :disabled="isJobActive"
              @click="startRender"
            >
              Générer le doublage ({{ job.tts_engine === 'kokoro' ? 'Kokoro' : 'NeuTTS' }})
            </UButton>
          </div>
        </div>
      </template>

      <div class="space-y-3">
        <div
          v-for="seg in job.segments"
          :key="seg.id"
          class="rounded-lg border border-gray-800 bg-gray-950/60 p-3 space-y-2"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-gray-400">
            <div class="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                class="font-mono text-primary-400 hover:underline cursor-pointer"
                title="Aller à ce timecode dans la vidéo"
                @click="seekTo(seg.start)"
              >
                ▶ {{ formatTime(seg.start) }} → {{ formatTime(seg.end) }}
              </button>
              <input
                v-model.number="seg.start"
                type="number"
                step="0.1"
                min="0"
                aria-label="Début (s)"
                class="w-16 rounded border border-gray-800 bg-gray-900 px-1.5 py-0.5 font-mono text-xs text-gray-200"
              >
              <span>→</span>
              <input
                v-model.number="seg.end"
                type="number"
                step="0.1"
                min="0"
                aria-label="Fin (s)"
                class="w-16 rounded border border-gray-800 bg-gray-900 px-1.5 py-0.5 font-mono text-xs text-gray-200"
              >
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <UBadge v-if="seg.speed_ratio && seg.speed_ratio > 1" color="warning" variant="soft" size="xs">
                Vitesse {{ seg.speed_ratio }}x
              </UBadge>
              <USelect
                v-model="seg.speaker_id"
                :items="job.speakers.map((s) => ({ label: s.label, value: s.id }))"
                size="xs"
                class="w-36"
              />
              <UButton
                type="button"
                variant="ghost"
                color="primary"
                size="xs"
                icon="i-lucide-refresh-cw"
                :loading="regeneratingSegId === seg.id"
                @click="regenerateSegment(seg.id)"
              >
                Régénérer
              </UButton>
              <UButton
                type="button"
                variant="ghost"
                color="error"
                size="xs"
                icon="i-lucide-trash-2"
                aria-label="Supprimer ce segment"
                @click="removeSegment(seg.id)"
              />
            </div>
          </div>

          <p class="text-xs text-gray-400">{{ seg.original_text }}</p>
          <UTextarea
            v-model="seg.translated_text"
            :rows="2"
            class="w-full text-sm"
            placeholder="Texte traduit..."
          />
          <UInput
            v-model="seg.phonetic_text"
            size="xs"
            icon="i-lucide-audio-lines"
            class="w-full"
            placeholder="Prononciation phonétique TTS (optionnel, ex: païtonne, [[mot|phonétique]] ou ipa:...)"
          />
          <audio
            v-if="segmentAudioUrls[seg.id]"
            controls
            class="w-full h-8"
            :src="segmentAudioUrls[seg.id]"
          />
        </div>
      </div>
    </UCard>
  </div>
</template>
