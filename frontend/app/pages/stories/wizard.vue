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
const statusMsg = ref<string | null>(null)
const errorMsg = ref<string | null>(null)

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
  statusMsg.value = null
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
    statusMsg.value = `${manifest.episodes.length} épisode(s) généré(s) avec succès.`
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
    statusMsg.value = `${storyboard.value.shots.length} plan(s) généré(s) dans le storyboard.`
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
    statusMsg.value = 'Génération des voix off...'
    await generateEpisodeVoice(selectedEpisodeId.value, {
      voiceProfileId: selectedVoiceId.value,
    })
    statusMsg.value = 'Génération des images (lots de 3)...'
    await generateEpisodeImages(selectedEpisodeId.value)
    statusMsg.value = 'Mixage bande son...'
    await mixEpisodeSoundtrack(selectedEpisodeId.value).catch(() => {})
    statusMsg.value = 'Lancement du rendu vidéo 9:16...'
    await startRender({
      episodeId: selectedEpisodeId.value,
      platformPresetIds: [selectedPlatformId.value],
      includeSubtitles: true,
    })
    router.push(`/stories/studio?projectId=${selectedProjectId.value}`)
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    busy.value = false
  }
}

watch(selectedProjectId, (id) => {
  if (id) loadProject(id)
})

onMounted(() => {
  loadInitial()
})
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold text-white">Assistant de création</h1>
        <p class="mt-1 text-sm text-gray-400">
          Cadrage → Scénario IA → Storyboard → Production & Rendu 9:16.
        </p>
      </div>
      <div class="flex items-center gap-2">
        <USelect
          v-model="selectedProjectId"
          :items="projects.map((p) => ({ label: p.name, value: p.id }))"
          placeholder="Choisir un projet..."
          class="w-64"
        />
        <UButton
          v-if="selectedProjectId"
          :to="`/stories/studio?projectId=${selectedProjectId}`"
          variant="soft"
          icon="i-lucide-film"
        >
          Ouvrir le Studio
        </UButton>
      </div>
    </div>

    <div class="flex items-center gap-2">
      <UBadge :color="step >= 1 ? 'primary' : 'neutral'" variant="subtle">1. Cadrage & Texte</UBadge>
      <UIcon name="i-lucide-chevron-right" class="size-4 text-gray-500" />
      <UBadge :color="step >= 2 ? 'primary' : 'neutral'" variant="subtle">2. Scénario</UBadge>
      <UIcon name="i-lucide-chevron-right" class="size-4 text-gray-500" />
      <UBadge :color="step >= 3 ? 'primary' : 'neutral'" variant="subtle">3. Storyboard & Production</UBadge>
    </div>

    <UAlert v-if="errorMsg" color="error" variant="soft" :title="errorMsg" icon="i-lucide-alert-circle" />
    <UAlert v-if="statusMsg" color="info" variant="soft" :title="statusMsg" icon="i-lucide-info" />

    <!-- Étape 1 : Cadrage -->
    <UCard v-if="step === 1" class="border-gray-800 bg-gray-900/70">
      <template #header>
        <h2 class="font-semibold text-white">1. Cadrage du projet et texte source</h2>
      </template>

      <div class="space-y-4">
        <div class="grid gap-4 md:grid-cols-3">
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

          <UFormField label="Durée cible (secondes)">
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
    <UCard v-if="step === 2 && scriptManifest" class="border-gray-800 bg-gray-900/70">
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
          class="rounded-lg border border-gray-800 bg-gray-950/60 p-4 space-y-2"
        >
          <div class="flex items-center justify-between">
            <span class="font-semibold text-white">{{ ep.title }}</span>
            <UBadge color="primary" variant="subtle" size="xs">{{ ep.scenes.length }} scène(s)</UBadge>
          </div>
          <div v-for="sc in ep.scenes" :key="sc.id" class="border-l-2 border-gray-800 pl-3 text-xs space-y-1">
            <div class="font-medium text-gray-300">{{ sc.title }}</div>
            <p v-for="line in sc.lines" :key="line.id" class="text-gray-400">
              <span class="text-primary-400">{{ line.speaker }}:</span> {{ line.text }}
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
    <UCard v-if="step === 3 && storyboard" class="border-gray-800 bg-gray-900/70">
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
            class="rounded-lg border border-gray-800 bg-gray-950/60 p-3 text-xs space-y-1"
          >
            <div class="flex items-center justify-between">
              <span class="font-semibold text-white">Plan #{{ shot.position }}</span>
              <span class="text-gray-400">{{ (shot.durationMs / 1000).toFixed(1) }} s</span>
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
