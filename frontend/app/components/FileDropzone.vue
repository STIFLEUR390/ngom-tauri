<script setup lang="ts">
const props = withDefaults(
  defineProps<{
    modelValue: File | null
    accept?: string
    label: string
    hint?: string
    icon?: string
    compact?: boolean
  }>(),
  {
    accept: undefined,
    hint: undefined,
    icon: 'i-lucide-upload-cloud',
    compact: false,
  },
)

const emit = defineEmits<{
  'update:modelValue': [file: File | null]
}>()

const inputEl = ref<HTMLInputElement | null>(null)
const isDragging = ref(false)

function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} o`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} Ko`
  return `${(bytes / (1024 * 1024)).toFixed(1)} Mo`
}

function handleFiles(files: FileList | null | undefined) {
  const file = files?.[0] ?? null
  if (file) emit('update:modelValue', file)
}

function onInputChange(event: Event) {
  const input = event.target as HTMLInputElement
  handleFiles(input.files)
}

function onDrop(event: DragEvent) {
  isDragging.value = false
  handleFiles(event.dataTransfer?.files)
}

function clearFile() {
  emit('update:modelValue', null)
  if (inputEl.value) inputEl.value.value = ''
}
</script>

<template>
  <div class="space-y-1.5">
    <div
      role="button"
      tabindex="0"
      :aria-label="label"
      class="group relative flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-dashed transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary-500"
      :class="[
        compact ? 'px-3.5 py-2.5' : 'px-4 py-5',
        isDragging
          ? 'border-primary-400 bg-primary-500/10'
          : modelValue
            ? 'border-emerald-500/40 bg-emerald-950/20'
            : 'border-gray-700/80 bg-gray-950/60 hover:border-gray-600 hover:bg-gray-900/60',
      ]"
      @click="inputEl?.click()"
      @keydown.enter.prevent="inputEl?.click()"
      @keydown.space.prevent="inputEl?.click()"
      @dragover.prevent="isDragging = true"
      @dragleave.prevent="isDragging = false"
      @drop.prevent="onDrop"
    >
      <input
        ref="inputEl"
        type="file"
        :accept="accept"
        class="sr-only"
        @change="onInputChange"
      >

      <div class="flex min-w-0 items-center gap-3">
        <div
          class="flex shrink-0 items-center justify-center rounded-lg border"
          :class="[
            compact ? 'size-8' : 'size-10',
            modelValue
              ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-400'
              : 'border-gray-800 bg-gray-900 text-gray-400 group-hover:text-gray-200',
          ]"
        >
          <UIcon :name="modelValue ? 'i-lucide-file-check-2' : icon" class="size-4" />
        </div>

        <div class="min-w-0">
          <p v-if="modelValue" class="truncate text-sm font-medium text-white">
            {{ modelValue.name }}
            <span class="ml-1.5 text-xs font-normal text-gray-400">
              ({{ formatFileSize(modelValue.size) }})
            </span>
          </p>
          <template v-else>
            <p class="text-sm font-medium text-gray-200">
              {{ label }}
            </p>
            <p v-if="hint" class="text-xs text-gray-400">
              {{ hint }}
            </p>
          </template>
        </div>
      </div>

      <UButton
        v-if="modelValue"
        type="button"
        size="xs"
        variant="ghost"
        color="neutral"
        icon="i-lucide-x"
        aria-label="Retirer le fichier"
        @click.stop="clearFile"
      />
      <span v-else class="hidden text-xs font-medium text-primary-400 sm:inline">
        Parcourir
      </span>
    </div>
  </div>
</template>
