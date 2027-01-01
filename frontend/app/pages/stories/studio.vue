<script setup lang="ts">
import { listen } from '@tauri-apps/api/event'
import { getProject, listProjects } from '~/lib/ipc/projects'
import {
  createCharacter,
  deleteCharacter,
  getProjectBible,
  listCharacters,
  updateProjectBible,
} from '~/lib/ipc/bible'
import { getScript, regenerateLine, updateLine } from '~/lib/ipc/script'
import {
  generateStoryboard,
  getStoryboard,
  regenerateShotImage,
  regenerateShotPrompt,
} from '~/lib/ipc/storyboard'
import { generateEpisodeImages } from '~/lib/ipc/production'
import { generateEpisodeVoice, getEpisodeTimings } from '~/lib/ipc/voice'
import {
  deletePronunciationRule,
  listPronunciationRules,
  savePronunciationRule,
} from '~/lib/ipc/pronunciation'
import { getSubtitleStyle, generateSubtitles, updateSubtitleStyle } from '~/lib/ipc/subtitles'
import { getSoundtrack, mixEpisodeSoundtrack, updateSoundtrack } from '~/lib/ipc/soundtrack'
import { listPlatformPresets } from '~/lib/ipc/platform'
import { previewRender, startRender, validateRender } from '~/lib/ipc/render'
import { cancelJob, listJobs, retryJob } from '~/lib/ipc/jobs'
import { saveFile } from '~/lib/ipc/dialog'
import { getIpcErrorMessage, invokeCommand } from '~/lib/ipc/client'
import {
  JOB_UPDATED_EVENT,
  type Character,
  type EpisodeTimings,
  type Job,
  type PlatformPreset,
  type Project,
  type ProjectBible,
  type PronunciationRule,
  type RenderPreview,
  type RenderQaReport,
  type ScriptManifest,
  type SoundtrackSettings,
  type StoryboardResult,
  type SubtitleStyle,
} from '~/lib/ipc/types'

const route = useRoute()
const notify = useNotify()

const projects = ref<Project[]>([])
const selectedProjectId = ref<string>((route.query.projectId as string) || '')
const project = ref<Project | null>(null)
const selectedEpisodeId = ref<string>('')

const bible = ref<ProjectBible | null>(null)
const characters = ref<Character[]>([])
const script = ref<ScriptManifest | null>(null)
const storyboard = ref<StoryboardResult | null>(null)
const timings = ref<EpisodeTimings | null>(null)
const pronunciationRules = ref<PronunciationRule[]>([])
const subtitleStyle = ref<SubtitleStyle | null>(null)
const soundtrack = ref<SoundtrackSettings | null>(null)
const platforms = ref<PlatformPreset[]>([])
const jobs = ref<Job[]>([])

const selectedPlatformIds = ref<string[]>(['platform-tiktok'])
const renderPreviewData = ref<RenderPreview | null>(null)
const qaReport = ref<RenderQaReport | null>(null)
const socialPacks = ref<Array<{
  episodeId: string
  episodeNumber: number
  totalEpisodes: number
  episodeTitle: string
  platformId: string
  platformSlug: string
  platformName: string
  title: string
  description: string
  hashtags: string[]
  formattedText: string
}>>([])
const renderedParts = ref<Array<{
  episodeId: string
  episodeNumber: number
  episodeTitle: string
  platformId: string
  platformSlug: string
  platformName: string
  videoPath: string
  fileSizeBytes: number
  socialPack: { formattedText: string }
}>>([])
const editedSocialTexts = ref<Record<string, string>>({})
const activeSocialPlatformId = ref('platform-tiktok')

const newCharName = ref('')
const newCharDesc = ref('')
const newRuleSource = ref('')
const newRuleReplacement = ref('')

const busy = ref(false)
const errorMsg = ref<string | null>(null)

const tabs = [
  { label: 'Bible & Personnages', value: 'bible', icon: 'i-lucide-book-open' },
  { label: 'Scénario', value: 'script', icon: 'i-lucide-scroll-text' },
  { label: 'Storyboard', value: 'storyboard', icon: 'i-lucide-layout-grid' },
  { label: 'Voix & Lexique', value: 'voice', icon: 'i-lucide-mic' },
  { label: 'Sous-titres & Audio', value: 'audio', icon: 'i-lucide-music' },
  { label: 'Rendu & Jobs', value: 'render', icon: 'i-lucide-video' },
]
const activeTab = ref('storyboard')

const currentEpisode = computed(() =>
  script.value?.episodes.find((e) => e.id === selectedEpisodeId.value) ?? null,
)

const activeJobsCount = computed(() =>
  jobs.value.filter((j) => j.status === 'running' || j.status === 'queued').length,
)

async function loadInitial() {
  try {
    const [pList, platList] = await Promise.all([listProjects(), listPlatformPresets()])
    projects.value = pList
    platforms.value = platList
    if (!selectedProjectId.value && pList.length > 0) {
      selectedProjectId.value = pList[0].id
    }
    if (selectedProjectId.value) {
      await loadProjectData(selectedProjectId.value)
    }
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function loadProjectData(projectId: string) {
  if (!projectId) return
  errorMsg.value = null
  try {
    const [p, b, c, sc, rules, sub, jList] = await Promise.all([
      getProject(projectId),
      getProjectBible(projectId).catch(() => null),
      listCharacters(projectId).catch(() => []),
      getScript(projectId).catch(() => null),
      listPronunciationRules(projectId).catch(() => []),
      getSubtitleStyle(projectId).catch(() => null),
      listJobs(projectId).catch(() => []),
    ])
    project.value = p
    bible.value = b
    characters.value = c
    script.value = sc
    pronunciationRules.value = rules
    subtitleStyle.value = sub
    jobs.value = jList

    if (sc && sc.episodes.length > 0) {
      selectedEpisodeId.value = sc.episodes[0].id
      await loadEpisodeData(selectedEpisodeId.value)
    } else {
      selectedEpisodeId.value = ''
      storyboard.value = null
      timings.value = null
      soundtrack.value = null
      socialPacks.value = []
    }
    await loadRenderedParts(projectId)
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function loadRenderedParts(projectId: string) {
  try {
    renderedParts.value = await invokeCommand('project_rendered_parts', { projectId })
  } catch {
    renderedParts.value = []
  }
}

async function loadEpisodeData(episodeId: string) {
  if (!episodeId) return
  try {
    const [sb, t, st, packs] = await Promise.all([
      getStoryboard(episodeId).catch(() => null),
      getEpisodeTimings(episodeId).catch(() => null),
      getSoundtrack(episodeId).catch(() => null),
      invokeCommand<typeof socialPacks.value>('episode_social_pack', { episodeId }).catch(() => []),
    ])
    storyboard.value = sb
    timings.value = t
    soundtrack.value = st
    socialPacks.value = packs
    for (const pack of packs) {
      const key = `${pack.episodeId}:${pack.platformId}`
      if (!editedSocialTexts.value[key]) {
        editedSocialTexts.value[key] = pack.formattedText
      }
    }
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleSaveBible() {
  if (!project.value || !bible.value) return
  busy.value = true
  try {
    bible.value = await updateProjectBible(project.value.id, {
      tone: bible.value.tone,
      era: bible.value.era,
      palette: bible.value.palette,
      summary: bible.value.summary,
    })
    notify.success('Bible du projet enregistrée')
  } catch (err) {
    notify.error('Erreur Bible', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleAddCharacter() {
  if (!project.value || !newCharName.value.trim()) return
  try {
    await createCharacter({
      projectId: project.value.id,
      name: newCharName.value.trim(),
      visualDescription: newCharDesc.value.trim() || null,
    })
    newCharName.value = ''
    newCharDesc.value = ''
    characters.value = await listCharacters(project.value.id)
    notify.success('Personnage ajouté')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleDeleteCharacter(id: string) {
  if (!project.value) return
  try {
    await deleteCharacter(id)
    characters.value = await listCharacters(project.value.id)
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleSaveLine(lineId: string, text: string) {
  try {
    script.value = await updateLine(lineId, { text })
    notify.success('Ligne mise à jour')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleRegenerateLine(lineId: string) {
  busy.value = true
  try {
    script.value = await regenerateLine(lineId, {})
    notify.success('Ligne régénérée')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleGenerateStoryboard() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    storyboard.value = await generateStoryboard(selectedEpisodeId.value)
    notify.success('Storyboard généré')
  } catch (err) {
    notify.error('Erreur Storyboard', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleGenerateImages() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    await generateEpisodeImages(selectedEpisodeId.value)
    storyboard.value = await getStoryboard(selectedEpisodeId.value)
    notify.success('Images de l’épisode générées')
  } catch (err) {
    notify.error('Erreur Images', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleRegenerateShotImage(shotId: string) {
  busy.value = true
  try {
    storyboard.value = await regenerateShotImage(shotId, {})
    notify.success('Image du plan régénérée')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleRegenerateShotPrompt(shotId: string) {
  busy.value = true
  try {
    storyboard.value = await regenerateShotPrompt(shotId)
    notify.success('Prompt du plan régénéré')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleGenerateVoices() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    await generateEpisodeVoice(selectedEpisodeId.value, {
      voiceProfileId: project.value?.voiceProfileId ?? null,
    })
    timings.value = await getEpisodeTimings(selectedEpisodeId.value)
    notify.success('Voix off générées avec succès')
  } catch (err) {
    notify.error('Erreur Voix', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleAddRule() {
  if (!project.value || !newRuleSource.value.trim() || !newRuleReplacement.value.trim()) return
  try {
    pronunciationRules.value = await savePronunciationRule(project.value.id, {
      source: newRuleSource.value.trim(),
      replacement: newRuleReplacement.value.trim(),
      mode: 'orthographic',
    })
    newRuleSource.value = ''
    newRuleReplacement.value = ''
    notify.success('Règle ajoutée')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleDeleteRule(ruleId: string) {
  if (!project.value) return
  try {
    pronunciationRules.value = await deletePronunciationRule(project.value.id, ruleId)
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleSaveSubtitlesAndMix() {
  if (!project.value || !selectedEpisodeId.value) return
  busy.value = true
  try {
    if (subtitleStyle.value) {
      await updateSubtitleStyle(project.value.id, {
        fontName: subtitleStyle.value.fontName,
        fontSize: subtitleStyle.value.fontSize,
        primaryColor: subtitleStyle.value.primaryColor,
      })
    }
    await generateSubtitles(selectedEpisodeId.value, selectedPlatformIds.value[0] ?? null)
    if (soundtrack.value) {
      await updateSoundtrack(selectedEpisodeId.value, {
        volumeDb: soundtrack.value.volumeDb,
        duckingDb: soundtrack.value.duckingDb,
      })
    }
    await mixEpisodeSoundtrack(selectedEpisodeId.value)
    notify.success('Sous-titres ASS et mixage bande son prêts')
  } catch (err) {
    notify.error('Erreur Audio/Sous-titres', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleStartRender() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    await startRender({
      episodeId: selectedEpisodeId.value,
      platformPresetIds: selectedPlatformIds.value,
      includeSubtitles: true,
    })
    if (project.value) {
      jobs.value = await listJobs(project.value.id)
      await loadRenderedParts(project.value.id)
    }
    notify.info('Job de rendu ajouté à la file')
  } catch (err) {
    notify.error('Erreur Rendu', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleRenderAllEpisodes() {
  if (!script.value?.episodes.length || !project.value) return
  busy.value = true
  try {
    for (const ep of script.value.episodes) {
      await startRender({
        episodeId: ep.id,
        platformPresetIds: selectedPlatformIds.value,
        includeSubtitles: true,
      })
    }
    jobs.value = await listJobs(project.value.id)
    notify.info(`${script.value.episodes.length} rendus ajoutés à la file`)
  } catch (err) {
    notify.error('Erreur Rendu', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleDownloadAllPartsZip() {
  if (!project.value) return
  busy.value = true
  try {
    const dest = await saveFile(
      'Exporter toutes les parties + textes sociaux (.zip)',
      `${project.value.name.replace(/[^a-zA-Z0-9_-]+/g, '_')}-toutes-les-parties.zip`,
      ['zip'],
    )
    if (!dest) return
    const customTexts = Object.entries(editedSocialTexts.value).map(([key, text]) => ({
      key,
      text,
    }))
    await invokeCommand('project_export_renders_zip', {
      projectId: project.value.id,
      destination: dest,
      customTexts,
    })
    notify.success('Archive complète enregistrée', dest)
  } catch (err) {
    notify.error('Erreur Export ZIP', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function saveVideoWithSocialText(
  sourcePath: string,
  defaultName: string,
  episodeId?: string,
  platformId?: string,
) {
  const dest = await saveFile('Enregistrer la vidéo MP4', defaultName, ['mp4'])
  if (!dest) return
  await invokeCommand('export_file_to_destination', {
    sourcePath,
    destinationPath: dest,
  })
  const epId = episodeId || selectedEpisodeId.value
  const platId = platformId || activeSocialPlatformId.value
  const key = `${epId}:${platId}`
  const text =
    editedSocialTexts.value[key] ||
    socialPacks.value.find((p) => p.platformId === platId)?.formattedText ||
    ''
  if (text.trim()) {
    const txtDest = dest.replace(/\.mp4$/i, '') + '-reseaux-sociaux.txt'
    await invokeCommand('write_social_text_file', {
      destination: txtDest,
      content: text,
    })
    notify.success('Vidéo et texte social enregistrés', dest)
  } else {
    notify.success('Vidéo enregistrée', dest)
  }
}

async function handlePreviewRender() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    renderPreviewData.value = await previewRender(
      selectedEpisodeId.value,
      selectedPlatformIds.value[0] ?? 'tiktok',
    )
  } catch (err) {
    notify.error('Erreur Aperçu', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function handleValidateQa() {
  if (!selectedEpisodeId.value) return
  busy.value = true
  try {
    qaReport.value = await validateRender(
      selectedEpisodeId.value,
      selectedPlatformIds.value[0] ?? 'tiktok',
    )
  } catch (err) {
    notify.error('Erreur QA', getIpcErrorMessage(err))
  } finally {
    busy.value = false
  }
}

async function copySocialText() {
  const txt = editedSocialTexts.value[`${selectedEpisodeId.value}:${activeSocialPlatformId.value}`] || ''
  await navigator.clipboard.writeText(txt)
  notify.success('Texte social copié dans le presse-papiers')
}

async function downloadSocialText() {
  const txt = editedSocialTexts.value[`${selectedEpisodeId.value}:${activeSocialPlatformId.value}`] || ''
  const dest = await saveFile('Enregistrer le texte social', `partie-${currentEpisode.value?.number ?? 1}-reseaux-sociaux.txt`, ['txt'])
  if (!dest) return
  await invokeCommand('write_social_text_file', { destination: dest, content: txt })
  notify.success('Texte enregistré', dest)
}

async function saveJobOutput(out: { platformId?: string; outputPath?: string }) {
  if (!out.outputPath) return
  try {
    const dest = await saveFile('Enregistrer la vidéo MP4', `${out.platformId ?? 'story'}.mp4`, ['mp4'])
    if (!dest) return
    await invokeCommand('export_file_to_destination', { sourcePath: out.outputPath, destinationPath: dest })
    notify.success('Vidéo enregistrée', dest)
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

let unlistenJob: (() => void) | null = null

watch(selectedProjectId, (id) => {
  if (id) loadProjectData(id)
})

watch(selectedEpisodeId, (id) => {
  if (id) loadEpisodeData(id)
})

onMounted(async () => {
  await loadInitial()
  try {
    unlistenJob = await listen<Job>(JOB_UPDATED_EVENT, (event) => {
      const updated = event.payload
      const idx = jobs.value.findIndex((j) => j.id === updated.id)
      if (idx >= 0) jobs.value[idx] = updated
      else jobs.value.unshift(updated)
    })
  } catch {
    // Running outside Tauri webview
  }
})

onUnmounted(() => {
  if (unlistenJob) unlistenJob()
})
</script>

<template>
  <div class="space-y-5">
    <!-- Sticky Studio Top Bar -->
    <div class="sticky top-0 z-30 flex flex-wrap items-center justify-between gap-4 rounded-xl border border-gray-800/80 bg-gray-900/90 px-4 py-3 backdrop-blur">
      <div>
        <h1 class="text-lg font-bold text-white">Studio de Production 9:16</h1>
        <p class="text-xs text-gray-400">
          Bible, scénario, storyboard, voix off, sous-titres ASS et rendu multi-plateformes.
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <UBadge
          v-if="activeJobsCount > 0"
          color="primary"
          variant="subtle"
          class="cursor-pointer"
          @click="activeTab = 'render'"
        >
          <UIcon name="i-lucide-loader-2" class="mr-1 size-3 animate-spin" />
          {{ activeJobsCount }} rendu(s) actif(s)
        </UBadge>

        <USelect
          v-model="selectedProjectId"
          :items="projects.map((p) => ({ label: p.name, value: p.id }))"
          placeholder="Projet..."
          size="sm"
          class="w-48"
        />
        <USelect
          v-if="script?.episodes.length"
          v-model="selectedEpisodeId"
          :items="script.episodes.map((e) => ({ label: e.title, value: e.id }))"
          placeholder="Épisode..."
          size="sm"
          class="w-48"
        />
      </div>
    </div>

    <UAlert v-if="errorMsg" color="error" variant="soft" :title="errorMsg" icon="i-lucide-alert-circle" />

    <UTabs v-model="activeTab" :items="tabs" class="w-full">
      <template #content="{ item }">
        <!-- Bible -->
        <div v-if="item.value === 'bible'" class="mt-4 space-y-6">
          <UCard v-if="bible" class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">Bible narrative</h3></template>
            <div class="grid gap-4 md:grid-cols-3">
              <UFormField label="Ton"><UInput v-model="bible.tone" class="w-full" /></UFormField>
              <UFormField label="Époque"><UInput v-model="bible.era" class="w-full" /></UFormField>
              <UFormField label="Palette"><UInput v-model="bible.palette" class="w-full" /></UFormField>
            </div>
            <UFormField label="Résumé" class="mt-4">
              <UTextarea v-model="bible.summary" :rows="4" class="w-full" />
            </UFormField>
            <div class="mt-4 flex justify-end">
              <UButton color="primary" :loading="busy" @click="handleSaveBible">Enregistrer</UButton>
            </div>
          </UCard>

          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">Personnages ({{ characters.length }})</h3></template>
            <div class="space-y-3">
              <div class="flex flex-wrap gap-2">
                <UInput v-model="newCharName" placeholder="Nom du personnage" class="w-48" />
                <UInput v-model="newCharDesc" placeholder="Description visuelle stable" class="min-w-60 flex-1" />
                <UButton color="primary" @click="handleAddCharacter">Ajouter</UButton>
              </div>
              <div v-for="c in characters" :key="c.id" class="flex items-center justify-between rounded-lg border border-gray-800 bg-gray-950/60 p-3">
                <div>
                  <div class="text-sm font-medium text-white">{{ c.name }}</div>
                  <div class="text-xs text-gray-400">{{ c.visualDescription }}</div>
                </div>
                <UButton size="xs" variant="ghost" color="error" icon="i-lucide-trash-2" @click="handleDeleteCharacter(c.id)" />
              </div>
            </div>
          </UCard>
        </div>

        <!-- Scénario -->
        <div v-else-if="item.value === 'script'" class="mt-4 space-y-4">
          <UCard v-if="currentEpisode" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <h3 class="font-semibold text-white">{{ currentEpisode.title }}</h3>
            </template>
            <div class="space-y-4">
              <div v-for="sc in currentEpisode.scenes" :key="sc.id" class="space-y-2 border-l-2 border-primary-500/40 pl-3">
                <div class="text-sm font-medium text-white">{{ sc.title }}</div>
                <div v-for="line in sc.lines" :key="line.id" class="flex items-start gap-2">
                  <UBadge color="neutral" variant="soft" size="xs" class="mt-1 shrink-0">{{ line.speaker }}</UBadge>
                  <UInput v-model="line.text" class="flex-1" />
                  <UButton size="xs" variant="soft" @click="handleSaveLine(line.id, line.text)">Sauver</UButton>
                  <UButton size="xs" variant="ghost" icon="i-lucide-sparkles" :loading="busy" @click="handleRegenerateLine(line.id)" />
                </div>
              </div>
            </div>
          </UCard>
        </div>

        <!-- Storyboard -->
        <div v-else-if="item.value === 'storyboard'" class="mt-4 space-y-4">
          <div class="flex flex-wrap gap-2">
            <UButton color="primary" icon="i-lucide-layout-grid" :loading="busy" @click="handleGenerateStoryboard">
              Générer / Mettre à jour le storyboard
            </UButton>
            <UButton color="primary" variant="soft" icon="i-lucide-image" :loading="busy" @click="handleGenerateImages">
              Générer toutes les images (lots de 3)
            </UButton>
          </div>

          <div v-if="storyboard" class="grid gap-4 md:grid-cols-3">
            <UCard v-for="shot in storyboard.shots" :key="shot.id" class="studio-list-item border-gray-800/80 bg-gray-900/70">
              <div class="space-y-2">
                <div class="flex items-center justify-between text-xs">
                  <span class="font-semibold text-white">Plan #{{ shot.position }}</span>
                  <UBadge color="neutral" variant="soft" size="xs">{{ (shot.durationMs / 1000).toFixed(1) }} s</UBadge>
                </div>
                <p class="text-xs text-gray-300 line-clamp-3">{{ shot.prompt }}</p>
                <div class="flex gap-1.5 pt-2">
                  <UButton size="xs" variant="soft" :loading="busy" @click="handleRegenerateShotPrompt(shot.id)">
                    Prompt
                  </UButton>
                  <UButton size="xs" color="primary" variant="soft" :loading="busy" @click="handleRegenerateShotImage(shot.id)">
                    Image
                  </UButton>
                </div>
              </div>
            </UCard>
          </div>
        </div>

        <!-- Voix & Lexique -->
        <div v-else-if="item.value === 'voice'" class="mt-4 space-y-6">
          <div class="flex items-center gap-3">
            <UButton color="primary" icon="i-lucide-mic" :loading="busy" @click="handleGenerateVoices">
              Générer les voix off de l’épisode
            </UButton>
            <span v-if="timings" class="text-xs text-gray-400">
              Durée totale : {{ (timings.totalDurationMs / 1000).toFixed(1) }} s ({{ timings.lines.length }} lignes)
            </span>
          </div>

          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">Lexique de prononciation</h3></template>
            <div class="space-y-3">
              <div class="flex flex-wrap gap-2">
                <UInput v-model="newRuleSource" placeholder="Mot source (ex: Ngom)" class="w-48" />
                <UInput v-model="newRuleReplacement" placeholder="Prononciation (ex: n-gom)" class="flex-1" />
                <UButton color="primary" @click="handleAddRule">Ajouter règle</UButton>
              </div>
              <div v-for="r in pronunciationRules" :key="r.id" class="flex items-center justify-between rounded-lg border border-gray-800 bg-gray-950/60 px-3 py-2 text-xs">
                <span><strong class="text-white">{{ r.source }}</strong> → <span class="text-primary-400">{{ r.replacement }}</span> ({{ r.mode }})</span>
                <UButton size="xs" variant="ghost" color="error" icon="i-lucide-trash-2" @click="handleDeleteRule(r.id)" />
              </div>
            </div>
          </UCard>
        </div>

        <!-- Sous-titres & Audio -->
        <div v-else-if="item.value === 'audio'" class="mt-4 space-y-4">
          <UCard v-if="subtitleStyle" class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">Style sous-titres ASS &amp; Bande son</h3></template>
            <div class="grid gap-4 md:grid-cols-3">
              <UFormField label="Police"><UInput v-model="subtitleStyle.fontName" class="w-full" /></UFormField>
              <UFormField label="Taille"><UInput v-model.number="subtitleStyle.fontSize" type="number" class="w-full" /></UFormField>
              <UFormField label="Couleur principale"><UInput v-model="subtitleStyle.primaryColor" class="w-full" /></UFormField>
            </div>
            <div v-if="soundtrack" class="mt-4 grid gap-4 md:grid-cols-2">
              <UFormField label="Volume musique (dB)"><UInput v-model.number="soundtrack.volumeDb" type="number" class="w-full" /></UFormField>
              <UFormField label="Ducking voix (dB)"><UInput v-model.number="soundtrack.duckingDb" type="number" class="w-full" /></UFormField>
            </div>
            <div class="mt-4 flex justify-end">
              <UButton color="primary" :loading="busy" @click="handleSaveSubtitlesAndMix">
                Générer ASS &amp; Mixer bande son
              </UButton>
            </div>
          </UCard>
        </div>

        <!-- Rendu & Jobs -->
        <div v-else-if="item.value === 'render'" class="mt-4 space-y-6">
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">Export vidéo 9:16 &amp; QA</h3></template>
            <div class="flex flex-wrap items-center gap-3">
              <UButton color="primary" icon="i-lucide-play" :loading="busy" @click="handleStartRender">
                Lancer le rendu MP4 (H.264/AAC)
              </UButton>
              <UButton variant="soft" color="primary" icon="i-lucide-layers" :loading="busy" @click="handleRenderAllEpisodes">
                Tout rendre ({{ script?.episodes.length ?? 0 }} parties)
              </UButton>
              <UButton variant="soft" color="success" icon="i-lucide-archive" :loading="busy" @click="handleDownloadAllPartsZip">
                Tout télécharger (.zip + textes sociaux)
              </UButton>
              <UButton variant="soft" icon="i-lucide-eye" :loading="busy" @click="handlePreviewRender">
                Aperçu rapide
              </UButton>
              <UButton variant="soft" color="neutral" icon="i-lucide-shield-check" :loading="busy" @click="handleValidateQa">
                Audit QA
              </UButton>
            </div>

            <div v-if="renderPreviewData" class="mt-4">
              <video :src="renderPreviewData.dataUrl" controls class="max-h-96 rounded-lg border border-gray-800" />
            </div>

            <UAlert
              v-if="qaReport"
              class="mt-4"
              :color="qaReport.passed ? 'success' : 'warning'"
              variant="soft"
              :title="qaReport.passed ? 'QA validée' : 'Avertissements QA détectés'"
              :description="qaReport.issues?.map((i: { message: string }) => i.message).join(' · ') || 'Aucun problème bloquant.'"
            />
          </UCard>

          <!-- Textes Réseaux Sociaux -->
          <UCard v-if="socialPacks.length > 0" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-semibold text-white">
                  Textes Réseaux Sociaux — Partie {{ currentEpisode?.number ?? 1 }}
                </h3>
                <div class="flex flex-wrap gap-1">
                  <UButton
                    v-for="pack in socialPacks"
                    :key="pack.platformId"
                    size="xs"
                    :variant="activeSocialPlatformId === pack.platformId ? 'solid' : 'ghost'"
                    :color="activeSocialPlatformId === pack.platformId ? 'primary' : 'neutral'"
                    @click="activeSocialPlatformId = pack.platformId"
                  >
                    {{ pack.platformName }}
                  </UButton>
                </div>
              </div>
            </template>
            <div v-if="selectedEpisodeId" class="space-y-3">
              <p class="text-xs text-gray-400">
                Ce texte (titre, description, hashtags) est modifiable et sera enregistré automatiquement avec votre vidéo lors du téléchargement.
              </p>
              <UTextarea
                :model-value="editedSocialTexts[`${selectedEpisodeId}:${activeSocialPlatformId}`] || ''"
                :rows="8"
                class="w-full font-mono text-xs"
                @update:model-value="(val: string) => { editedSocialTexts[`${selectedEpisodeId}:${activeSocialPlatformId}`] = val }"
              />
              <div class="flex flex-wrap gap-2">
                <UButton size="xs" variant="soft" icon="i-lucide-copy" @click="copySocialText">
                  Copier le texte
                </UButton>
                <UButton size="xs" variant="soft" color="primary" icon="i-lucide-file-text" @click="downloadSocialText">
                  Télécharger .txt
                </UButton>
              </div>
            </div>
          </UCard>

          <!-- Toutes les parties rendues -->
          <UCard v-if="renderedParts.length > 0" class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center justify-between">
                <h3 class="font-semibold text-white">Toutes les parties prêtes ({{ renderedParts.length }})</h3>
                <UButton size="xs" variant="ghost" icon="i-lucide-refresh-cw" @click="project && loadRenderedParts(project.id)">
                  Actualiser
                </UButton>
              </div>
            </template>
            <div class="space-y-2">
              <div
                v-for="part in renderedParts"
                :key="`${part.episodeId}:${part.platformId}`"
                class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-gray-800 bg-gray-950/60 p-3 text-xs"
              >
                <div>
                  <p class="font-semibold text-white">
                    Partie {{ part.episodeNumber }} — {{ part.episodeTitle }}
                  </p>
                  <p class="text-gray-400">
                    {{ part.platformName }} · {{ (part.fileSizeBytes / (1024 * 1024)).toFixed(1) }} Mo
                  </p>
                </div>
                <UButton
                  size="xs"
                  color="primary"
                  icon="i-lucide-download"
                  @click="saveVideoWithSocialText(part.videoPath, `partie-${part.episodeNumber}-${part.platformSlug}.mp4`, part.episodeId, part.platformId)"
                >
                  Télécharger MP4 + texte
                </UButton>
              </div>
            </div>
          </UCard>

          <!-- File de jobs -->
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header><h3 class="font-semibold text-white">File de jobs ({{ jobs.length }})</h3></template>
            <div class="space-y-2">
              <div
                v-for="job in jobs"
                :key="job.id"
                class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-gray-800 bg-gray-950/60 p-3 text-xs"
              >
                <div class="min-w-48 flex-1 space-y-1">
                  <div class="flex items-center gap-2">
                    <span class="font-semibold text-white">{{ job.kind }}</span>
                    <UBadge :color="job.status === 'done' ? 'success' : job.status === 'error' ? 'error' : 'primary'" size="xs">
                      {{ job.status }}
                    </UBadge>
                    <span class="text-gray-400">{{ Math.round(job.progress * 100) }}%</span>
                  </div>
                  <UProgress v-if="job.status === 'running'" :model-value="job.progress * 100" size="xs" />
                  <p v-if="job.error" class="text-red-400">{{ job.error }}</p>
                </div>
                <div class="flex flex-wrap items-center gap-1">
                  <template v-if="job.status === 'done' && (job.result as any)?.outputs?.length">
                    <UButton
                      v-for="out in ((job.result as any).outputs as Array<{ platformId?: string; outputPath?: string }>)"
                      :key="out.outputPath || out.platformId"
                      size="xs"
                      color="primary"
                      icon="i-lucide-download"
                      @click="saveJobOutput(out)"
                    >
                      Enregistrer {{ out.platformId ?? 'MP4' }}
                    </UButton>
                  </template>
                  <UButton
                    v-if="job.status === 'running' || job.status === 'queued'"
                    size="xs"
                    variant="ghost"
                    color="error"
                    @click="cancelJob(job.id)"
                  >
                    Annuler
                  </UButton>
                  <UButton
                    v-if="job.status === 'error' || job.status === 'cancelled'"
                    size="xs"
                    variant="ghost"
                    @click="retryJob(job.id)"
                  >
                    Relancer
                  </UButton>
                </div>
              </div>
            </div>
          </UCard>
        </div>
      </template>
    </UTabs>
  </div>
</template>
