<template>
  <UApp>
    <div class="min-h-screen bg-gray-950 text-gray-100">
      <header class="border-b border-gray-800 bg-gray-900/70 backdrop-blur">
        <div class="mx-auto flex max-w-6xl items-center justify-between px-4 py-4">
          <NuxtLink to="/" class="flex items-center gap-2.5 font-semibold tracking-tight text-white">
            <UIcon name="i-lucide-audio-waveform" class="size-6 text-primary-400" />
            <span class="text-lg">Ngom</span>
            <UBadge color="primary" variant="subtle" size="xs">CPU Dubbing Studio</UBadge>
          </NuxtLink>
          <div class="flex items-center gap-3 text-xs text-gray-400">
            <span>WhisperX + Demucs + NeuTTS</span>
          </div>
        </div>
      </header>

      <main class="mx-auto max-w-6xl px-4 py-8">
        <NuxtPage />
      </main>
    </div>
  </UApp>
</template>
