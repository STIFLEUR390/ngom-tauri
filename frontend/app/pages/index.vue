<script setup lang="ts">
import type { DubbingJob } from '~/types/dubbing'

const config = useRuntimeConfig()
const router = useRouter()

const sourceMode = ref<'url' | 'upload'>('url')
const sourceUrl = ref('')
const videoFile = ref<File | null>(null)
const subtitleFile = ref<File | null>(null)
const cookiesFile = ref<File | null>(null)
const userAgent = ref('')

const sourceLang = ref('auto')
const targetLang = ref('fr')
const translationProvider = ref('local')
const ttsEngine = ref('neutts')
const neuttsModel = ref('neuphonic/neutts-mini-1')
const kokoroVoice = ref('ff_siwis')
const supertonicVoice = ref('F1')
const skipSeparation = ref(false)
const subtitlesAlreadyTranslated = ref(false)
const burnSubtitles = ref(false)
const autoRender = ref(false)
const settingsOpen = ref(false)
const maxSpeedupRatio = ref(1.3)
const duckingDb = ref(-3.0)
const llmBaseUrl = ref('')
const llmModel = ref('')
const translationApiKey = ref('')
const hfToken = ref('')
const pronunciationLexiconText = ref('')
const rememberSecrets = ref(false)

const ttsEngines = [
  { label: 'Supertonic 3 ONNX (recommandé CPU, 31 langues, 44.1 kHz)', value: 'supertonic' },
  { label: 'NeuTTS (clonage vocal multi-voix)', value: 'neutts' },
  { label: 'Kokoro ONNX (rapide CPU, voix fixes + zh)', value: 'kokoro' },
]

const neuttsModels = [
  { label: 'NeuTTS Mini 1 (80 Mo, 9 langues — recommandé CPU)', value: 'neuphonic/neutts-mini-1' },
  { label: 'NeuTTS Nano (120M, CPU temps réel)', value: 'neuphonic/neutts-nano' },
  { label: 'NeuTTS Air (GGUF, haute fidélité)', value: 'neuphonic/neutts-air' },
]

const kokoroVoices = [
  { label: 'Français — ff_siwis (féminin)', value: 'ff_siwis' },
  { label: 'Anglais US — af_sarah (féminin)', value: 'af_sarah' },
  { label: 'Anglais US — am_adam (masculin)', value: 'am_adam' },
  { label: 'Anglais UK — bf_emma (féminin)', value: 'bf_emma' },
]

const supertonicVoices = [
  { label: 'F1 — Voix féminine 1 (défaut)', value: 'F1' },
  { label: 'F2 — Voix féminine 2', value: 'F2' },
  { label: 'F3 — Voix féminine 3', value: 'F3' },
  { label: 'F4 — Voix féminine 4', value: 'F4' },
  { label: 'F5 — Voix féminine 5', value: 'F5' },
  { label: 'M1 — Voix masculine 1', value: 'M1' },
  { label: 'M2 — Voix masculine 2', value: 'M2' },
  { label: 'M3 — Voix masculine 3', value: 'M3' },
  { label: 'M4 — Voix masculine 4', value: 'M4' },
  { label: 'M5 — Voix masculine 5', value: 'M5' },
]

const isSubmitting = ref(false)
const errorMsg = ref<string | null>(null)
const isWarmingUp = ref(false)
const warmupMsg = ref<string | null>(null)
const urlTouched = ref(false)
const recentJobs = ref<DubbingJob[]>([])

async function fetchRecentJobs() {
  try {
    recentJobs.value = await $fetch<DubbingJob[]>(`${config.public.apiBase}/api/jobs`)
  } catch {
    // API might not be reachable during SSR/initial load
  }
}

async function deleteJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}`, { method: 'DELETE' })
    recentJobs.value = recentJobs.value.filter((j) => j.id !== id)
  } catch {
    // ignore
  }
}

async function warmupModels() {
  isWarmingUp.value = true
  warmupMsg.value = null
  try {
    const res = await $fetch<{ status: string; details?: Record<string, string> }>(
      `${config.public.apiBase}/api/setup/warmup`,
      {
        method: 'POST',
        body: {
          tts_engine: ttsEngine.value,
          neutts_model: neuttsModel.value,
        },
      },
    )
    warmupMsg.value = `Téléchargement terminé : ${JSON.stringify(res.details ?? res)}`
  } catch (err: unknown) {
    const message = err instanceof Error ? err.message : 'Erreur lors du téléchargement.'
    warmupMsg.value = message
  } finally {
    isWarmingUp.value = false
  }
}

onMounted(() => {
  fetchRecentJobs()
  loadSettings()
})

let saveTimer: ReturnType<typeof setTimeout> | null = null
let isHydratingSettings = false

function applySettingsObject(d: Record<string, unknown>, includeSecrets: boolean) {
  if (typeof d.sourceMode === 'string') {
    sourceMode.value = d.sourceMode === 'upload' || d.sourceMode === 'file' ? 'upload' : 'url'
  }
  if (typeof d.sourceUrl === 'string') sourceUrl.value = d.sourceUrl
  if (typeof d.sourceLang === 'string') sourceLang.value = d.sourceLang
  if (typeof d.targetLang === 'string') targetLang.value = d.targetLang
  if (typeof d.translationProvider === 'string') translationProvider.value = d.translationProvider
  if (typeof d.ttsEngine === 'string') ttsEngine.value = d.ttsEngine
  if (typeof d.neuttsModel === 'string') neuttsModel.value = d.neuttsModel
  if (typeof d.kokoroVoice === 'string') kokoroVoice.value = d.kokoroVoice
  if (typeof d.subtitlesAlreadyTranslated === 'boolean') subtitlesAlreadyTranslated.value = d.subtitlesAlreadyTranslated
  if (typeof d.burnSubtitles === 'boolean') burnSubtitles.value = d.burnSubtitles
  if (typeof d.autoRender === 'boolean') autoRender.value = d.autoRender
  if (typeof d.maxSpeedupRatio === 'number') maxSpeedupRatio.value = d.maxSpeedupRatio
  if (typeof d.duckingDb === 'number') duckingDb.value = d.duckingDb
  if (typeof d.llmBaseUrl === 'string') llmBaseUrl.value = d.llmBaseUrl
  if (typeof d.llmModel === 'string') llmModel.value = d.llmModel
  if (typeof d.pronunciationLexiconText === 'string') pronunciationLexiconText.value = d.pronunciationLexiconText
  if (typeof d.userAgent === 'string') userAgent.value = d.userAgent
  if (includeSecrets) {
    if (typeof d.rememberSecrets === 'boolean') rememberSecrets.value = d.rememberSecrets
    if (d.rememberSecrets) {
      if (typeof d.translationApiKey === 'string') translationApiKey.value = d.translationApiKey
      if (typeof d.hfToken === 'string') hfToken.value = d.hfToken
    }
  }
}

async function loadSettings() {
  if (!import.meta.client) return
  isHydratingSettings = true
  try {
    try {
      const remote = await $fetch<Record<string, unknown>>(`${config.public.apiBase}/api/settings`)
      if (remote && Object.keys(remote).length > 0) {
        applySettingsObject(remote, false)
      }
    } catch {
      // Fallback to localStorage if API is unavailable
    }
    const raw = localStorage.getItem('ngom_form_settings')
    if (raw) {
      const local = JSON.parse(raw) as Record<string, unknown>
      applySettingsObject(local, true)
    }
  } catch {
    // ignore corrupted storage
  } finally {
    isHydratingSettings = false
  }
}

function saveSettings() {
  if (!import.meta.client || isHydratingSettings) return
  const publicPrefs = {
    sourceMode: sourceMode.value,
    sourceUrl: sourceUrl.value,
    sourceLang: sourceLang.value,
    targetLang: targetLang.value,
    translationProvider: translationProvider.value,
    ttsEngine: ttsEngine.value,
    neuttsModel: neuttsModel.value,
    kokoroVoice: kokoroVoice.value,
    subtitlesAlreadyTranslated: subtitlesAlreadyTranslated.value,
    burnSubtitles: burnSubtitles.value,
    autoRender: autoRender.value,
    maxSpeedupRatio: maxSpeedupRatio.value,
    duckingDb: duckingDb.value,
    llmBaseUrl: llmBaseUrl.value,
    llmModel: llmModel.value,
    pronunciationLexiconText: pronunciationLexiconText.value,
    userAgent: userAgent.value,
  }
  const localData = {
    ...publicPrefs,
    rememberSecrets: rememberSecrets.value,
    translationApiKey: rememberSecrets.value ? translationApiKey.value : '',
    hfToken: rememberSecrets.value ? hfToken.value : '',
  }
  try {
    localStorage.setItem('ngom_form_settings', JSON.stringify(localData))
  } catch {
    // ignore quota errors
  }
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(() => {
    $fetch(`${config.public.apiBase}/api/settings`, {
      method: 'PUT',
      body: publicPrefs,
    }).catch(() => {
      // ignore background save errors
    })
  }, 400)
}

async function resetLocalSettings() {
  if (import.meta.client) {
    localStorage.removeItem('ngom_form_settings')
  }
  llmBaseUrl.value = ''
  llmModel.value = ''
  translationApiKey.value = ''
  hfToken.value = ''
  pronunciationLexiconText.value = ''
  userAgent.value = ''
  rememberSecrets.value = false
  try {
    await $fetch(`${config.public.apiBase}/api/settings`, {
      method: 'PUT',
      body: {},
    })
  } catch {
    // ignore
  }
}

watch(
  () => ({
    sourceMode: sourceMode.value,
    sourceUrl: sourceUrl.value,
    sourceLang: sourceLang.value,
    targetLang: targetLang.value,
    translationProvider: translationProvider.value,
    ttsEngine: ttsEngine.value,
    neuttsModel: neuttsModel.value,
    kokoroVoice: kokoroVoice.value,
    subtitlesAlreadyTranslated: subtitlesAlreadyTranslated.value,
    burnSubtitles: burnSubtitles.value,
    autoRender: autoRender.value,
    maxSpeedupRatio: maxSpeedupRatio.value,
    duckingDb: duckingDb.value,
    llmBaseUrl: llmBaseUrl.value,
    llmModel: llmModel.value,
    rememberSecrets: rememberSecrets.value,
    translationApiKey: rememberSecrets.value ? translationApiKey.value : '',
    hfToken: rememberSecrets.value ? hfToken.value : '',
    pronunciationLexiconText: pronunciationLexiconText.value,
    userAgent: userAgent.value,
  }),
  saveSettings,
  { deep: true },
)

const sourceLanguages = [
  { label: 'Détection automatique (Whisper)', value: 'auto' },
  { label: 'Anglais (en)', value: 'en' },
  { label: 'Français (fr)', value: 'fr' },
  { label: 'Espagnol (es)', value: 'es' },
  { label: 'Allemand (de)', value: 'de' },
  { label: 'Portugais (pt)', value: 'pt' },
  { label: 'Italien (it)', value: 'it' },
  { label: 'Coréen (ko)', value: 'ko' },
  { label: 'Chinois (zh)', value: 'zh' },
  { label: 'Japonais (ja)', value: 'ja' },
]

// 9 languages natively supported by NeuTTS Mini 1
const targetLanguages = sourceLanguages.filter((l) => l.value !== 'auto')

const providers = [
  { label: 'LLM Local / Compatible OpenAI (Ollama, vLLM, LM Studio)', value: 'local' },
  { label: 'OpenRouter API (modèles unifiés)', value: 'openrouter' },
  { label: 'Google Gemini API', value: 'gemini' },
  { label: 'OpenAI API', value: 'openai' },
  { label: 'DeepL API', value: 'deepl' },
]

function onVideoSelected(event: Event) {
  const input = event.target as HTMLInputElement
  videoFile.value = input.files?.[0] ?? null
}

function onSubtitleSelected(event: Event) {
  const input = event.target as HTMLInputElement
  subtitleFile.value = input.files?.[0] ?? null
}

function onCookiesSelected(event: Event) {
  const input = event.target as HTMLInputElement
  cookiesFile.value = input.files?.[0] ?? null
}

const cookiesStatus = ref<{ has_cookies: boolean; expires_in_secs: number | null; updated_at: string | null }>({
  has_cookies: false,
  expires_in_secs: null,
  updated_at: null,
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

async function fetchCookiesStatus() {
  try {
    cookiesStatus.value = await $fetch(`${config.public.apiBase}/api/cookies`)
  } catch {
    // ignore
  }
}

async function deletePersistedCookies() {
  try {
    await $fetch(`${config.public.apiBase}/api/cookies`, { method: 'DELETE' })
    cookiesStatus.value = { has_cookies: false, expires_in_secs: null, updated_at: null }
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Impossible de supprimer les cookies.')
  }
}

async function cancelJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}/cancel`, { method: 'POST' })
    recentJobs.value = await $fetch<DubbingJob[]>(`${config.public.apiBase}/api/jobs`)
  } catch (err: unknown) {
    errorMsg.value = extractError(err, "Impossible d'annuler la tâche.")
  }
}

async function retryJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}/retry`, { method: 'POST' })
    await router.push(`/jobs/${id}`)
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Impossible de relancer la tâche.')
  }
}

onMounted(() => {
  fetchCookiesStatus()
})

async function submitJob() {
  errorMsg.value = null
  if (sourceMode.value === 'url' && !sourceUrl.value.trim()) {
    urlTouched.value = true
    errorMsg.value = 'Veuillez saisir une URL YouTube ou un lien vidéo direct.'
    return
  }
  if (sourceMode.value === 'upload' && !videoFile.value) {
    errorMsg.value = 'Veuillez sélectionner un fichier vidéo local.'
    return
  }

  isSubmitting.value = true
  try {
    const formData = new FormData()
    if (sourceMode.value === 'url') {
      formData.append('source_url', sourceUrl.value.trim())
    } else if (videoFile.value) {
      formData.append('video', videoFile.value)
    }

    if (subtitleFile.value) {
      formData.append('subtitle', subtitleFile.value)
    }

    if (cookiesFile.value) {
      formData.append('cookies', cookiesFile.value)
    }

    if (userAgent.value.trim()) {
      formData.append('user_agent', userAgent.value.trim())
    }

    formData.append('source_lang', sourceLang.value)
    formData.append('target_lang', targetLang.value)
    formData.append('translation_provider', translationProvider.value)
    formData.append('subtitles_already_translated', String(subtitlesAlreadyTranslated.value))
    formData.append('tts_engine', ttsEngine.value)
    if (ttsEngine.value === 'neutts') {
      formData.append('neutts_model', neuttsModel.value)
    } else if (ttsEngine.value === 'kokoro') {
      formData.append('kokoro_voice', kokoroVoice.value)
    } else if (ttsEngine.value === 'supertonic') {
      formData.append('supertonic_voice', supertonicVoice.value)
    }
    formData.append('skip_separation', String(skipSeparation.value))
    formData.append('burn_subtitles', String(burnSubtitles.value))
    formData.append('auto_render', String(autoRender.value))
    formData.append('max_speedup_ratio', String(maxSpeedupRatio.value))
    formData.append('ducking_db', String(duckingDb.value))
    if (llmBaseUrl.value.trim()) formData.append('llm_base_url', llmBaseUrl.value.trim())
    if (llmModel.value.trim()) formData.append('llm_model', llmModel.value.trim())
    if (translationApiKey.value.trim()) formData.append('api_key', translationApiKey.value.trim())
    if (hfToken.value.trim()) formData.append('hf_token', hfToken.value.trim())

    const lexiconMap: Record<string, string> = {}
    for (const rawLine of pronunciationLexiconText.value.split('\n')) {
      const line = rawLine.trim()
      if (!line || line.startsWith('#')) continue
      const eqIdx = line.indexOf('=')
      if (eqIdx > 0) {
        const word = line.slice(0, eqIdx).trim()
        const phonetic = line.slice(eqIdx + 1).trim()
        if (word && phonetic) lexiconMap[word] = phonetic
      }
    }
    if (Object.keys(lexiconMap).length > 0) {
      formData.append('pronunciation_lexicon', JSON.stringify(lexiconMap))
    }

    const job = await $fetch<DubbingJob>(`${config.public.apiBase}/api/jobs`, {
      method: 'POST',
      body: formData,
    })

    await router.push(`/jobs/${job.id}`)
  } catch (err: unknown) {
    errorMsg.value = extractError(err, 'Erreur lors de la création de la tâche.')
  } finally {
    isSubmitting.value = false
  }
}
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6">
    <div class="space-y-2">
      <h1 class="text-2xl font-bold tracking-tight text-white">
        Traduire et doubler une vidéo avec clonage vocal
      </h1>
      <p class="text-sm text-gray-400">
        Séparation voix/musique (Demucs), transcription &amp; diarisation (WhisperX), traduction configurable (Local ou Cloud) et clonage vocal CPU via NeuTTS.
      </p>
    </div>

    <UCard class="bg-gray-900 border-gray-800">
      <form method="POST" class="space-y-6" @submit.prevent="submitJob">
        <!-- Source Type Selector -->
        <fieldset class="space-y-2">
          <legend class="text-sm font-medium text-gray-200">Source vidéo</legend>
          <div class="flex gap-2">
            <UButton
              type="button"
              :variant="sourceMode === 'url' ? 'solid' : 'outline'"
              color="primary"
              icon="i-lucide-link"
              @click="sourceMode = 'url'"
            >
              URL YouTube / Vidéo
            </UButton>
            <UButton
              type="button"
              :variant="sourceMode === 'upload' ? 'solid' : 'outline'"
              color="primary"
              icon="i-lucide-upload"
              @click="sourceMode = 'upload'"
            >
              Fichier local
            </UButton>
          </div>
        </fieldset>

        <!-- URL Input -->
        <div v-if="sourceMode === 'url'" class="space-y-1.5">
          <label for="source_url" class="block text-sm font-medium text-gray-200">
            URL de la vidéo <span aria-hidden="true" class="text-red-400">*</span>
          </label>
          <UInput
            id="source_url"
            v-model="sourceUrl"
            name="source_url"
            type="url"
            placeholder="https://www.youtube.com/watch?v=..."
            autocorrect="off"
            autocapitalize="none"
            spellcheck="false"
            class="w-full"
            @blur="urlTouched = true"
          />
          <p v-if="urlTouched && !sourceUrl.trim()" class="text-xs text-red-400" role="alert">
            Une URL valide est requise.
          </p>
        </div>

        <!-- Local File Input -->
        <div v-else class="space-y-1.5">
          <label for="video_file" class="block text-sm font-medium text-gray-200">
            Fichier vidéo (.mp4, .mkv, .mov) <span aria-hidden="true" class="text-red-400">*</span>
          </label>
          <input
            id="video_file"
            name="video"
            type="file"
            accept="video/*"
            class="block w-full rounded-lg border border-gray-700 bg-gray-950 px-3 py-2 text-sm text-gray-300 file:mr-4 file:rounded-md file:border-0 file:bg-primary-600 file:px-3 file:py-1.5 file:text-xs file:font-semibold file:text-white hover:file:bg-primary-500"
            @change="onVideoSelected"
          >
        </div>

        <!-- Optional Subtitles -->
        <div class="space-y-1.5">
          <label for="subtitle_file" class="block text-sm font-medium text-gray-200">
            Sous-titres d'origine (optionnel — .srt ou .vtt)
          </label>
          <input
            id="subtitle_file"
            name="subtitle"
            type="file"
            accept=".srt,.vtt"
            class="block w-full rounded-lg border border-gray-700 bg-gray-950 px-3 py-2 text-sm text-gray-300 file:mr-4 file:rounded-md file:border-0 file:bg-gray-700 file:px-3 file:py-1.5 file:text-xs file:font-semibold file:text-white hover:file:bg-gray-600"
            @change="onSubtitleSelected"
          >
          <p class="text-xs text-gray-400">
            Si aucun sous-titre n'est fourni, Whisper transcrira automatiquement la piste vocale isolée.
          </p>
          <div v-if="subtitleFile" class="flex items-center justify-between pt-2">
            <label for="subtitles_already_translated" class="text-xs font-medium text-primary-300">
              Ces sous-titres sont déjà dans la langue cible (ignorer la traduction)
            </label>
            <USwitch
              id="subtitles_already_translated"
              v-model="subtitlesAlreadyTranslated"
              name="subtitles_already_translated"
            />
          </div>
        </div>

        <!-- Optional YouTube cookies (Netscape format) -->
        <div class="space-y-1.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <label for="cookies_file" class="block text-sm font-medium text-gray-200">
              Cookies YouTube (optionnel — fichier .txt au format Netscape)
            </label>
            <div v-if="cookiesStatus.has_cookies" class="flex items-center gap-2">
              <UBadge color="success" variant="soft" size="xs">
                Cookies actifs ({{ Math.ceil((cookiesStatus.expires_in_secs || 0) / 86400) }}j restants)
              </UBadge>
              <UButton
                type="button"
                variant="ghost"
                color="error"
                size="xs"
                icon="i-lucide-trash-2"
                @click="deletePersistedCookies"
              >
                Supprimer les cookies
              </UButton>
            </div>
          </div>
          <input
            id="cookies_file"
            name="cookies"
            type="file"
            accept=".txt"
            class="block w-full rounded-lg border border-gray-700 bg-gray-950 px-3 py-2 text-sm text-gray-300 file:mr-4 file:rounded-md file:border-0 file:bg-gray-700 file:px-3 file:py-1.5 file:text-xs file:font-semibold file:text-white hover:file:bg-gray-600"
            @change="onCookiesSelected"
          >
          <p class="text-xs text-gray-400">
            À fournir si YouTube renvoie une erreur 403. Exportez vos cookies au format Netscape (ex. avec l'extension "Get cookies.txt LOCALLY").
          </p>
        </div>

        <!-- Optional User-Agent for yt-dlp -->
        <div class="space-y-1.5">
          <label for="user_agent" class="block text-sm font-medium text-gray-200">
            User-Agent navigateur (optionnel — pour éviter le 403)
          </label>
          <UInput
            id="user_agent"
            v-model="userAgent"
            name="user_agent"
            type="text"
            placeholder="Mozilla/5.0 (X11; Linux x86_64) ..."
            class="w-full"
          />
          <p class="text-xs text-gray-400">
            Copiez le User-Agent complet de votre navigateur (about:support / chrome://version) pour accompagner les cookies.
          </p>
        </div>

        <!-- Languages & Translation Engine -->
        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <label for="source_lang" class="block text-sm font-medium text-gray-200">
              Langue d'origine
            </label>
            <USelect
              id="source_lang"
              v-model="sourceLang"
              name="source_lang"
              :items="sourceLanguages"
              class="w-full"
            />
          </div>

          <div class="space-y-1.5">
            <label for="target_lang" class="block text-sm font-medium text-gray-200">
              Langue cible
            </label>
            <USelect
              id="target_lang"
              v-model="targetLang"
              name="target_lang"
              :items="targetLanguages"
              class="w-full"
            />
          </div>
        </div>

        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <div class="space-y-1.5">
            <label for="translation_provider" class="block text-sm font-medium text-gray-200">
              Moteur de traduction
            </label>
            <USelect
              id="translation_provider"
              v-model="translationProvider"
              name="translation_provider"
              :items="providers"
              class="w-full"
            />
          </div>

          <div class="space-y-1.5">
            <label for="tts_engine" class="block text-sm font-medium text-gray-200">
              Moteur vocal (TTS)
            </label>
            <USelect
              id="tts_engine"
              v-model="ttsEngine"
              name="tts_engine"
              :items="ttsEngines"
              class="w-full"
            />
          </div>
        </div>

        <div v-if="ttsEngine === 'neutts'" class="space-y-1.5">
          <label for="neutts_model" class="block text-sm font-medium text-gray-200">
            Variant NeuTTS
          </label>
          <USelect
            id="neutts_model"
            v-model="neuttsModel"
            name="neutts_model"
            :items="neuttsModels"
            class="w-full"
          />
        </div>

        <div v-else-if="ttsEngine === 'kokoro'" class="space-y-1.5">
          <label for="kokoro_voice" class="block text-sm font-medium text-gray-200">
            Voix Kokoro ONNX
          </label>
          <USelect
            id="kokoro_voice"
            v-model="kokoroVoice"
            name="kokoro_voice"
            :items="kokoroVoices"
            class="w-full"
          />
        </div>

        <div v-else-if="ttsEngine === 'supertonic'" class="space-y-1.5">
          <label for="supertonic_voice" class="block text-sm font-medium text-gray-200">
            Voix Supertonic 3 ONNX (44.1 kHz — fallback Kokoro automatique pour zh)
          </label>
          <USelect
            id="supertonic_voice"
            v-model="supertonicVoice"
            name="supertonic_voice"
            :items="supertonicVoices"
            class="w-full"
          />
        </div>

        <!-- Fast Mode: Skip Vocal/Music Separation Toggle -->
        <div class="flex items-center justify-between rounded-lg border border-gray-800 bg-gray-950/60 p-3">
          <div>
            <p class="text-sm font-medium text-gray-200">Mode rapide (sans séparation musicale)</p>
            <p class="text-xs text-gray-400">
              Ignore MDX-Net pour les vidéos parlées sans musique (podcasts, cours, interviews).
            </p>
          </div>
          <USwitch v-model="skipSeparation" />
        </div>

        <!-- Burn Subtitles (Hardsubs) Toggle -->
        <div class="flex items-center justify-between rounded-lg border border-gray-800 bg-gray-950/60 p-3">
          <div>
            <label for="burn_subtitles" class="text-sm font-medium text-gray-200">
              Incruster les sous-titres dans la vidéo (hardsubs)
            </label>
            <p class="text-xs text-gray-400">
              Optionnel : grave les sous-titres traduits dans le MP4 via FFmpeg (sinon copie vidéo sans perte).
            </p>
          </div>
          <USwitch id="burn_subtitles" v-model="burnSubtitles" name="burn_subtitles" />
        </div>

        <!-- Studio Review Toggle -->
        <div class="flex items-center justify-between rounded-lg border border-gray-800 bg-gray-950/60 p-3">
          <div>
            <label for="auto_render" class="text-sm font-medium text-gray-200">
              Rendu automatique sans étape Studio
            </label>
            <p class="text-xs text-gray-400">
              Désactivé par défaut pour vous permettre de vérifier les voix et corriger la traduction avant le clonage NeuTTS.
            </p>
          </div>
          <USwitch id="auto_render" v-model="autoRender" name="auto_render" />
        </div>

        <UAlert
          v-if="errorMsg"
          color="error"
          variant="soft"
          icon="i-lucide-alert-circle"
          :title="errorMsg"
          role="alert"
        />

        <div class="flex flex-wrap items-center justify-between gap-3">
          <UModal v-model:open="settingsOpen">
            <UButton
              type="button"
              variant="outline"
              color="neutral"
              icon="i-lucide-sliders-horizontal"
            >
              Paramètres ({{ maxSpeedupRatio }}x / {{ duckingDb }} dB)
            </UButton>

            <template #content>
              <div class="p-6 space-y-4 bg-gray-900 text-gray-100">
                <h2 class="text-lg font-semibold text-white">Paramètres audio &amp; traduction</h2>
                <div class="space-y-1.5">
                  <label for="max_speedup_ratio" class="block text-sm font-medium text-gray-200">
                    Accélération maximale des phrases longues ({{ maxSpeedupRatio }}x)
                  </label>
                  <input
                    id="max_speedup_ratio"
                    v-model.number="maxSpeedupRatio"
                    type="range"
                    min="1.0"
                    max="1.8"
                    step="0.05"
                    class="w-full accent-primary-500"
                  >
                  <p class="text-xs text-gray-400">
                    Recommandé : 1.25x – 1.35x pour garder une voix naturelle avec pyrubberband.
                  </p>
                </div>

                <div class="space-y-1.5">
                  <label for="ducking_db" class="block text-sm font-medium text-gray-200">
                    Atténuation musique de fond / ducking ({{ duckingDb }} dB)
                  </label>
                  <input
                    id="ducking_db"
                    v-model.number="duckingDb"
                    type="range"
                    min="-12"
                    max="0"
                    step="0.5"
                    class="w-full accent-primary-500"
                  >
                </div>

                <div class="border-t border-gray-800 pt-3 space-y-3">
                  <p class="text-xs font-medium text-gray-300">
                    Surcharges dynamiques (non sauvegardées sur disque)
                  </p>
                  <div class="space-y-1">
                    <label for="llm_base_url" class="block text-xs text-gray-300">
                      URL Ollama / OpenAI-compatible (optionnel)
                    </label>
                    <UInput
                      id="llm_base_url"
                      v-model="llmBaseUrl"
                      placeholder="http://ollama:11434/v1"
                      autocorrect="off"
                      autocapitalize="none"
                      spellcheck="false"
                      class="w-full"
                    />
                  </div>
                  <div class="space-y-1">
                    <label for="llm_model" class="block text-xs text-gray-300">
                      Modèle LLM (optionnel)
                    </label>
                    <UInput
                      id="llm_model"
                      v-model="llmModel"
                      placeholder="llama3.2:3b / gemini-2.5-flash"
                      autocorrect="off"
                      autocapitalize="none"
                      spellcheck="false"
                      class="w-full"
                    />
                  </div>
                  <div class="space-y-1">
                    <label for="translation_api_key" class="block text-xs text-gray-300">
                      Clé API (OpenRouter / Gemini / OpenAI / DeepL / Compatible OpenAI — optionnel)
                    </label>
                    <UInput
                      id="translation_api_key"
                      v-model="translationApiKey"
                      type="password"
                      placeholder="Clé utilisée uniquement pour cette tâche (laisser vide si sans clé)"
                      autocomplete="off"
                      class="w-full"
                    />
                  </div>
                  <div class="space-y-1">
                    <label for="hf_token" class="block text-xs text-gray-300">
                      Token HuggingFace (optionnel — pour diarisation pyannote)
                    </label>
                    <UInput
                      id="hf_token"
                      v-model="hfToken"
                      type="password"
                      placeholder="hf_... (sinon fallback acoustique sans token)"
                      autocomplete="off"
                      class="w-full"
                    />
                  </div>
                  <div class="space-y-1">
                    <label for="pronunciation_lexicon" class="block text-xs text-gray-300">
                      Lexique phonétique TTS (optionnel — un mot par ligne : mot=phonétique)
                    </label>
                    <UTextarea
                      id="pronunciation_lexicon"
                      v-model="pronunciationLexiconText"
                      :rows="3"
                      placeholder="Ngom=Ngôme&#10;Docker=dokeur"
                      class="w-full text-xs"
                    />
                  </div>
                  <label class="flex items-center gap-2 text-xs text-gray-300 cursor-pointer pt-1">
                    <input
                      v-model="rememberSecrets"
                      type="checkbox"
                      class="rounded border-gray-700 bg-gray-950 text-primary-500"
                    >
                    <span>Mémoriser les clés API et le token HuggingFace dans ce navigateur</span>
                  </label>
                </div>

                <div class="flex items-center justify-between pt-2">
                  <UButton type="button" color="neutral" variant="ghost" size="sm" @click="resetLocalSettings">
                    Réinitialiser
                  </UButton>
                  <UButton type="button" color="primary" @click="settingsOpen = false">
                    Valider
                  </UButton>
                </div>
              </div>
            </template>
          </UModal>

          <UButton
            type="submit"
            size="lg"
            color="primary"
            icon="i-lucide-sparkles"
            :loading="isSubmitting"
            :disabled="isSubmitting"
          >
            Lancer l'analyse et la traduction
          </UButton>
        </div>
      </form>
    </UCard>

    <UCard v-if="recentJobs.length > 0" class="bg-gray-900 border-gray-800">
      <template #header>
        <h2 class="text-base font-semibold text-white">Projets récents</h2>
      </template>

      <div class="divide-y divide-gray-800">
        <div
          v-for="item in recentJobs"
          :key="item.id"
          class="flex flex-wrap items-center justify-between gap-3 py-3 first:pt-0 last:pb-0"
        >
          <div class="space-y-0.5">
            <NuxtLink
              :to="`/jobs/${item.id}`"
              class="text-sm font-medium text-primary-400 hover:underline"
            >
              {{ item.source_url || `Upload local (${item.id.slice(0, 8)})` }}
            </NuxtLink>
            <p class="text-xs text-gray-400">
              {{ item.source_lang }} → {{ item.target_lang }} · {{ item.translation_provider }}
            </p>
          </div>

          <div class="flex items-center gap-2">
            <UBadge color="neutral" variant="subtle" size="xs">
              {{ item.status }} ({{ item.progress }}%)
            </UBadge>
            <UButton
              v-if="!['completed', 'failed', 'ready_for_review'].includes(item.status)"
              type="button"
              variant="ghost"
              color="warning"
              size="xs"
              icon="i-lucide-square"
              aria-label="Annuler le projet"
              @click="cancelJob(item.id)"
            />
            <UButton
              v-if="item.status === 'failed'"
              type="button"
              variant="ghost"
              color="primary"
              size="xs"
              icon="i-lucide-rotate-ccw"
              aria-label="Relancer le projet"
              @click="retryJob(item.id)"
            />
            <UButton
              type="button"
              variant="ghost"
              color="error"
              size="xs"
              icon="i-lucide-trash-2"
              aria-label="Supprimer le projet"
              @click="deleteJob(item.id)"
            />
          </div>
        </div>
      </div>
    </UCard>
  </div>
</template>
