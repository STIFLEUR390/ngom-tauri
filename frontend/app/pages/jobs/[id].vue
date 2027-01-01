<script setup lang="ts">
import type { DubbingJob } from '~/types/dubbing'

const route = useRoute()
const config = useRuntimeConfig()
const notify = useNotify()
const jobId = computed(() => String(route.params.id))

const job = ref<DubbingJob | null>(null)
const loading = ref(true)
const isSaving = ref(false)
const isRendering = ref(false)
const isCancelling = ref(false)
const isRetrying = ref(false)
const regeneratingSegId = ref<number | null>(null)
const segmentAudioUrls = ref<Record<number, string>>({})
const isClipping = ref(false)
const autoClips = ref<Array<{ index: number; title: string; start: number; end: number; duration: number; score: number; media_url: string }>>([])
const errorMsg = ref<string | null>(null)

const videoTab = ref<'dubbed' | 'original'>('dubbed')
const currentPlaybackTime = ref(0)
const segmentSearch = ref('')
const speakerFilter = ref<string>('all')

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

const filteredSegments = computed(() => {
  if (!job.value) return []
  const q = segmentSearch.value.trim().toLowerCase()
  return job.value.segments.filter((seg) => {
    if (speakerFilter.value !== 'all' && seg.speaker_id !== speakerFilter.value) {
      return false
    }
    if (!q) return true
    return (
      seg.original_text.toLowerCase().includes(q) ||
      seg.translated_text.toLowerCase().includes(q)
    )
  })
})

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
    if (!data.dubbed_video_url && data.original_video_url) {
      videoTab.value = 'original'
    } else if (data.dubbed_video_url) {
      videoTab.value = 'dubbed'
    }
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Impossible de charger la tâche.')
  } finally {
    loading.value = false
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

async function saveEdits(silent = false) {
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
    if (!silent) notify.success('Modifications sauvegardées')
  } catch (err: unknown) {
    const msg = extractError(err, 'Erreur lors de la sauvegarde.')
    errorMsg.value = msg
    notify.error('Sauvegarde échouée', msg)
  } finally {
    isSaving.value = false
  }
}

async function startRender() {
  if (!job.value) return
  await saveEdits(true)
  isRendering.value = true
  errorMsg.value = null
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${jobId.value}/render`, {
      method: 'POST',
    })
    notify.info('Rendu du doublage lancé')
    if (!eventSource) connectSse()
  } catch (err: unknown) {
    const msg = extractError(err, 'Erreur au lancement du rendu.')
    errorMsg.value = msg
    notify.error('Erreur de rendu', msg)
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
    notify.info('Tâche annulée')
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
    notify.info('Tâche relancée')
    if (!eventSource) connectSse()
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur lors de la relance.')
  } finally {
    isRetrying.value = false
  }
}

async function runAutoClip() {
  isClipping.value = true
  errorMsg.value = null
  try {
    const res = await $fetch<{ clips: typeof autoClips.value }>(
      `${config.public.apiBase}/api/jobs/${jobId.value}/autoclip`,
      {
        method: 'POST',
        body: { max_clips: 3, min_duration_sec: 15, max_duration_sec: 60, burn_subtitles: true },
      },
    )
    autoClips.value = res.clips ?? []
    notify.success(`${autoClips.value.length} clip(s) 9:16 généré(s)`)
  } catch (err: unknown) {
    const msg = extractError(err, 'Erreur Auto-Clip 9:16.')
    errorMsg.value = msg
    notify.error('Erreur Auto-Clip', msg)
  } finally {
    isClipping.value = false
  }
}

function removeSegment(segId: number) {
  if (!job.value) return
  job.value.segments = job.value.segments.filter((s) => s.id !== segId)
}

async function regenerateSegment(segId: number) {
  if (!job.value) return
  await saveEdits(true)
  regeneratingSegId.value = segId
  errorMsg.value = null
  try {
    const res = await $fetch<{ segment_id: number; audio_url: string }>(
      `${config.public.apiBase}/api/jobs/${jobId.value}/segments/${segId}/regenerate`,
      { method: 'POST' },
    )
    segmentAudioUrls.value[segId] = `${mediaUrl(res.audio_url)}?t=${Date.now()}`
    notify.success('Segment audio régénéré')
  } catch (err: unknown) {
    const msg = extractError(err, 'Erreur lors de la régénération audio.')
    errorMsg.value = msg
    notify.error('Erreur audio', msg)
  } finally {
    regeneratingSegId.value = null
  }
}

function seekTo(seconds: number) {
  currentPlaybackTime.value = seconds
  const activeVideo = videoTab.value === 'dubbed' && dubbedVideoEl.value
    ? dubbedVideoEl.value
    : originalVideoEl.value
  if (activeVideo) {
    activeVideo.currentTime = seconds
    activeVideo.play().catch(() => {})
  }
}

function onTimeUpdate(event: Event) {
  const el = event.target as HTMLVideoElement
  currentPlaybackTime.value = el.currentTime
}

function mediaUrl(relOrApiPath: string | null) {
  if (!relOrApiPath) return ''
  if (relOrApiPath.startsWith('http')) return relOrApiPath
  if (relOrApiPath.startsWith('/api/')) return `${config.public.apiBase}${relOrApiPath}`
  return `${config.public.apiBase}/api/jobs/${jobId.value}/media/${relOrApiPath}`
}

function onKeydown(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault()
    if (job.value && job.value.segments.length > 0 && !isSaving.value) {
      saveEdits()
    }
  }
}

onMounted(async () => {
  await fetchJob()
  connectSse()
  window.addEventListener('keydown', onKeydown)
})

onUnmounted(() => {
  eventSource?.close()
  eventSource = null
  stopPolling()
  if (sseReconnectTimer) {
    clearTimeout(sseReconnectTimer)
    sseReconnectTimer = null
  }
  if (import.meta.client) {
    window.removeEventListener('keydown', onKeydown)
  }
})
</script>

<template>
  <div class="space-y-5">
    <!-- Sticky Top Studio Bar -->
    <div class="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-gray-800/80 bg-gray-900/70 px-4 py-3">
      <div class="min-w-0">
        <NuxtLink to="/" class="inline-flex items-center gap-1 text-xs text-primary-400 hover:underline">
          <UIcon name="i-lucide-arrow-left" class="size-3.5" />
          Retour aux doublages
        </NuxtLink>
        <h1 class="mt-0.5 truncate text-lg font-bold text-white">
          {{ job?.source_url || `Studio de doublage · ${jobId.slice(0, 8)}` }}
        </h1>
      </div>

      <div v-if="job" class="flex flex-wrap items-center gap-2">
        <UBadge
          :color="job.status === 'completed' ? 'success' : job.status === 'failed' ? 'error' : 'primary'"
          variant="subtle"
          size="md"
        >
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

        <template v-if="job.segments.length > 0">
          <UButton
            type="button"
            variant="outline"
            color="neutral"
            size="sm"
            icon="i-lucide-save"
            :loading="isSaving"
            @click="saveEdits(false)"
          >
            Sauvegarder
          </UButton>
          <UButton
            type="button"
            color="primary"
            size="sm"
            icon="i-lucide-play"
            :loading="isRendering"
            :disabled="isJobActive"
            @click="startRender"
          >
            Générer ({{ job.tts_engine === 'kokoro' ? 'Kokoro' : job.tts_engine === 'supertonic' ? 'Supertonic' : 'NeuTTS' }})
          </UButton>
        </template>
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

    <!-- Loading Skeleton -->
    <div v-if="loading" class="grid grid-cols-1 gap-6 lg:grid-cols-12">
      <USkeleton class="h-80 rounded-xl lg:col-span-5" />
      <div class="space-y-3 lg:col-span-7">
        <USkeleton class="h-28 rounded-xl" />
        <USkeleton class="h-28 rounded-xl" />
        <USkeleton class="h-28 rounded-xl" />
      </div>
    </div>

    <template v-else-if="job">
      <!-- Pipeline Stepper -->
      <DubbingJobPipelineStepper
        :status="job.status"
        :progress="job.progress"
        :current-step="job.current_step"
      />

      <!-- Split-View Studio -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-12">
        <!-- Left Sticky Column: Video Preview, Exports, Speakers -->
        <div class="space-y-5 lg:col-span-5 lg:sticky lg:top-6 lg:self-start">
          <!-- Video Player Card -->
          <UCard
            v-if="job.dubbed_video_url || job.original_video_url"
            class="border-gray-800/80 bg-gray-900/70"
          >
            <template #header>
              <div class="flex items-center justify-between gap-2">
                <div class="inline-flex rounded-lg border border-gray-800 bg-gray-950 p-1">
                  <button
                    v-if="job.dubbed_video_url"
                    type="button"
                    class="rounded-md px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer"
                    :class="videoTab === 'dubbed' ? 'bg-primary-600 text-white' : 'text-gray-400 hover:text-gray-200'"
                    @click="videoTab = 'dubbed'"
                  >
                    Doublée ({{ job.target_lang.toUpperCase() }})
                  </button>
                  <button
                    v-if="job.original_video_url"
                    type="button"
                    class="rounded-md px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer"
                    :class="videoTab === 'original' ? 'bg-gray-800 text-white' : 'text-gray-400 hover:text-gray-200'"
                    @click="videoTab = 'original'"
                  >
                    Originale ({{ job.source_lang.toUpperCase() }})
                  </button>
                </div>

                <span class="font-mono text-xs text-gray-400">
                  {{ currentPlaybackTime.toFixed(1) }}s
                </span>
              </div>
            </template>

            <video
              v-show="videoTab === 'dubbed' && job.dubbed_video_url"
              ref="dubbedVideoEl"
              controls
              class="w-full max-h-[360px] rounded-lg border border-gray-800 bg-black"
              :src="mediaUrl(job.dubbed_video_url)"
              @timeupdate="onTimeUpdate"
            />
            <video
              v-show="videoTab === 'original' && job.original_video_url"
              ref="originalVideoEl"
              controls
              class="w-full max-h-[360px] rounded-lg border border-gray-800 bg-black"
              :src="mediaUrl(job.original_video_url)"
              @timeupdate="onTimeUpdate"
            />

            <!-- Export Actions when completed -->
            <div v-if="job.status === 'completed' && job.dubbed_video_url" class="mt-4 flex flex-wrap gap-2">
              <UButton
                :href="`${mediaUrl(job.dubbed_video_url)}?download=1`"
                download="dubbed.mp4"
                icon="i-lucide-download"
                color="primary"
                size="xs"
              >
                MP4 doublé
              </UButton>
              <UButton
                v-if="job.audio_wav_url"
                :href="`${mediaUrl(job.audio_wav_url)}?download=1`"
                download="mixed_dub.wav"
                icon="i-lucide-music"
                variant="outline"
                size="xs"
              >
                Audio .WAV
              </UButton>
              <UButton
                v-if="job.subtitle_srt_url"
                :href="`${mediaUrl(job.subtitle_srt_url)}?download=1`"
                download="dubbed.srt"
                icon="i-lucide-captions"
                variant="outline"
                size="xs"
              >
                .SRT
              </UButton>
              <UButton
                type="button"
                color="secondary"
                variant="soft"
                size="xs"
                icon="i-lucide-scissors"
                :loading="isClipping"
                @click="runAutoClip"
              >
                Auto-Clip 9:16
              </UButton>
            </div>
          </UCard>

          <!-- Auto-Clips 9:16 -->
          <UCard v-if="autoClips.length" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <h2 class="text-sm font-semibold text-primary-400">
                Clips verticaux 9:16 ({{ autoClips.length }})
              </h2>
            </template>
            <div class="grid gap-3 sm:grid-cols-2">
              <div v-for="clip in autoClips" :key="clip.index" class="rounded-lg border border-gray-800 bg-gray-950/60 p-2 space-y-2">
                <div class="flex items-center justify-between text-xs">
                  <span class="truncate font-medium text-white">{{ clip.title }}</span>
                  <span class="text-gray-400">{{ clip.duration }}s</span>
                </div>
                <video controls class="w-full rounded bg-black max-h-48" :src="mediaUrl(clip.media_url)" />
                <UButton
                  :href="`${mediaUrl(clip.media_url)}?download=1`"
                  :download="`clip_${clip.index}.mp4`"
                  size="xs"
                  variant="soft"
                  icon="i-lucide-download"
                  block
                >
                  Télécharger
                </UButton>
              </div>
            </div>
          </UCard>

          <!-- Speakers Panel -->
          <UCard v-if="job.speakers.length > 0" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <h2 class="text-sm font-semibold text-white">
                Voix détectées ({{ job.speakers.length }})
              </h2>
            </template>

            <div class="space-y-3">
              <div
                v-for="spk in job.speakers"
                :key="spk.id"
                class="rounded-lg border border-gray-800/80 bg-gray-950/60 p-3 space-y-2"
              >
                <div class="flex items-center justify-between gap-2">
                  <UInput v-model="spk.label" size="xs" class="flex-1 font-medium" />
                  <span class="text-[11px] text-gray-400 shrink-0">{{ spk.total_duration_sec }}s</span>
                </div>
                <audio
                  v-if="spk.reference_audio_url"
                  controls
                  class="h-8 w-full"
                  :src="mediaUrl(spk.reference_audio_url)"
                />
                <p v-if="spk.reference_text" class="text-[11px] italic text-gray-400 line-clamp-2">
                  « {{ spk.reference_text }} »
                </p>
              </div>
            </div>
          </UCard>
        </div>

        <!-- Right Column: Timeline & Segments -->
        <div class="lg:col-span-7">
          <UCard v-if="job.segments.length > 0" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex flex-wrap items-center justify-between gap-3">
                <h2 class="text-sm font-semibold text-white">
                  Timeline &amp; Traductions ({{ filteredSegments.length }}/{{ job.segments.length }})
                </h2>

                <div class="flex flex-wrap items-center gap-2">
                  <UInput
                    v-model="segmentSearch"
                    size="xs"
                    icon="i-lucide-search"
                    placeholder="Filtrer les segments..."
                    class="w-44"
                  />
                  <USelect
                    v-model="speakerFilter"
                    size="xs"
                    :items="[
                      { label: 'Toutes les voix', value: 'all' },
                      ...job.speakers.map((s) => ({ label: s.label, value: s.id })),
                    ]"
                    class="w-36"
                  />
                </div>
              </div>
            </template>

            <div class="space-y-3">
              <DubbingSegmentCard
                v-for="seg in filteredSegments"
                :key="seg.id"
                :segment="seg"
                :speakers="job.speakers"
                :is-active="currentPlaybackTime >= seg.start && currentPlaybackTime <= seg.end"
                :is-regenerating="regeneratingSegId === seg.id"
                :audio-url="segmentAudioUrls[seg.id]"
                @seek="seekTo"
                @regenerate="regenerateSegment"
                @remove="removeSegment"
              />
            </div>
          </UCard>

          <UCard v-else class="border-gray-800/80 bg-gray-900/70">
            <div class="py-12 text-center space-y-2">
              <UIcon name="i-lucide-audio-waveform" class="mx-auto size-8 text-gray-500 animate-pulse" />
              <p class="text-sm font-medium text-gray-300">Analyse en cours...</p>
              <p class="text-xs text-gray-400">
                Les segments et les voix apparaîtront ici dès la fin de la transcription.
              </p>
            </div>
          </UCard>
        </div>
      </div>
    </template>
  </div>
</template>
