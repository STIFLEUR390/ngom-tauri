<script setup lang="ts">
import type { JobStatus } from '~/types/dubbing'

const props = defineProps<{
  status: JobStatus
  progress: number
  currentStep: string
}>()

const steps = [
  { key: 'ingesting', label: 'Source' },
  { key: 'separating_audio', label: 'Séparation' },
  { key: 'transcribing', label: 'Transcription' },
  { key: 'translating', label: 'Traduction' },
  { key: 'ready_for_review', label: 'Révision' },
  { key: 'synthesizing', label: 'Clonage TTS' },
  { key: 'mixing', label: 'Mixage' },
  { key: 'completed', label: 'Terminé' },
]

const orderMap: Record<string, number> = {
  queued: 0,
  ingesting: 0,
  separating_audio: 1,
  transcribing: 2,
  translating: 3,
  ready_for_review: 4,
  synthesizing: 5,
  mixing: 6,
  completed: 7,
  failed: -1,
}

const currentIndex = computed(() => orderMap[props.status] ?? 0)
</script>

<template>
  <div class="rounded-xl border border-gray-800/80 bg-gray-900/60 p-4 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
      <span class="font-medium text-gray-200">{{ currentStep || status }}</span>
      <span class="font-mono text-gray-400">{{ progress }}%</span>
    </div>

    <UProgress :model-value="progress" :color="status === 'failed' ? 'error' : 'primary'" size="sm" />

    <div class="grid grid-cols-4 gap-1.5 pt-1 sm:grid-cols-8">
      <div
        v-for="(s, idx) in steps"
        :key="s.key"
        class="flex items-center gap-1.5 rounded-md px-2 py-1 text-[11px] transition-colors"
        :class="
          status === 'failed'
            ? 'bg-gray-950/50 text-gray-500'
            : idx < currentIndex || status === 'completed'
              ? 'bg-emerald-500/10 text-emerald-300'
              : idx === currentIndex
                ? 'bg-primary-500/15 font-semibold text-primary-300 ring-1 ring-primary-500/30'
                : 'bg-gray-950/40 text-gray-500'
        "
      >
        <UIcon
          :name="
            idx < currentIndex || status === 'completed'
              ? 'i-lucide-check'
              : idx === currentIndex && status !== 'failed'
                ? 'i-lucide-loader-2'
                : 'i-lucide-circle'
          "
          class="size-3 shrink-0"
          :class="{ 'animate-spin': idx === currentIndex && status !== 'ready_for_review' && status !== 'completed' && status !== 'failed' }"
        />
        <span class="truncate">{{ s.label }}</span>
      </div>
    </div>
  </div>
</template>
