<script setup lang="ts">
import type { DubbingJob } from '~/types/dubbing'

const config = useRuntimeConfig()
const router = useRouter()
const notify = useNotify()

const sourceMode = ref<'url' | 'upload'>('url')
const sourceUrl = ref('')
const videoFile = ref<File | null>(null)
const subtitleFile = ref<File | null>(null)
const cookiesFile = ref<File | null>(null)
const userAgent = ref('')

const sourceLang = ref('auto')
const targetLang = ref('fr')
const translationProvider = ref('local')
const ttsEngine = ref('supertonic')
const neuttsModel = ref('neuphonic/neutts-mini-1')
const kokoroVoice = ref('ff_siwis')
const supertonicVoice = ref('F1')
const skipSeparation = ref(false)
const subtitlesAlreadyTranslated = ref(false)
const burnSubtitles = ref(false)
const autoRender = ref(false)
const advancedOpen = ref(false)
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
  { label: 'Supertonic 3 ONNX (recommandé CPU, 31 langues)', value: 'supertonic' },
  { label: 'NeuTTS (clonage vocal multi-voix)', value: 'neutts' },
  { label: 'Kokoro ONNX (rapide CPU, voix fixes)', value: 'kokoro' },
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
const urlTouched = ref(false)
const recentJobs = ref<DubbingJob[]>([])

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

const targetLanguages = sourceLanguages.filter((l) => l.value !== 'auto')

const providers = [
  { label: 'LLM Local / Compatible OpenAI (Ollama, vLLM)', value: 'local' },
  { label: 'OpenRouter API (modèles unifiés)', value: 'openrouter' },
  { label: 'Google Gemini API', value: 'gemini' },
  { label: 'OpenAI API', value: 'openai' },
  { label: 'DeepL API', value: 'deepl' },
]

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

async function fetchRecentJobs() {
  try {
    recentJobs.value = await $fetch<DubbingJob[]>(`${config.public.apiBase}/api/jobs`)
  } catch {
    // API might not be reachable during initial load
  }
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
    notify.success('Cookies YouTube supprimés')
  } catch (err: unknown) {
    notify.error('Erreur', extractError(err, 'Impossible de supprimer les cookies.'))
  }
}

async function cancelJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}/cancel`, { method: 'POST' })
    await fetchRecentJobs()
    notify.info('Tâche annulée')
  } catch (err: unknown) {
    notify.error('Erreur', extractError(err, "Impossible d'annuler la tâche."))
  }
}

async function retryJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}/retry`, { method: 'POST' })
    await router.push(`/jobs/${id}`)
  } catch (err: unknown) {
    notify.error('Erreur', extractError(err, 'Impossible de relancer la tâche.'))
  }
}

async function deleteJob(id: string) {
  try {
    await $fetch(`${config.public.apiBase}/api/jobs/${id}`, { method: 'DELETE' })
    recentJobs.value = recentJobs.value.filter((j) => j.id !== id)
    notify.success('Projet supprimé')
  } catch {
    notify.error('Erreur', 'Impossible de supprimer ce projet.')
  }
}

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
      // Fallback to localStorage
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
    }).catch(() => {})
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
  notify.info('Paramètres locaux réinitialisés')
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

onMounted(() => {
  fetchRecentJobs()
  loadSettings()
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
    errorMsg.value = 'Veuillez sélectionner ou déposer un fichier vidéo local.'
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
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Doublage IA &amp; Clonage Vocal
        </h1>
        <p class="mt-1 text-sm text-gray-400">
          Importez une vidéo ou collez un lien, choisissez la langue cible et lancez la traduction.
        </p>
      </div>

      <UButton
        type="button"
        variant="outline"
        color="neutral"
        size="sm"
        icon="i-lucide-sliders-horizontal"
        @click="settingsOpen = true"
      >
        Audio &amp; Clés ({{ maxSpeedupRatio }}x · {{ duckingDb }} dB)
      </UButton>
    </div>

    <!-- Main 2-column Studio Grid -->
    <div class="grid grid-cols-1 gap-6 xl:grid-cols-12">
      <!-- Express Form (Left / Center) -->
      <div class="xl:col-span-8">
        <UCard class="border-gray-800/80 bg-gray-900/70">
          <form method="POST" class="space-y-5" @submit.prevent="submitJob">
            <!-- Source Switcher -->
            <div class="flex items-center justify-between gap-3">
              <span class="text-sm font-medium text-gray-200">Source vidéo</span>
              <div class="inline-flex rounded-lg border border-gray-800 bg-gray-950 p-1">
                <button
                  type="button"
                  class="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer"
                  :class="sourceMode === 'url' ? 'bg-primary-600 text-white' : 'text-gray-400 hover:text-gray-200'"
                  @click="sourceMode = 'url'"
                >
                  <UIcon name="i-lucide-link" class="size-3.5" />
                  Lien YouTube / URL
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer"
                  :class="sourceMode === 'upload' ? 'bg-primary-600 text-white' : 'text-gray-400 hover:text-gray-200'"
                  @click="sourceMode = 'upload'"
                >
                  <UIcon name="i-lucide-upload" class="size-3.5" />
                  Fichier local
                </button>
              </div>
            </div>

            <!-- URL Input -->
            <div v-if="sourceMode === 'url'" class="space-y-1.5">
              <UInput
                id="source_url"
                v-model="sourceUrl"
                name="source_url"
                type="url"
                size="lg"
                icon="i-lucide-globe"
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

            <!-- Local Video Dropzone -->
            <FileDropzone
              v-else
              v-model="videoFile"
              accept="video/*"
              icon="i-lucide-video"
              label="Déposez une vidéo ici ou cliquez pour parcourir"
              hint="Formats supportés : MP4, MKV, MOV, WebM"
            />

            <!-- Languages Row -->
            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <UFormField label="Langue d'origine">
                <USelect
                  id="source_lang"
                  v-model="sourceLang"
                  :items="sourceLanguages"
                  class="w-full"
                />
              </UFormField>

              <UFormField label="Langue cible">
                <USelect
                  id="target_lang"
                  v-model="targetLang"
                  :items="targetLanguages"
                  class="w-full"
                />
              </UFormField>
            </div>

            <!-- Engines Row -->
            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <UFormField label="Moteur de traduction">
                <USelect
                  id="translation_provider"
                  v-model="translationProvider"
                  :items="providers"
                  class="w-full"
                />
              </UFormField>

              <UFormField label="Moteur vocal (TTS)">
                <USelect
                  id="tts_engine"
                  v-model="ttsEngine"
                  :items="ttsEngines"
                  class="w-full"
                />
              </UFormField>
            </div>

            <!-- Voice / Model Selector -->
            <UFormField v-if="ttsEngine === 'neutts'" label="Variant NeuTTS">
              <USelect v-model="neuttsModel" :items="neuttsModels" class="w-full" />
            </UFormField>
            <UFormField v-else-if="ttsEngine === 'kokoro'" label="Voix Kokoro ONNX">
              <USelect v-model="kokoroVoice" :items="kokoroVoices" class="w-full" />
            </UFormField>
            <UFormField v-else-if="ttsEngine === 'supertonic'" label="Voix Supertonic 3 ONNX (44.1 kHz)">
              <USelect v-model="supertonicVoice" :items="supertonicVoices" class="w-full" />
            </UFormField>

            <!-- Progressive Disclosure: Advanced Options -->
            <div class="rounded-xl border border-gray-800/80 bg-gray-950/40">
              <button
                type="button"
                class="flex w-full items-center justify-between px-4 py-3 text-left text-xs font-medium text-gray-300 hover:text-white cursor-pointer"
                :aria-expanded="advancedOpen"
                @click="advancedOpen = !advancedOpen"
              >
                <span class="flex items-center gap-2">
                  <UIcon name="i-lucide-settings-2" class="size-4 text-gray-400" />
                  Options avancées (sous-titres, cookies YouTube, mode rapide, hardsubs)
                </span>
                <div class="flex items-center gap-2">
                  <UBadge v-if="cookiesStatus.has_cookies" color="success" variant="soft" size="xs">
                    Cookies actifs
                  </UBadge>
                  <UIcon
                    name="i-lucide-chevron-down"
                    class="size-4 text-gray-400 transition-transform"
                    :class="{ 'rotate-180': advancedOpen }"
                  />
                </div>
              </button>

              <div v-if="advancedOpen" class="space-y-4 border-t border-gray-800/80 p-4">
                <!-- Optional Subtitles -->
                <div class="space-y-2">
                  <FileDropzone
                    v-model="subtitleFile"
                    accept=".srt,.vtt"
                    compact
                    icon="i-lucide-captions"
                    label="Sous-titres d'origine (.srt / .vtt — optionnel)"
                    hint="Sinon Whisper transcrit automatiquement l'audio."
                  />
                  <div v-if="subtitleFile" class="flex items-center justify-between rounded-lg bg-gray-900/60 px-3 py-2">
                    <label for="subtitles_already_translated" class="text-xs text-primary-300">
                      Sous-titres déjà traduits (ignorer l'étape de traduction)
                    </label>
                    <USwitch id="subtitles_already_translated" v-model="subtitlesAlreadyTranslated" />
                  </div>
                </div>

                <!-- Cookies & User-Agent -->
                <div class="space-y-2">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="text-xs font-medium text-gray-300">Cookies YouTube (Netscape .txt)</span>
                    <div v-if="cookiesStatus.has_cookies" class="flex items-center gap-2">
                      <UBadge color="success" variant="soft" size="xs">
                        {{ Math.ceil((cookiesStatus.expires_in_secs || 0) / 86400) }}j restants
                      </UBadge>
                      <UButton
                        type="button"
                        variant="ghost"
                        color="error"
                        size="xs"
                        icon="i-lucide-trash-2"
                        @click="deletePersistedCookies"
                      >
                        Supprimer
                      </UButton>
                    </div>
                  </div>
                  <FileDropzone
                    v-model="cookiesFile"
                    accept=".txt"
                    compact
                    icon="i-lucide-cookie"
                    label="Importer cookies.txt (anti-403 YouTube)"
                  />
                  <UInput
                    v-model="userAgent"
                    size="sm"
                    placeholder="User-Agent navigateur (optionnel — Mozilla/5.0...)"
                    class="w-full"
                  />
                </div>

                <!-- Mode Switches -->
                <div class="grid gap-2.5 sm:grid-cols-3">
                  <div class="flex items-center justify-between gap-2 rounded-lg border border-gray-800 bg-gray-900/60 p-3">
                    <div>
                      <p class="text-xs font-medium text-gray-200">Mode rapide</p>
                      <p class="text-[11px] text-gray-400">Sans séparation musicale</p>
                    </div>
                    <USwitch v-model="skipSeparation" />
                  </div>

                  <div class="flex items-center justify-between gap-2 rounded-lg border border-gray-800 bg-gray-900/60 p-3">
                    <div>
                      <p class="text-xs font-medium text-gray-200">Hardsubs</p>
                      <p class="text-[11px] text-gray-400">Incruster sous-titres</p>
                    </div>
                    <USwitch v-model="burnSubtitles" />
                  </div>

                  <div class="flex items-center justify-between gap-2 rounded-lg border border-gray-800 bg-gray-900/60 p-3">
                    <div>
                      <p class="text-xs font-medium text-gray-200">Rendu auto</p>
                      <p class="text-[11px] text-gray-400">Ignorer l'étape Studio</p>
                    </div>
                    <USwitch v-model="autoRender" />
                  </div>
                </div>
              </div>
            </div>

            <UAlert
              v-if="errorMsg"
              color="error"
              variant="soft"
              icon="i-lucide-alert-circle"
              :title="errorMsg"
              role="alert"
            />

            <div class="flex items-center justify-end">
              <UButton
                type="submit"
                size="lg"
                color="primary"
                icon="i-lucide-sparkles"
                :loading="isSubmitting"
                :disabled="isSubmitting"
                class="w-full sm:w-auto"
              >
                Lancer l'analyse et la traduction
              </UButton>
            </div>
          </form>
        </UCard>
      </div>

      <!-- Recent Jobs (Right Column) -->
      <div class="xl:col-span-4">
        <DubbingRecentJobsList
          :jobs="recentJobs"
          @cancel="cancelJob"
          @retry="retryJob"
          @delete="deleteJob"
        />
      </div>
    </div>

    <!-- Audio, LLM & Lexicon Modal -->
    <UModal v-model:open="settingsOpen" title="Paramètres audio, LLM & lexique">
      <template #body>
        <div class="space-y-4">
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
              class="w-full"
            >
            <p class="text-xs text-gray-400">
              Recommandé : 1.25x – 1.35x pour garder une voix naturelle.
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
              class="w-full"
            >
          </div>

          <div class="space-y-3 border-t border-gray-800 pt-3">
            <p class="text-xs font-medium text-gray-300">
              Surcharges dynamiques (non sauvegardées sur disque)
            </p>
            <UFormField label="URL Ollama / OpenAI-compatible (optionnel)">
              <UInput
                v-model="llmBaseUrl"
                placeholder="http://ollama:11434/v1"
                autocorrect="off"
                autocapitalize="none"
                spellcheck="false"
                class="w-full"
              />
            </UFormField>
            <UFormField label="Modèle LLM (optionnel)">
              <UInput
                v-model="llmModel"
                placeholder="llama3.2:3b / gemini-2.5-flash"
                autocorrect="off"
                autocapitalize="none"
                spellcheck="false"
                class="w-full"
              />
            </UFormField>
            <UFormField label="Clé API traduction (optionnel)">
              <UInput
                v-model="translationApiKey"
                type="password"
                placeholder="Clé utilisée uniquement pour cette tâche"
                autocomplete="off"
                class="w-full"
              />
            </UFormField>
            <UFormField label="Token HuggingFace (optionnel — diarisation pyannote)">
              <UInput
                v-model="hfToken"
                type="password"
                placeholder="hf_... (sinon fallback acoustique)"
                autocomplete="off"
                class="w-full"
              />
            </UFormField>
            <UFormField label="Lexique phonétique TTS (mot=phonétique)">
              <UTextarea
                v-model="pronunciationLexiconText"
                :rows="3"
                placeholder="Ngom=Ngôme&#10;Docker=dokeur"
                class="w-full text-xs"
              />
            </UFormField>
            <UCheckbox
              v-model="rememberSecrets"
              label="Mémoriser les clés API et le token HuggingFace dans ce navigateur"
            />
          </div>
        </div>
      </template>

      <template #footer>
        <div class="flex w-full items-center justify-between">
          <UButton type="button" color="neutral" variant="ghost" size="sm" @click="resetLocalSettings">
            Réinitialiser
          </UButton>
          <UButton type="button" color="primary" @click="settingsOpen = false">
            Valider
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
