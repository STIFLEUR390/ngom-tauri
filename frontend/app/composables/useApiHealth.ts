export function useApiHealth() {
  const config = useRuntimeConfig()
  const apiOk = useState<boolean | null>('ngom_api_health', () => null)
  const checking = useState<boolean>('ngom_api_health_checking', () => false)

  async function checkHealth() {
    if (!import.meta.client || checking.value) return
    checking.value = true
    try {
      await $fetch(`${config.public.apiBase}/health`, { timeout: 3000 })
      apiOk.value = true
    } catch {
      apiOk.value = false
    } finally {
      checking.value = false
    }
  }

  return {
    apiOk,
    checking,
    checkHealth,
  }
}
