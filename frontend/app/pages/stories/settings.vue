<script setup lang="ts">
import {
  deleteProviderApiKey,
  listProviders,
  setDefaultProvider,
  setProviderApiKey,
  testProviderConnection,
} from '~/lib/ipc/providers'
import {
  deleteLocalTtsVoice,
  downloadLocalTtsVoice,
  listLocalTtsVoices,
} from '~/lib/ipc/local_tts'
import { listStylePresets } from '~/lib/ipc/styles'
import {
  getBinariesDiagnostic,
  getSystemDiagnostic,
  setBinaryPath,
} from '~/lib/ipc/settings'
import { pickFile } from '~/lib/ipc/dialog'
import { checkForUpdates, installUpdate } from '~/lib/ipc/updater'
import { getIpcErrorMessage, invokeCommand } from '~/lib/ipc/client'
import type {
  BinariesDiagnostic,
  LocalTtsVoice,
  ProviderConfig,
  ProviderConnectionTest,
  StylePreset,
  SystemDiagnostic,
  UpdateCheckResult,
} from '~/lib/ipc/types'

type ModelsPackStatus = {
  modelsDir: string
  kokoroReady: boolean
  supertonicReady: boolean
  tinyasrReady: boolean
  separationReady: boolean
  hfReady: boolean
  torchReady: boolean
  ready: boolean
}

type ServiceCheckItem = {
  id: string
  label: string
  ok: boolean
  detail: string
}

type RemediationAction = {
  id: string
  label: string
  description: string
  command: string
  cwd?: string | null
}

type ServicesAndModelsDiagnostic = {
  services: ServiceCheckItem[]
  models: ModelsPackStatus
  remediations: RemediationAction[]
}

type ShellCommandResult = {
  exitCode: number
  stdout: string
  stderr: string
}

const route = useRoute()
const notify = useNotify()

const settingsTabs = [
  { label: 'Fournisseurs IA & Clés', value: 'providers', icon: 'i-lucide-cpu' },
  { label: 'Voix & Modèles hors-ligne', value: 'models', icon: 'i-lucide-package' },
  { label: 'Système & Diagnostics', value: 'system', icon: 'i-lucide-activity' },
  { label: 'Styles & Mises à jour', value: 'updates', icon: 'i-lucide-download-cloud' },
]

const activeTab = ref<string>(
  typeof route.query.tab === 'string' && ['providers', 'models', 'system', 'updates'].includes(route.query.tab)
    ? route.query.tab
    : 'providers',
)

watch(
  () => route.query.tab,
  (tab) => {
    if (typeof tab === 'string' && ['providers', 'models', 'system', 'updates'].includes(tab)) {
      activeTab.value = tab
    }
  },
)

const providers = ref<ProviderConfig[]>([])
const voices = ref<LocalTtsVoice[]>([])
const styles = ref<StylePreset[]>([])
const binaries = ref<BinariesDiagnostic | null>(null)
const systemDiag = ref<SystemDiagnostic | null>(null)
const modelsPack = ref<ModelsPackStatus | null>(null)
const servicesDiag = ref<ServicesAndModelsDiagnostic | null>(null)
const checkingServices = ref(false)
const restartingWorker = ref(false)
const shellModalOpen = ref(false)
const pendingShellTitle = ref('')
const pendingShellDesc = ref('')
const pendingShellCmd = ref('')
const pendingShellCwd = ref('')
const runningShell = ref(false)
const shellOutput = ref<ShellCommandResult | null>(null)

const customModelsUrl = ref('')
const importingModels = ref(false)
const downloadingModels = ref(false)

const apiKeyInputs = ref<Record<string, string>>({})
const testResults = ref<Record<string, ProviderConnectionTest>>({})
const testingId = ref<string | null>(null)
const downloadingVoiceId = ref<string | null>(null)
const errorMsg = ref<string | null>(null)
const updateResult = ref<UpdateCheckResult | null>(null)
const checkingUpdate = ref(false)
const installingUpdate = ref(false)

async function refreshModelsStatus() {
  try {
    modelsPack.value = await invokeCommand<ModelsPackStatus>('get_models_status')
  } catch {
    // ignore outside Tauri
  }
}

async function refreshServicesAndModels() {
  checkingServices.value = true
  try {
    const diag = await invokeCommand<ServicesAndModelsDiagnostic>('check_services_and_models')
    servicesDiag.value = diag
    modelsPack.value = diag.models
  } catch (err) {
    notify.error('Erreur diagnostic', getIpcErrorMessage(err))
  } finally {
    checkingServices.value = false
  }
}

async function handleRestartWorker() {
  restartingWorker.value = true
  try {
    const ok = await invokeCommand<boolean>('restart_local_worker')
    if (ok) {
      notify.info('Worker IA Python relancé', 'Vérification en cours...')
    } else {
      notify.error('Relance impossible', 'Utilisez une action de remédiation ci-dessous.')
    }
    setTimeout(() => {
      refreshServicesAndModels()
    }, 2000)
  } catch (err) {
    notify.error('Erreur Worker', getIpcErrorMessage(err))
  } finally {
    restartingWorker.value = false
  }
}

function openShellConfirmation(action: RemediationAction) {
  pendingShellTitle.value = action.label
  pendingShellDesc.value = action.description
  pendingShellCmd.value = action.command
  pendingShellCwd.value = action.cwd ?? ''
  shellOutput.value = null
  shellModalOpen.value = true
}

async function executeValidatedShellCommand() {
  if (!pendingShellCmd.value.trim()) return
  runningShell.value = true
  shellOutput.value = null
  try {
    shellOutput.value = await invokeCommand<ShellCommandResult>('run_validated_shell_command', {
      command: pendingShellCmd.value,
      cwd: pendingShellCwd.value.trim() || null,
    })
    await refreshServicesAndModels()
  } catch (err) {
    notify.error('Erreur commande', getIpcErrorMessage(err))
  } finally {
    runningShell.value = false
  }
}

async function handleImportModelsFile() {
  try {
    const picked = await pickFile('Importer un pack de modèles (.zip ou .tar.gz)', ['zip', 'gz', 'tgz'])
    if (!picked) return
    importingModels.value = true
    modelsPack.value = await invokeCommand<ModelsPackStatus>('import_models_pack_from_file', {
      archivePath: picked,
    })
    voices.value = await listLocalTtsVoices()
    notify.success('Pack de modèles importé', modelsPack.value.modelsDir)
  } catch (err) {
    notify.error('Erreur import', getIpcErrorMessage(err))
  } finally {
    importingModels.value = false
  }
}

async function handleDownloadModelsGithub() {
  downloadingModels.value = true
  try {
    modelsPack.value = await invokeCommand<ModelsPackStatus>('download_models_pack_from_github', {
      releaseUrl: customModelsUrl.value.trim() || null,
    })
    voices.value = await listLocalTtsVoices()
    notify.success('Pack de modèles téléchargé', modelsPack.value.modelsDir)
  } catch (err) {
    notify.error('Erreur téléchargement', getIpcErrorMessage(err))
  } finally {
    downloadingModels.value = false
  }
}

async function handleCheckUpdates() {
  checkingUpdate.value = true
  try {
    updateResult.value = await checkForUpdates()
  } catch (err) {
    notify.error('Erreur mise à jour', getIpcErrorMessage(err))
  } finally {
    checkingUpdate.value = false
  }
}

async function handleInstallUpdate() {
  installingUpdate.value = true
  try {
    await installUpdate()
    notify.success('Mise à jour installée', 'Redémarrage recommandé.')
  } catch (err) {
    notify.error('Erreur installation', getIpcErrorMessage(err))
  } finally {
    installingUpdate.value = false
  }
}

async function loadAll() {
  errorMsg.value = null
  try {
    const [p, v, s, b, sys] = await Promise.all([
      listProviders(),
      listLocalTtsVoices(),
      listStylePresets(),
      getBinariesDiagnostic(),
      getSystemDiagnostic(),
    ])
    providers.value = p
    voices.value = v
    styles.value = s
    binaries.value = b
    systemDiag.value = sys
    await refreshModelsStatus()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleSaveApiKey(providerId: string) {
  const key = (apiKeyInputs.value[providerId] ?? '').trim()
  if (!key) return
  try {
    await setProviderApiKey(providerId, key)
    apiKeyInputs.value[providerId] = ''
    notify.success(`Clé API enregistrée (${providerId})`)
    providers.value = await listProviders()
  } catch (err) {
    notify.error('Erreur clé API', getIpcErrorMessage(err))
  }
}

async function handleDeleteApiKey(providerId: string) {
  try {
    await deleteProviderApiKey(providerId)
    providers.value = await listProviders()
    notify.info('Clé API supprimée')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleSetDefault(providerId: string) {
  try {
    await setDefaultProvider(providerId)
    providers.value = await listProviders()
    notify.success('Fournisseur par défaut mis à jour')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handleTestProvider(providerId: string) {
  testingId.value = providerId
  try {
    testResults.value[providerId] = await testProviderConnection(providerId)
  } catch (err) {
    notify.error('Erreur test', getIpcErrorMessage(err))
  } finally {
    testingId.value = null
  }
}

async function handleDownloadVoice(voiceId: string) {
  downloadingVoiceId.value = voiceId
  try {
    await downloadLocalTtsVoice(voiceId)
    voices.value = await listLocalTtsVoices()
    notify.success(`Voix locale "${voiceId}" prête`)
  } catch (err) {
    notify.error('Erreur téléchargement voix', getIpcErrorMessage(err))
  } finally {
    downloadingVoiceId.value = null
  }
}

async function handleDeleteVoice(voiceId: string) {
  try {
    voices.value = await deleteLocalTtsVoice(voiceId)
    notify.info('Voix supprimée')
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

async function handlePickBinary(tool: 'ffmpeg' | 'ffprobe') {
  try {
    const picked = await pickFile(`Sélectionner ${tool}`)
    if (!picked) return
    binaries.value = await setBinaryPath(tool, picked)
    notify.success(`Binaire ${tool} mis à jour`)
  } catch (err) {
    notify.error('Erreur', getIpcErrorMessage(err))
  }
}

function formatBytes(bytes: number) {
  if (!bytes) return '0 o'
  const units = ['o', 'Ko', 'Mo', 'Go', 'To']
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1)
  return `${(bytes / 1024 ** i).toFixed(1)} ${units[i]}`
}

onMounted(() => {
  loadAll()
})
</script>

<template>
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">Réglages &amp; Modèles</h1>
        <p class="mt-1 text-sm text-gray-400">
          Fournisseurs IA (trousseau OS), voix locales, packs hors-ligne et diagnostics système.
        </p>
      </div>
      <UButton icon="i-lucide-refresh-cw" variant="soft" color="neutral" size="sm" @click="loadAll">
        Actualiser
      </UButton>
    </div>

    <UAlert v-if="errorMsg" color="error" variant="soft" :title="errorMsg" icon="i-lucide-alert-circle" />

    <UTabs v-model="activeTab" :items="settingsTabs" class="w-full">
      <template #content="{ item }">
        <!-- Tab 1: Fournisseurs IA & Clés -->
        <div v-if="item.value === 'providers'" class="mt-4 space-y-4">
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center gap-2">
                <UIcon name="i-lucide-cpu" class="size-5 text-primary-400" />
                <h2 class="font-semibold text-white">Fournisseurs IA &amp; Clés API</h2>
              </div>
            </template>

            <div class="space-y-4">
              <div
                v-for="p in providers"
                :key="p.id"
                class="rounded-xl border border-gray-800 bg-gray-950/60 p-4 space-y-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div class="flex items-center gap-2">
                      <span class="font-semibold text-white">{{ p.name }}</span>
                      <UBadge v-if="p.isDefault" color="primary" variant="subtle" size="xs">Par défaut</UBadge>
                      <UBadge :color="p.hasApiKey ? 'success' : 'warning'" variant="soft" size="xs">
                        {{ p.hasApiKey ? `Clé configurée (${p.apiKeySource ?? 'keyring'})` : 'Clé manquante' }}
                      </UBadge>
                    </div>
                    <p class="text-xs text-gray-400">{{ p.baseUrl }} · {{ p.kind }}</p>
                  </div>
                  <div class="flex items-center gap-2">
                    <UButton
                      v-if="!p.isDefault"
                      size="xs"
                      variant="soft"
                      color="neutral"
                      @click="handleSetDefault(p.id)"
                    >
                      Définir par défaut
                    </UButton>
                    <UButton
                      size="xs"
                      variant="soft"
                      color="primary"
                      :loading="testingId === p.id"
                      @click="handleTestProvider(p.id)"
                    >
                      Tester
                    </UButton>
                  </div>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <UInput
                    v-model="apiKeyInputs[p.id]"
                    type="password"
                    placeholder="Saisir la clé API (stockée dans le trousseau OS)..."
                    class="min-w-60 flex-1"
                  />
                  <UButton size="sm" color="primary" @click="handleSaveApiKey(p.id)">
                    Enregistrer
                  </UButton>
                  <UButton
                    v-if="p.hasApiKey"
                    size="sm"
                    variant="ghost"
                    color="error"
                    @click="handleDeleteApiKey(p.id)"
                  >
                    Supprimer
                  </UButton>
                </div>

                <UAlert
                  v-if="testResults[p.id]"
                  :color="testResults[p.id].ok ? 'success' : 'error'"
                  variant="soft"
                  :title="`${testResults[p.id].message} (${testResults[p.id].latencyMs} ms, ${testResults[p.id].modelsCount} modèles)`"
                />
              </div>
            </div>
          </UCard>
        </div>

        <!-- Tab 2: Voix & Modèles hors-ligne -->
        <div v-else-if="item.value === 'models'" class="mt-4 space-y-6">
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <UIcon name="i-lucide-package" class="size-5 text-primary-400" />
                  <h2 class="font-semibold text-white">Pack de modèles IA hors-ligne (ngom-models)</h2>
                </div>
                <UBadge v-if="modelsPack" :color="modelsPack.ready ? 'success' : 'warning'" size="xs">
                  {{ modelsPack.ready ? 'Installé' : 'Non détecté' }}
                </UBadge>
              </div>
            </template>

            <div class="space-y-4 text-sm">
              <div v-if="modelsPack" class="flex flex-wrap gap-2 text-xs">
                <UBadge :color="modelsPack.supertonicReady ? 'success' : 'neutral'" variant="soft">
                  Supertonic 3 : {{ modelsPack.supertonicReady ? 'OK' : 'Absent' }}
                </UBadge>
                <UBadge :color="modelsPack.kokoroReady ? 'success' : 'neutral'" variant="soft">
                  Kokoro ONNX : {{ modelsPack.kokoroReady ? 'OK' : 'Absent' }}
                </UBadge>
                <UBadge :color="modelsPack.tinyasrReady ? 'success' : 'neutral'" variant="soft">
                  TinyASR (7 langues) : {{ modelsPack.tinyasrReady ? 'OK' : 'Absent' }}
                </UBadge>
                <UBadge :color="modelsPack.separationReady ? 'success' : 'neutral'" variant="soft">
                  MDX-Net (Kim_Vocal_2) : {{ modelsPack.separationReady ? 'OK' : 'Absent' }}
                </UBadge>
                <UBadge :color="modelsPack.hfReady ? 'success' : 'neutral'" variant="soft">
                  NeuTTS / Pyannote : {{ modelsPack.hfReady ? 'OK' : 'Absent' }}
                </UBadge>
              </div>
              <p v-if="modelsPack" class="text-xs text-gray-400">
                Emplacement cible : <code class="text-primary-300">{{ modelsPack.modelsDir }}</code>
              </p>

              <div class="flex flex-wrap items-center gap-2">
                <UButton
                  size="sm"
                  color="primary"
                  icon="i-lucide-folder-archive"
                  :loading="importingModels"
                  @click="handleImportModelsFile"
                >
                  Importer depuis un fichier (.zip / .tar.gz)
                </UButton>
                <UButton
                  size="sm"
                  variant="soft"
                  color="primary"
                  icon="i-lucide-cloud-download"
                  :loading="downloadingModels"
                  @click="handleDownloadModelsGithub"
                >
                  Télécharger depuis GitHub Releases
                </UButton>
              </div>

              <UInput
                v-model="customModelsUrl"
                placeholder="URL directe optionnelle vers ngom-models-*.tar.gz ou .zip (sinon dernière release GitHub)"
                class="w-full"
              />
            </div>
          </UCard>

          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center gap-2">
                <UIcon name="i-lucide-mic" class="size-5 text-primary-400" />
                <h2 class="font-semibold text-white">Voix locales Kokoro ONNX (Hors ligne, pack Ngom)</h2>
              </div>
            </template>

            <div class="grid gap-3 md:grid-cols-2">
              <div
                v-for="v in voices"
                :key="v.id"
                class="flex items-center justify-between gap-3 rounded-xl border border-gray-800 bg-gray-950/60 p-3"
              >
                <div>
                  <div class="flex items-center gap-2">
                    <span class="text-sm font-medium text-white">{{ v.label }}</span>
                    <UBadge v-if="v.downloaded" color="success" variant="subtle" size="xs">Installée</UBadge>
                  </div>
                  <p class="text-xs text-gray-400">
                    {{ v.language }} · {{ v.quality }} · {{ formatBytes(v.bytes) }} · {{ v.license }}
                  </p>
                </div>
                <div class="flex items-center gap-2">
                  <UButton
                    v-if="!v.downloaded"
                    size="xs"
                    color="primary"
                    :loading="downloadingVoiceId === v.id"
                    @click="handleDownloadVoice(v.id)"
                  >
                    Télécharger
                  </UButton>
                  <UButton
                    v-else
                    size="xs"
                    variant="ghost"
                    color="error"
                    icon="i-lucide-trash-2"
                    @click="handleDeleteVoice(v.id)"
                  />
                </div>
              </div>
            </div>
          </UCard>
        </div>

        <!-- Tab 3: Système & Diagnostics -->
        <div v-else-if="item.value === 'system'" class="mt-4 space-y-6">
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <UIcon name="i-lucide-activity" class="size-5 text-primary-400" />
                  <h2 class="font-semibold text-white">Santé des Services &amp; Remédiation guidée</h2>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <UButton
                    size="xs"
                    variant="soft"
                    icon="i-lucide-refresh-cw"
                    :loading="checkingServices"
                    @click="refreshServicesAndModels"
                  >
                    Vérifier services &amp; modèles
                  </UButton>
                  <UButton
                    size="xs"
                    color="primary"
                    variant="soft"
                    icon="i-lucide-rotate-cw"
                    :loading="restartingWorker"
                    @click="handleRestartWorker"
                  >
                    Relancer Worker IA
                  </UButton>
                  <UButton
                    size="xs"
                    color="neutral"
                    variant="soft"
                    icon="i-lucide-terminal"
                    @click="openShellConfirmation({ id: 'custom', label: 'Exécuter une commande shell', description: 'Saisissez ou vérifiez la commande avant de la valider.', command: 'worker/.venv/bin/python --version' })"
                  >
                    Commande manuelle...
                  </UButton>
                </div>
              </div>
            </template>

            <div v-if="servicesDiag" class="space-y-4 text-sm">
              <div class="grid gap-2 md:grid-cols-2 lg:grid-cols-3">
                <div
                  v-for="svc in servicesDiag.services"
                  :key="svc.id"
                  class="flex items-start justify-between gap-2 rounded-lg border border-gray-800 bg-gray-950/60 p-3 text-xs"
                >
                  <div class="min-w-0">
                    <p class="font-medium text-white">{{ svc.label }}</p>
                    <p class="break-all text-gray-400">{{ svc.detail }}</p>
                  </div>
                  <UBadge :color="svc.ok ? 'success' : 'error'" size="xs">
                    {{ svc.ok ? 'OK' : 'Inactif' }}
                  </UBadge>
                </div>
              </div>

              <div v-if="servicesDiag.remediations.length > 0" class="space-y-2">
                <p class="text-xs font-medium text-amber-300">
                  Actions de remédiation recommandées (validation requise avant exécution) :
                </p>
                <div
                  v-for="rem in servicesDiag.remediations"
                  :key="rem.id"
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-950/20 p-3 text-xs"
                >
                  <div class="space-y-0.5">
                    <p class="font-semibold text-white">{{ rem.label }}</p>
                    <p class="text-gray-300">{{ rem.description }}</p>
                    <code class="block text-[11px] text-primary-300">{{ rem.command }}</code>
                  </div>
                  <UButton
                    size="xs"
                    color="warning"
                    icon="i-lucide-terminal"
                    @click="openShellConfirmation(rem)"
                  >
                    Préparer &amp; valider
                  </UButton>
                </div>
              </div>
            </div>
            <div v-else class="text-xs text-gray-400">
              Cliquez sur « Vérifier services &amp; modèles » pour contrôler l'API Rust, le Worker IA Python, FFmpeg, Deno et tous les modèles locaux.
            </div>
          </UCard>

          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center gap-2">
                <UIcon name="i-lucide-wrench" class="size-5 text-primary-400" />
                <h2 class="font-semibold text-white">Diagnostics FFmpeg &amp; Stockage partagé</h2>
              </div>
            </template>

            <div class="space-y-4 text-sm">
              <div v-if="systemDiag" class="space-y-1 rounded-lg bg-gray-950/60 p-3 text-xs">
                <div><span class="text-gray-400">Dossier commun (app_data_dir) :</span> <code class="text-primary-300">{{ systemDiag.appDataDir }}</code></div>
                <div><span class="text-gray-400">Plateforme :</span> {{ systemDiag.platform }} ({{ systemDiag.arch }})</div>
                <div><span class="text-gray-400">Espace disponible :</span> {{ formatBytes(systemDiag.availableBytes) }} / {{ formatBytes(systemDiag.totalBytes) }}</div>
              </div>

              <div v-if="binaries" class="grid gap-3 md:grid-cols-2">
                <div class="space-y-2 rounded-lg border border-gray-800 bg-gray-950/60 p-3">
                  <div class="flex items-center justify-between">
                    <span class="font-medium text-white">ffmpeg</span>
                    <UBadge :color="binaries.ffmpeg.available ? 'success' : 'error'" size="xs">
                      {{ binaries.ffmpeg.available ? binaries.ffmpeg.version ?? 'OK' : 'Absent' }}
                    </UBadge>
                  </div>
                  <p class="break-all text-xs text-gray-400">{{ binaries.ffmpeg.path ?? binaries.ffmpeg.error }}</p>
                  <UButton size="xs" variant="soft" @click="handlePickBinary('ffmpeg')">Choisir binaire...</UButton>
                </div>

                <div class="space-y-2 rounded-lg border border-gray-800 bg-gray-950/60 p-3">
                  <div class="flex items-center justify-between">
                    <span class="font-medium text-white">ffprobe</span>
                    <UBadge :color="binaries.ffprobe.available ? 'success' : 'error'" size="xs">
                      {{ binaries.ffprobe.available ? binaries.ffprobe.version ?? 'OK' : 'Absent' }}
                    </UBadge>
                  </div>
                  <p class="break-all text-xs text-gray-400">{{ binaries.ffprobe.path ?? binaries.ffprobe.error }}</p>
                  <UButton size="xs" variant="soft" @click="handlePickBinary('ffprobe')">Choisir binaire...</UButton>
                </div>
              </div>
            </div>
          </UCard>
        </div>

        <!-- Tab 4: Styles & Mises à jour -->
        <div v-else-if="item.value === 'updates'" class="mt-4 space-y-6">
          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center gap-2">
                <UIcon name="i-lucide-download-cloud" class="size-5 text-primary-400" />
                <h2 class="font-semibold text-white">Mises à jour signées</h2>
              </div>
            </template>

            <div class="flex flex-wrap items-center justify-between gap-3">
              <div class="text-sm text-gray-300">
                <template v-if="updateResult">
                  <span v-if="updateResult.available" class="font-medium text-primary-400">
                    Nouvelle version disponible : {{ updateResult.version }} (actuelle : {{ updateResult.currentVersion }})
                  </span>
                  <span v-else class="text-gray-400">
                    Vous utilisez déjà la dernière version ({{ updateResult.currentVersion }}).
                  </span>
                </template>
                <span v-else class="text-gray-400">
                  Vérification manuelle des mises à jour signées depuis GitHub Releases.
                </span>
              </div>

              <div class="flex items-center gap-2">
                <UButton
                  size="sm"
                  variant="soft"
                  color="primary"
                  icon="i-lucide-refresh-cw"
                  :loading="checkingUpdate"
                  @click="handleCheckUpdates"
                >
                  Vérifier les mises à jour
                </UButton>
                <UButton
                  v-if="updateResult?.available"
                  size="sm"
                  color="success"
                  icon="i-lucide-download"
                  :loading="installingUpdate"
                  @click="handleInstallUpdate"
                >
                  Installer
                </UButton>
              </div>
            </div>
          </UCard>

          <UCard class="border-gray-800/80 bg-gray-900/70">
            <template #header>
              <div class="flex items-center gap-2">
                <UIcon name="i-lucide-palette" class="size-5 text-primary-400" />
                <h2 class="font-semibold text-white">Styles visuels intégrés ({{ styles.length }})</h2>
              </div>
            </template>
            <div class="grid gap-3 md:grid-cols-2">
              <div
                v-for="s in styles"
                :key="s.id"
                class="rounded-xl border border-gray-800 bg-gray-950/60 p-3"
              >
                <div class="text-sm font-medium text-white">{{ s.name }}</div>
                <p class="mt-1 text-xs text-gray-400 line-clamp-2">{{ s.stylePrompt }}</p>
              </div>
            </div>
          </UCard>
        </div>
      </template>
    </UTabs>

    <!-- Modal de confirmation de commande Shell -->
    <UModal v-model:open="shellModalOpen" :title="pendingShellTitle || 'Valider la commande shell'">
      <template #body>
        <div class="space-y-3 text-sm">
          <p class="text-xs text-gray-300">{{ pendingShellDesc }}</p>
          <UFormField label="Commande à exécuter (modifiable)">
            <UTextarea v-model="pendingShellCmd" :rows="3" class="w-full font-mono text-xs" />
          </UFormField>
          <UFormField label="Répertoire de travail (optionnel)">
            <UInput v-model="pendingShellCwd" placeholder="(dossier par défaut)" class="w-full font-mono text-xs" />
          </UFormField>
          <div v-if="shellOutput" class="space-y-2 rounded-lg border border-gray-800 bg-gray-950 p-3 text-xs">
            <div class="flex items-center justify-between">
              <span class="font-semibold text-white">Résultat</span>
              <UBadge :color="shellOutput.exitCode === 0 ? 'success' : 'error'" size="xs">
                Code {{ shellOutput.exitCode }}
              </UBadge>
            </div>
            <pre v-if="shellOutput.stdout" class="max-h-40 overflow-auto whitespace-pre-wrap text-emerald-300">{{ shellOutput.stdout }}</pre>
            <pre v-if="shellOutput.stderr" class="max-h-40 overflow-auto whitespace-pre-wrap text-amber-300">{{ shellOutput.stderr }}</pre>
          </div>
        </div>
      </template>
      <template #footer>
        <div class="flex justify-end gap-2">
          <UButton variant="ghost" color="neutral" @click="shellModalOpen = false">Fermer</UButton>
          <UButton color="primary" icon="i-lucide-play" :loading="runningShell" @click="executeValidatedShellCommand">
            Valider et exécuter
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
