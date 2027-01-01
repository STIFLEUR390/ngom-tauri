<script setup lang="ts">
import type { SpeakerProfile, TranscriptSegment } from '~/types/dubbing'

const props = defineProps<{
  segment: TranscriptSegment
  speakers: SpeakerProfile[]
  isActive?: boolean
  isRegenerating?: boolean
  audioUrl?: string
}>()

const emit = defineEmits<{
  seek: [seconds: number]
  regenerate: [segmentId: number]
  remove: [segmentId: number]
}>()

const showPhonetic = ref(Boolean(props.segment.phonetic_text))

function formatTime(sec: number) {
  const m = Math.floor(sec / 60)
  const s = (sec % 60).toFixed(1).padStart(4, '0')
  return `${m}:${s}`
}
</script>

<template>
  <div
    class="studio-list-item rounded-xl border p-3.5 space-y-2.5 transition-colors"
    :class="
      isActive
        ? 'border-primary-500/60 bg-primary-950/20 shadow-[0_0_0_1px_rgba(16,185,129,0.2)]'
        : 'border-gray-800/80 bg-gray-950/60 hover:border-gray-700/80'
    "
  >
    <!-- Top bar: timecode, speaker, actions -->
    <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded-md bg-primary-500/10 px-2 py-0.5 font-mono text-primary-300 hover:bg-primary-500/20 cursor-pointer"
          title="Aller à ce timecode dans la vidéo"
          @click="emit('seek', segment.start)"
        >
          <UIcon name="i-lucide-play" class="size-3" />
          {{ formatTime(segment.start) }} → {{ formatTime(segment.end) }}
        </button>

        <input
          v-model.number="segment.start"
          type="number"
          step="0.1"
          min="0"
          aria-label="Début (s)"
          class="w-16 rounded-md border border-gray-800 bg-gray-900 px-1.5 py-0.5 font-mono text-xs text-gray-200 focus:border-primary-500 focus:outline-none"
        >
        <span class="text-gray-600">→</span>
        <input
          v-model.number="segment.end"
          type="number"
          step="0.1"
          min="0"
          aria-label="Fin (s)"
          class="w-16 rounded-md border border-gray-800 bg-gray-900 px-1.5 py-0.5 font-mono text-xs text-gray-200 focus:border-primary-500 focus:outline-none"
        >
      </div>

      <div class="flex flex-wrap items-center gap-1.5">
        <UBadge v-if="segment.speed_ratio && segment.speed_ratio > 1" color="warning" variant="soft" size="xs">
          {{ segment.speed_ratio }}x
        </UBadge>

        <USelect
          v-model="segment.speaker_id"
          :items="speakers.map((s) => ({ label: s.label, value: s.id }))"
          size="xs"
          class="w-36"
        />

        <UButton
          type="button"
          variant="ghost"
          color="neutral"
          size="xs"
          icon="i-lucide-audio-lines"
          :title="showPhonetic ? 'Masquer la phonétique' : 'Éditer la phonétique'"
          @click="showPhonetic = !showPhonetic"
        />

        <UButton
          type="button"
          variant="soft"
          color="primary"
          size="xs"
          icon="i-lucide-refresh-cw"
          :loading="isRegenerating"
          @click="emit('regenerate', segment.id)"
        >
          Régénérer
        </UButton>

        <UButton
          type="button"
          variant="ghost"
          color="error"
          size="xs"
          icon="i-lucide-trash-2"
          aria-label="Supprimer ce segment"
          @click="emit('remove', segment.id)"
        />
      </div>
    </div>

    <!-- Original & Translated -->
    <p class="text-xs leading-relaxed text-gray-400">
      {{ segment.original_text }}
    </p>

    <UTextarea
      v-model="segment.translated_text"
      :rows="2"
      autoresize
      class="w-full text-sm"
      placeholder="Texte traduit..."
    />

    <UInput
      v-if="showPhonetic"
      v-model="segment.phonetic_text"
      size="xs"
      icon="i-lucide-audio-lines"
      class="w-full"
      placeholder="Prononciation phonétique TTS (ex: païtonne, [[mot|phonétique]] ou ipa:...)"
    />

    <audio
      v-if="audioUrl"
      controls
      class="h-8 w-full"
      :src="audioUrl"
    />
  </div>
</template>
