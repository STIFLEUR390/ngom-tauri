import * as Sentry from '@sentry/nuxt'

const config = useRuntimeConfig()
const dsn = (config.public.sentryDsn as string) || ''

if (dsn) {
  Sentry.init({
    dsn,
    environment: (config.public.sentryEnvironment as string) || 'production',
    enableLogs: true,
    integrations: [
      Sentry.consoleLoggingIntegration({ levels: ['warn', 'error'] }),
    ],
    tracesSampleRate: 0.2,
  })
}
