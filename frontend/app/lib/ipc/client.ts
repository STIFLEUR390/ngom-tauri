import { invoke } from '@tauri-apps/api/core'

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error('Mode navigateur : les commandes locales Story Creator nécessitent l’application desktop Ngom Studio.')
  }
  return invoke<T>(command, args)
}

export function getIpcErrorMessage(error: unknown): string {
  if (typeof error === 'string') {
    return error
  }
  if (error && typeof error === 'object') {
    const candidate = error as { message?: unknown; code?: unknown }
    if (typeof candidate.message === 'string') {
      return candidate.message
    }
  }
  return 'Erreur inconnue'
}
