<script setup lang="ts">
import {
  cleanupProjectOrphans,
  createProject,
  deleteProject,
  duplicateProject,
  exportProjectZip,
  importProjectZip,
  listProjectsOverview,
  setProjectArchived,
} from '~/lib/ipc/projects'
import { pickFile, pickTextFile, saveFile } from '~/lib/ipc/dialog'
import { getIpcErrorMessage } from '~/lib/ipc/client'
import type { ProjectOverview } from '~/lib/ipc/types'

const router = useRouter()

const overviews = ref<ProjectOverview[]>([])
const loading = ref(false)
const errorMsg = ref<string | null>(null)
const statusMsg = ref<string | null>(null)

const searchQuery = ref('')
const showArchived = ref(false)

const createOpen = ref(false)
const newName = ref('')
const newDescription = ref('')
const newLanguage = ref('fr')
const newSourceText = ref('')
const isCreating = ref(false)

const filteredOverviews = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  return overviews.value.filter((item) => {
    if (!showArchived.value && item.project.isArchived) return false
    if (!q) return true
    return (
      item.project.name.toLowerCase().includes(q) ||
      (item.project.description ?? '').toLowerCase().includes(q)
    )
  })
})

async function refreshProjects() {
  loading.value = true
  errorMsg.value = null
  try {
    overviews.value = await listProjectsOverview()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    loading.value = false
  }
}

async function handlePickSourceFile() {
  try {
    const result = await pickTextFile()
    if (result) {
      newSourceText.value = result.content
      if (!newName.value.trim()) {
        newName.value = result.name.replace(/\.(txt|md)$/i, '')
      }
    }
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleCreateProject() {
  if (!newName.value.trim()) return
  isCreating.value = true
  errorMsg.value = null
  try {
    const created = await createProject({
      name: newName.value.trim(),
      description: newDescription.value.trim() || null,
      language: newLanguage.value,
      sourceText: newSourceText.value.trim() || null,
    })
    createOpen.value = false
    newName.value = ''
    newDescription.value = ''
    newSourceText.value = ''
    await refreshProjects()
    router.push(`/stories/wizard?projectId=${created.id}`)
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  } finally {
    isCreating.value = false
  }
}

async function handleImportZip() {
  errorMsg.value = null
  try {
    const path = await pickFile('Importer un projet (.zip)', ['zip'])
    if (!path) return
    const project = await importProjectZip(path)
    statusMsg.value = `Projet "${project.name}" importé.`
    await refreshProjects()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleExportZip(id: string, name: string) {
  errorMsg.value = null
  try {
    const dest = await saveFile(`Exporter "${name}"`, `${name}.zip`, ['zip'])
    if (!dest) return
    const outPath = await exportProjectZip(id, dest)
    statusMsg.value = `Archive exportée : ${outPath}`
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleDuplicate(id: string) {
  try {
    await duplicateProject(id)
    await refreshProjects()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleArchive(id: string, archived: boolean) {
  try {
    await setProjectArchived(id, archived)
    await refreshProjects()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleDelete(id: string) {
  try {
    await deleteProject(id)
    await refreshProjects()
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

async function handleCleanup() {
  try {
    const report = await cleanupProjectOrphans()
    statusMsg.value = `Nettoyage terminé : ${report.removedProjectDirs.length} dossier(s), ${report.removedFiles.length} fichier(s) supprimé(s).`
  } catch (err) {
    errorMsg.value = getIpcErrorMessage(err)
  }
}

onMounted(() => {
  refreshProjects()
})
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold text-white">Création d’Histoires 9:16</h1>
        <p class="mt-1 text-sm text-gray-400">
          Transformez un conte ou récit en épisodes vidéo courts (TikTok, Shorts, Reels) en local.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton icon="i-lucide-plus" color="primary" @click="createOpen = true">
          Nouveau projet
        </UButton>
        <UButton icon="i-lucide-upload" variant="soft" color="neutral" @click="handleImportZip">
          Importer ZIP
        </UButton>
        <UButton icon="i-lucide-sparkles" variant="ghost" color="neutral" @click="handleCleanup">
          Nettoyer orphelins
        </UButton>
      </div>
    </div>

    <UAlert v-if="errorMsg" color="error" variant="soft" :title="errorMsg" icon="i-lucide-alert-circle" />
    <UAlert v-if="statusMsg" color="success" variant="soft" :title="statusMsg" icon="i-lucide-check-circle" />

    <div class="flex flex-wrap items-center justify-between gap-3">
      <UInput
        v-model="searchQuery"
        icon="i-lucide-search"
        placeholder="Rechercher un projet..."
        class="w-full max-w-sm"
      />
      <div class="flex items-center gap-3">
        <UCheckbox v-model="showArchived" label="Afficher les archives" />
        <UButton icon="i-lucide-refresh-cw" variant="ghost" color="neutral" :loading="loading" @click="refreshProjects">
          Actualiser
        </UButton>
      </div>
    </div>

    <div v-if="loading && overviews.length === 0" class="py-12 text-center text-gray-400">
      Chargement des projets...
    </div>

    <UCard v-else-if="filteredOverviews.length === 0" class="border-gray-800 bg-gray-900/60">
      <div class="py-10 text-center space-y-3">
        <UIcon name="i-lucide-clapperboard" class="mx-auto size-10 text-gray-500" />
        <p class="text-sm text-gray-400">Aucun projet d’histoire trouvé.</p>
        <UButton color="primary" @click="createOpen = true">Créer un premier projet</UButton>
      </div>
    </UCard>

    <div v-else class="grid gap-4 md:grid-cols-2 lg:grid-cols-3">
      <UCard
        v-for="item in filteredOverviews"
        :key="item.project.id"
        class="border-gray-800 bg-gray-900/70 flex flex-col justify-between"
      >
        <div class="space-y-3">
          <div class="flex items-start justify-between gap-2">
            <div>
              <h3 class="font-semibold text-white">{{ item.project.name }}</h3>
              <p v-if="item.project.description" class="mt-0.5 text-xs text-gray-400 line-clamp-2">
                {{ item.project.description }}
              </p>
            </div>
            <UBadge :color="item.project.isArchived ? 'neutral' : 'primary'" variant="subtle" size="xs">
              {{ item.status }}
            </UBadge>
          </div>

          <div class="grid grid-cols-3 gap-2 rounded-lg bg-gray-950/60 p-2.5 text-center text-xs">
            <div>
              <div class="font-semibold text-white">{{ item.episodesCount }}</div>
              <div class="text-gray-400">Épisodes</div>
            </div>
            <div>
              <div class="font-semibold text-white">{{ item.scenesCount }}</div>
              <div class="text-gray-400">Scènes</div>
            </div>
            <div>
              <div class="font-semibold text-white">{{ item.shotsCount }}</div>
              <div class="text-gray-400">Plans</div>
            </div>
          </div>

          <div v-if="item.platformNames.length" class="flex flex-wrap gap-1">
            <UBadge v-for="p in item.platformNames" :key="p" color="neutral" variant="outline" size="xs">
              {{ p }}
            </UBadge>
          </div>
        </div>

        <template #footer>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-1.5">
              <UButton
                :to="`/stories/studio?projectId=${item.project.id}`"
                size="xs"
                color="primary"
                icon="i-lucide-film"
              >
                Studio
              </UButton>
              <UButton
                :to="`/stories/wizard?projectId=${item.project.id}`"
                size="xs"
                variant="soft"
                color="neutral"
                icon="i-lucide-wand-sparkles"
              >
                Assistant
              </UButton>
            </div>

            <div class="flex items-center gap-1">
              <UButton
                size="xs"
                variant="ghost"
                color="neutral"
                icon="i-lucide-download"
                title="Exporter ZIP"
                @click="handleExportZip(item.project.id, item.project.name)"
              />
              <UButton
                size="xs"
                variant="ghost"
                color="neutral"
                icon="i-lucide-copy"
                title="Dupliquer"
                @click="handleDuplicate(item.project.id)"
              />
              <UButton
                size="xs"
                variant="ghost"
                color="neutral"
                :icon="item.project.isArchived ? 'i-lucide-archive-restore' : 'i-lucide-archive'"
                :title="item.project.isArchived ? 'Désarchiver' : 'Archiver'"
                @click="handleArchive(item.project.id, !item.project.isArchived)"
              />
              <UButton
                size="xs"
                variant="ghost"
                color="error"
                icon="i-lucide-trash-2"
                title="Supprimer"
                @click="handleDelete(item.project.id)"
              />
            </div>
          </div>
        </template>
      </UCard>
    </div>

    <UModal v-model:open="createOpen" title="Nouveau projet d’histoire">
      <template #body>
        <div class="space-y-4">
          <UFormField label="Nom du projet" required>
            <UInput v-model="newName" placeholder="Ex : Le Corbeau et le Renard" class="w-full" />
          </UFormField>

          <UFormField label="Description">
            <UInput v-model="newDescription" placeholder="Résumé court (optionnel)" class="w-full" />
          </UFormField>

          <UFormField label="Langue">
            <USelect
              v-model="newLanguage"
              :items="[
                { label: 'Français (fr)', value: 'fr' },
                { label: 'English (en)', value: 'en' },
                { label: 'Español (es)', value: 'es' },
              ]"
              class="w-full"
            />
          </UFormField>

          <UFormField label="Texte source (conte / récit)">
            <div class="mb-2">
              <UButton size="xs" variant="soft" icon="i-lucide-file-text" @click="handlePickSourceFile">
                Importer un fichier .txt / .md
              </UButton>
            </div>
            <UTextarea
              v-model="newSourceText"
              :rows="6"
              placeholder="Collez votre histoire ici..."
              class="w-full"
            />
          </UFormField>
        </div>
      </template>

      <template #footer>
        <div class="flex justify-end gap-2">
          <UButton variant="ghost" color="neutral" @click="createOpen = false">Annuler</UButton>
          <UButton color="primary" :loading="isCreating" :disabled="!newName.trim()" @click="handleCreateProject">
            Créer et ouvrir l’assistant
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
