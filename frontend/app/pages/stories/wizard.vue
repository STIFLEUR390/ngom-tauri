<script setup lang="ts">
import { getProject, listProjects, updateProject } from '~/lib/ipc/projects'
import { listPlatformPresets, updateProjectAnimation } from '~/lib/ipc/platform'
import { listStylePresets } from '~/lib/ipc/styles'
import { listLocalTtsVoices } from '~/lib/ipc/local_tts'
import { getScript, splitScriptText } from '~/lib/ipc/script'
import { generateStoryboard, getStoryboard } from '~/lib/ipc/storyboard'
import { generateEpisodeVoice } from '~/lib/ipc/voice'
import { generateEpisodeImages } from '~/lib/ipc/production'
import { mixEpisodeSoundtrack } from '~/lib/ipc/soundtrack'
import { startRender } from '~/lib/ipc/render'
import { getIpcErrorMessage } from '~/lib/ipc/client'
import type {
  LocalTtsVoice,
  PlatformPreset,
  Project,
  ScriptManifest,
  StoryboardResult,
  StylePreset,
} from '~/lib/ipc/types'

const route = useRoute()
const router = useRouter()
const notify = useNotify()

const projects = ref<Project[]>([])
const selectedProjectId = ref<string>((route.query.projectId as string) || '')
const project = ref<Project | null>(null)
const styles = ref<StylePreset[]>([])
const platforms = ref<PlatformPreset[]>([])
const localVoices = ref<LocalTtsVoice[]>([])

const step = ref(1)
const sourceText = ref('')
const selectedStyleId = ref<string | null>(null)
const selectedPlatformId = ref<string>('platform-tiktok')
const selectedVoiceId = ref<string | null>(null)
const targetDurationSec = ref(60)
const animationPreset = ref('ken-burns')

const scriptManifest = ref<ScriptManifest | null>(null)
const selectedEpisodeId = ref<string>('')
const storyboard = ref<StoryboardResult | null>(null)

const busy = ref(false)
const productionProgressLabel = ref<string | null>(null)
const errorMsg = ref<string | null>(null)

const wordCount = computed(() => {
  const words = sourceText.value.trim().split(/\s+/).filter(Boolean)
  return words.length
})

const wizardSteps = [
  { num: 1, title: 'Cadrage & Texte', icon: 'i-lucide-sliders-horizontal' },
  { num: 2, title: 'Scénario IA', icon: 'i-lucide-scroll-text' },
  { num: 3, title: 'Storyboard & Rendu', icon: 'i-lucide-clapperboard' },
]

async function loadInitial() {
  try {
    const [pList, sList, platList, vList] = await Promise.all([
      listProjects(),
      listStylePresets(),
      listPlatformPresets(),
      listLocalTtsVoices(),
    ])
    projects.value = pList
    styles.value = sList
    platforms.value = platList
    localVoices.value = vList
    if (!selectedProjectId.value && pList.length > 0) {
      selectedProjectId.value = pList[0].id
    }
    if (selectedProjectId.value) {
      await loadProject(selectedProjectId.value)
    }
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function loadProject(id: string) {
  if (!id) return
  errorMsg.value = null
  try {
    const p = await getProject(id)
    project.value = p
    sourceText.value = p.sourceText ?? ''
    selectedStyleId.value = p.stylePresetId ?? styles.value[0]?.id ?? null
    selectedPlatformId.value = p.platformPresetId ?? platforms.value[0]?.id ?? 'platform-tiktok'
    selectedVoiceId.value = p.voiceProfileId ?? localVoices.value.find((v) => v.downloaded)?.id ?? null

    const manifest = await getScript(id)
    scriptManifest.value = manifest
    if (manifest.episodes.length > 0) {
      selectedEpisodeId.value = manifest.episodes[0].id
      storyboard.value = await getStoryboard(selectedEpisodeId.value).catch(() => null)
    }
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function saveFramingAndSplit() {
  if (!project.value) return
  busy.value = true
  errorMsg.value = null
  try {
    await updateProject(project.value.id, {
      sourceText: sourceText.value,
      stylePresetId: selectedStyleId.value,
      platformPresetId: selectedPlatformId.value,
      voiceProfileId: selectedVoiceId.value,
    })
    await updateProjectAnimation(project.value.id, {
      animationPresetId: animationPreset.value,
    }).catch(() => {})

    const manifest = await splitScriptText({
      projectId: project.value.id,
      sourceText: sourceText.value,
      targetDurationSeconds: targetDurationSec.value,
    })
    scriptManifest.value = manifest
    if (manifest.episodes.length > 0) {
      selectedEpisodeId.value = manifest.episodes[0].id
    }
    notify.success(`${manifest.episodes.length} épisode(s) généré(s)`)
    step.value = 2
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    busy.value = false
  }
}

async function handleGenerateStoryboard() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  errorMsg.value = null
  try {
    storyboard.value = await generateStoryboard(selectedEpisodeId.value)
    notify.success(`${storyboard.value.shots.length} plan(s) généré(s)`)
    step.value = 3
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    busy.value = false
  }
}

async function handleRunProduction() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  errorMsg.value = null
  try {
    productionProgressLabel.value = 'Génération des voix off...'
    await generateEpisodeVoice(selectedEpisodeId.value, {
      voiceProfileId: selectedVoiceId.value,
    })
    productionProgressLabel.value = 'Génération des images (lots de 3)...'
    await generateEpisodeImages(selectedEpisodeId.value)
    productionProgressLabel.value = 'Mixage bande son...'
    await mixEpisodeSoundtrack(selectedEpisodeId.value).catch(() => {})
    productionProgressLabel.value = 'Lancement du rendu vidéo 9:16...'
    await startRender({
      episodeId: selectedEpisodeId.value,
      platformPresetIds: [selectedPlatformId.value],
      includeSubtitles: true,
    })
    notify.success('Production lancée dans le Studio')
    router.push(`/stories/studio?projectId=${selectedProjectId.value}`)
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    busy.value = false
    productionProgressLabel.value = null
  }
}

function canJumpToStep(num: number): boolean {
  if (num === 1) return true
  if (num === 2) return Boolean(scriptManifest.value?.episodes.length)
  if (num === 3) return Boolean(storyboard.value?.shots.length)
  return false
}

watch(selectedProjectId, (id) => {
  if (id) loadProject(id)
})

onMounted(() => {
  loadInitial()
})
</script>

<template>
  <div class="mx-auto max-w-5xl space-y-6">
    <!-- Header -->
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">Assistant de création</h1>
        <p class="mt-1 text-sm text-gray-400">
          Transformez votre récit en épisode 9:16 prêt à publier en 3 étapes.
        </p>
      </div>
      <div class="flex items-center gap-2">
        <USelect
          v-model="selectedProjectId"
          :items="projects.map((p) => ({ label: p.name, value: p.id }))"
          placeholder="Choisir un projet..."
          class="w-60"
        />
        <UButton
          v-if="selectedProjectId"
          :to="`/stories/studio?projectId=${selectedProjectId}`"
          variant="soft"
          icon="i-lucide-film"
        >
          Studio
        </UButton>
      </div>
    </div>

    <!-- Interactive 3-Step Stepper -->
    <div class="grid grid-cols-3 gap-3">
      <button
        v-for="s in wizardSteps"
        :key="s.num"
        type="button"
        :disabled="!canJumpToStep(s.num)"
        class="flex items-center gap-3 rounded-xl border p-3 text-left transition-colors"
        :class="[
          step === s.num
            ? 'border-primary-500/60 bg-primary-500/10 text-white'
            : canJumpToStep(s.num)
              ? 'border-gray-800 bg-gray-900/60 text-gray-300 hover:border-gray-700 cursor-pointer'
              : 'border-gray-800/50 bg-gray-900/30 text-gray-600 cursor-not-allowed',
        ]"
        @click="canJumpToStep(s.num) && (step = s.num)"
      >
        <div
          class="flex size-8 shrink-0 items-center justify-center rounded-lg text-xs font-bold"
          :class="step >= s.num ? 'bg-primary-600 text-white' : 'bg-gray-800 text-gray-400'"
        >
          {{ s.num }}
        </div>
        <div class="min-w-0">
          <p class="truncate text-xs font-semibold">{{ s.title }}</p>
        </div>
      </button>
    </div>

    <UAlert v-if="errorMsg" color="error" variant="soft" :title="errorMsg" icon="i-lucide-alert-circle" />
    <UAlert v-if="productionProgressLabel" color="info" variant="soft" :title="productionProgressLabel" icon="i-lucide-loader-2" />

    <!-- Étape 1 : Cadrage -->
    <UCard v-if="step === 1" class="border-gray-800/80 bg-gray-900/70">
      <template #header>
        <h2 class="font-semibold text-white">1. Cadrage du projet et texte source</h2>
      </template>

      <div class="space-y-4">
        <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <UFormField label="Plateforme cible">
            <USelect
              v-model="selectedPlatformId"
              :items="platforms.map((p) => ({ label: p.name, value: p.id }))"
              class="w-full"
            />
          </UFormField>

          <UFormField label="Style visuel">
            <USelect
              v-model="selectedStyleId"
              :items="styles.map((s) => ({ label: s.name, value: s.id }))"
              class="w-full"
            />
          </UFormField>

          <UFormField label="Voix off locale">
            <USelect
              v-model="selectedVoiceId"
              :items="localVoices.map((v) => ({ label: `${v.label}${v.downloaded ? '' : ' (à télécharger)'}`, value: v.id }))"
              placeholder="Voix par défaut"
              class="w-full"
            />
          </UFormField>

          <UFormField label="Durée cible (sec)">
            <UInput v-model.number="targetDurationSec" type="number" :min="15" :max="180" class="w-full" />
          </UFormField>
        </div>

        <UFormField label="Texte du conte / récit">
          <UTextarea
            v-model="sourceText"
            :rows="10"
            placeholder="Collez ou éditez le texte de votre histoire..."
            class="w-full"
          />
          <template #hint>
            <span class="text-xs text-gray-400">{{ wordCount }} mot(s) · {{ sourceText.length }} caractère(s)</span>
          </template>
        </UFormField>

        <div class="flex justify-end gap-2">
          <UButton
            color="primary"
            icon="i-lucide-sparkles"
            :loading="busy"
            :disabled="!project || !sourceText.trim()"
            @click="saveFramingAndSplit"
          >
            Découper le scénario avec l’IA
          </UButton>
        </div>
      </div>
    </UCard>

    <!-- Étape 2 : Scénario -->
    <UCard v-if="step === 2 && scriptManifest" class="border-gray-800/80 bg-gray-900/70">
      <template #header>
        <div class="flex items-center justify-between">
          <h2 class="font-semibold text-white">
            2. Scénario généré ({{ scriptManifest.episodes.length }} épisode(s))
          </h2>
          <UButton size="xs" variant="ghost" @click="step = 1">← Retour cadrage</UButton>
        </div>
      </template>

      <div class="space-y-4">
        <div
          v-for="ep in scriptManifest.episodes"
          :key="ep.id"
          class="rounded-xl border border-gray-800 bg-gray-950/60 p-4 space-y-3"
        >
          <div class="flex items-center justify-between">
            <span class="font-semibold text-white">{{ ep.title }}</span>
            <UBadge color="primary" variant="subtle" size="xs">{{ ep.scenes.length }} scène(s)</UBadge>
          </div>
          <div v-for="sc in ep.scenes" :key="sc.id" class="border-l-2 border-primary-500/40 pl-3 text-xs space-y-1.5">
            <div class="font-medium text-gray-200">{{ sc.title }}</div>
            <p v-for="line in sc.lines" :key="line.id" class="text-gray-400">
              <span class="font-medium text-primary-400">{{ line.speaker }}:</span> {{ line.text }}
            </p>
          </div>
        </div>

        <div class="flex justify-end gap-2">
          <UButton
            color="primary"
            icon="i-lucide-layout-grid"
            :loading="busy"
            @click="handleGenerateStoryboard"
          >
            Générer le storyboard
          </UButton>
        </div>
      </div>
    </UCard>

    <!-- Étape 3 : Storyboard & Lancement -->
    <UCard v-if="step === 3 && storyboard" class="border-gray-800/80 bg-gray-900/70">
      <template #header>
        <div class="flex items-center justify-between">
          <h2 class="font-semibold text-white">3. Storyboard prêt ({{ storyboard.shots.length }} plans)</h2>
          <UButton size="xs" variant="ghost" @click="step = 2">← Retour scénario</UButton>
        </div>
      </template>

      <div class="space-y-4">
        <div class="grid gap-3 md:grid-cols-3">
          <div
            v-for="shot in storyboard.shots"
            :key="shot.id"
            class="rounded-xl border border-gray-800 bg-gray-950/60 p-3 text-xs space-y-1.5"
          >
            <div class="flex items-center justify-between">
              <span class="font-semibold text-white">Plan #{{ shot.position }}</span>
              <UBadge color="neutral" variant="soft" size="xs">{{ (shot.durationMs / 1000).toFixed(1) }} s</UBadge>
            </div>
            <p class="text-gray-400 line-clamp-3">{{ shot.prompt }}</p>
          </div>
        </div>

        <div class="flex justify-end gap-2">
          <UButton
            color="primary"
            icon="i-lucide-play"
            :loading="busy"
            @click="handleRunProduction"
          >
            Lancer Voix + Images + Rendu 9:16
          </UButton>
        </div>
      </div>
    </UCard>
  </div>
</template>
