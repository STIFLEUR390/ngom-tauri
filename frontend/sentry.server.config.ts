import * as Sentry from '@sentry/nuxt'

const dsn =
  process.env.NUXT_PUBLIC_SENTRY_DSN ||
  process.env.SENTRY_DSN ||
  'https://997458c072cf44dd812335e6545a4cca@rustrak-api.applix.fr/14'

if (dsn) {
  Sentry.init({
    dsn,
    environment: process.env.SENTRY_ENVIRONMENT || 'production',
    enableLogs: true,
    integrations: [
      Sentry.consoleLoggingIntegration({ levels: ['warn', 'error'] }),
    ],
    tracesSampleRate: 0.2,
  })
}
