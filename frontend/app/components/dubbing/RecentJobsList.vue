<script setup lang="ts">
import type { DubbingJob } from '~/types/dubbing'

defineProps<{
  jobs: DubbingJob[]
}>()

const emit = defineEmits<{
  cancel: [id: string]
  retry: [id: string]
  delete: [id: string]
}>()

function statusBadgeColor(status: string): 'success' | 'error' | 'warning' | 'primary' | 'neutral' {
  if (status === 'completed') return 'success'
  if (status === 'failed') return 'error'
  if (status === 'ready_for_review') return 'warning'
  return 'primary'
}

function statusLabel(status: string): string {
  const labels: Record<string, string> = {
    queued: 'En file',
    ingesting: 'Téléchargement',
    separating_audio: 'Séparation audio',
    transcribing: 'Transcription',
    translating: 'Traduction',
    ready_for_review: 'Prêt pour révision',
    synthesizing: 'Synthèse vocale',
    mixing: 'Mixage',
    completed: 'Terminé',
    failed: 'Échec',
  }
  return labels[status] ?? status
}

function isJobActive(status: string): boolean {
  return !['completed', 'failed', 'ready_for_review'].includes(status)
}
</script>

<template>
  <UCard class="border-gray-800/80 bg-gray-900/60">
    <template #header>
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-history" class="size-4 text-primary-400" />
          <h2 class="text-sm font-semibold text-white">Projets récents</h2>
        </div>
        <UBadge color="neutral" variant="subtle" size="xs">{{ jobs.length }}</UBadge>
      </div>
    </template>

    <div v-if="jobs.length === 0" class="py-8 text-center text-xs text-gray-400">
      Aucun doublage récent. Lancez votre première vidéo à gauche.
    </div>

    <div v-else class="divide-y divide-gray-800/80">
      <div
        v-for="item in jobs"
        :key="item.id"
        class="studio-list-item flex flex-col gap-2 py-3 first:pt-0 last:pb-0"
      >
        <div class="flex items-start justify-between gap-2">
          <NuxtLink
            :to="`/jobs/${item.id}`"
            class="min-w-0 flex-1 truncate text-sm font-medium text-gray-100 hover:text-primary-400"
            :title="item.source_url || `Upload local (${item.id})`"
          >
            {{ item.source_url || `Fichier local · ${item.id.slice(0, 8)}` }}
          </NuxtLink>

          <UBadge :color="statusBadgeColor(item.status)" variant="subtle" size="xs" class="shrink-0">
            {{ statusLabel(item.status) }}
          </UBadge>
        </div>

        <UProgress
          v-if="isJobActive(item.status)"
          :model-value="item.progress"
          size="xs"
        />

        <div class="flex items-center justify-between gap-2 text-xs text-gray-400">
          <span>
            {{ item.source_lang.toUpperCase() }} → {{ item.target_lang.toUpperCase() }} · {{ item.translation_provider }}
          </span>

          <div class="flex items-center gap-1">
            <UButton
              :to="`/jobs/${item.id}`"
              variant="ghost"
              color="primary"
              size="xs"
              icon="i-lucide-arrow-up-right"
              aria-label="Ouvrir le studio"
            />
            <UButton
              v-if="isJobActive(item.status)"
              type="button"
              variant="ghost"
              color="warning"
              size="xs"
              icon="i-lucide-square"
              aria-label="Annuler le projet"
              @click="emit('cancel', item.id)"
            />
            <UButton
              v-if="item.status === 'failed'"
              type="button"
              variant="ghost"
              color="primary"
              size="xs"
              icon="i-lucide-rotate-ccw"
              aria-label="Relancer le projet"
              @click="emit('retry', item.id)"
            />
            <UButton
              type="button"
              variant="ghost"
              color="error"
              size="xs"
              icon="i-lucide-trash-2"
              aria-label="Supprimer le projet"
              @click="emit('delete', item.id)"
            />
          </div>
        </div>
      </div>
    </div>
  </UCard>
</template>
