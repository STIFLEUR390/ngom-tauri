<template>
  <UApp>
    <div class="min-h-screen bg-gray-950 text-gray-100">
      <header class="border-b border-gray-800 bg-gray-900/70 backdrop-blur sticky top-0 z-40">
        <div class="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-4 px-4 py-3">
          <div class="flex items-center gap-6">
            <NuxtLink to="/" class="flex items-center gap-2.5 font-semibold tracking-tight text-white">
              <UIcon name="i-lucide-audio-waveform" class="size-6 text-primary-400" />
              <span class="text-lg">Ngom Studio</span>
              <UBadge color="primary" variant="subtle" size="xs">Desktop</UBadge>
            </NuxtLink>

            <nav class="flex items-center gap-1">
              <UButton
                to="/"
                variant="ghost"
                color="neutral"
                size="sm"
                icon="i-lucide-languages"
                active-class="bg-gray-800 text-white"
              >
                Doublage IA
              </UButton>
              <UButton
                to="/stories"
                variant="ghost"
                color="neutral"
                size="sm"
                icon="i-lucide-clapperboard"
                active-class="bg-gray-800 text-white"
              >
                Histoires 9:16
              </UButton>
              <UButton
                to="/stories/wizard"
                variant="ghost"
                color="neutral"
                size="sm"
                icon="i-lucide-wand-sparkles"
                active-class="bg-gray-800 text-white"
              >
                Assistant
              </UButton>
              <UButton
                to="/stories/studio"
                variant="ghost"
                color="neutral"
                size="sm"
                icon="i-lucide-film"
                active-class="bg-gray-800 text-white"
              >
                Studio
              </UButton>
              <UButton
                to="/stories/settings"
                variant="ghost"
                color="neutral"
                size="sm"
                icon="i-lucide-settings"
                active-class="bg-gray-800 text-white"
              >
                Réglages
              </UButton>
            </nav>
          </div>

          <div class="hidden items-center gap-3 text-xs text-gray-400 md:flex">
            <span>WhisperX · Demucs · NeuTTS · Kokoro ONNX · FFmpeg</span>
          </div>
        </div>
      </header>

      <main class="mx-auto max-w-7xl px-4 py-8">
        <NuxtPage />
      </main>
    </div>
  </UApp>
</template>
