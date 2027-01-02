export default defineNuxtConfig({
  ssr: false,
  compatibilityDate: '2025-01-01',
  devtools: { enabled: true },
  experimental: {
    appManifest: false,
  },
  modules: ['@nuxt/ui', '@sentry/nuxt/module'],
  colorMode: {
    preference: 'dark',
    fallback: 'dark',
  },
  css: ['~/assets/css/main.css'],
  runtimeConfig: {
    public: {
      apiBase: process.env.NUXT_PUBLIC_API_BASE || 'http://127.0.0.1:8080',
      sentryDsn:
        process.env.NUXT_PUBLIC_SENTRY_DSN ||
        process.env.SENTRY_DSN ||
        'https://997458c072cf44dd812335e6545a4cca@rustrak-api.applix.fr/14',
      sentryEnvironment: process.env.SENTRY_ENVIRONMENT || 'production',
    },
  },
})
