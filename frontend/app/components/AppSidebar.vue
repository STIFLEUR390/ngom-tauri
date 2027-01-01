<script setup lang="ts">
const route = useRoute()
const { apiOk, checking, checkHealth } = useApiHealth()

const emit = defineEmits<{
  navigate: []
}>()

const sections = [
  {
    title: 'Doublage Vidéo',
    items: [
      { label: 'Nouveau doublage', to: '/', icon: 'i-lucide-languages', exact: true },
    ],
  },
  {
    title: 'Histoires 9:16',
    items: [
      { label: 'Projets', to: '/stories', icon: 'i-lucide-clapperboard', exact: true },
      { label: 'Assistant', to: '/stories/wizard', icon: 'i-lucide-wand-sparkles', exact: false },
      { label: 'Studio', to: '/stories/studio', icon: 'i-lucide-film', exact: false },
    ],
  },
  {
    title: 'Système',
    items: [
      { label: 'Réglages & Modèles', to: '/stories/settings', icon: 'i-lucide-settings', exact: false },
    ],
  },
]

function isActive(to: string, exact: boolean): boolean {
  if (exact) return route.path === to
  return route.path.startsWith(to)
}

onMounted(() => {
  checkHealth()
})
</script>

<template>
  <div class="flex h-full flex-col justify-between bg-gray-900/60 p-4">
    <div class="space-y-6">
      <!-- Brand -->
      <NuxtLink
        to="/"
        class="flex items-center gap-2.5 rounded-xl px-2 py-1.5 transition-colors hover:bg-gray-800/50"
        @click="emit('navigate')"
      >
        <div class="flex size-8 items-center justify-center rounded-lg bg-primary-500/15 text-primary-400 ring-1 ring-primary-500/30">
          <UIcon name="i-lucide-audio-waveform" class="size-4" />
        </div>
        <div class="min-w-0">
          <div class="flex items-center gap-1.5">
            <span class="font-semibold tracking-tight text-white">Ngom Studio</span>
            <UBadge color="primary" variant="subtle" size="xs">Desktop</UBadge>
          </div>
          <p class="text-[11px] text-gray-400">Doublage &amp; Stories IA</p>
        </div>
      </NuxtLink>

      <!-- Navigation -->
      <nav aria-label="Navigation principale" class="space-y-5">
        <div v-for="section in sections" :key="section.title" class="space-y-1">
          <p class="px-2.5 text-[11px] font-semibold uppercase tracking-wider text-gray-500">
            {{ section.title }}
          </p>
          <NuxtLink
            v-for="item in section.items"
            :key="item.to"
            :to="item.to"
            class="flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium transition-colors"
            :class="
              isActive(item.to, item.exact)
                ? 'bg-primary-500/15 text-primary-300 ring-1 ring-primary-500/25'
                : 'text-gray-300 hover:bg-gray-800/70 hover:text-white'
            "
            @click="emit('navigate')"
          >
            <UIcon :name="item.icon" class="size-4 shrink-0" />
            <span class="truncate">{{ item.label }}</span>
          </NuxtLink>
        </div>
      </nav>
    </div>

    <!-- System Status Footer -->
    <div class="space-y-2 border-t border-gray-800/80 pt-3">
      <NuxtLink
        to="/stories/settings?tab=system"
        class="flex items-center justify-between rounded-lg border border-gray-800/80 bg-gray-950/60 px-3 py-2 text-xs transition-colors hover:border-gray-700"
        @click="emit('navigate')"
      >
        <div class="flex items-center gap-2 min-w-0">
          <span
            class="size-2 shrink-0 rounded-full"
            :class="
              apiOk === true
                ? 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.6)]'
                : apiOk === false
                  ? 'bg-red-400'
                  : 'bg-gray-500 animate-pulse'
            "
          />
          <span class="truncate text-gray-300">
            {{ apiOk === true ? 'Moteur IA prêt' : apiOk === false ? 'API hors ligne' : 'Vérification...' }}
          </span>
        </div>
        <UIcon
          :name="checking ? 'i-lucide-loader-2' : 'i-lucide-chevron-right'"
          class="size-3.5 text-gray-500"
          :class="{ 'animate-spin': checking }"
        />
      </NuxtLink>
    </div>
  </div>
</template>
