<script setup lang="ts">
useHead({
  htmlAttrs: {
    class: 'dark',
  },
})

const mobileMenuOpen = ref(false)
</script>

<template>
  <UApp>
    <div class="flex min-h-screen bg-gray-950 text-gray-100">
      <!-- Desktop Sidebar -->
      <aside class="hidden w-64 shrink-0 border-r border-gray-800/80 lg:sticky lg:top-0 lg:block lg:h-screen">
        <AppSidebar />
      </aside>

      <!-- Main Column -->
      <div class="flex min-w-0 flex-1 flex-col">
        <!-- Mobile / Tablet Header -->
        <header class="sticky top-0 z-40 flex items-center justify-between border-b border-gray-800/80 bg-gray-900/80 px-4 py-3 backdrop-blur lg:hidden">
          <NuxtLink to="/" class="flex items-center gap-2 font-semibold tracking-tight text-white">
            <UIcon name="i-lucide-audio-waveform" class="size-5 text-primary-400" />
            <span>Ngom Studio</span>
            <UBadge color="primary" variant="subtle" size="xs">Desktop</UBadge>
          </NuxtLink>

          <UButton
            type="button"
            variant="ghost"
            color="neutral"
            icon="i-lucide-menu"
            aria-label="Ouvrir le menu"
            @click="mobileMenuOpen = true"
          />
        </header>

        <!-- Mobile Slide-over Drawer -->
        <USlideover v-model:open="mobileMenuOpen" side="left" class="lg:hidden">
          <template #content>
            <div class="h-full bg-gray-950">
              <AppSidebar @navigate="mobileMenuOpen = false" />
            </div>
          </template>
        </USlideover>

        <!-- Workspace -->
        <main class="mx-auto w-full max-w-7xl flex-1 px-4 py-6 sm:px-6 lg:px-8">
          <NuxtPage />
        </main>
      </div>
    </div>
  </UApp>
</template>
