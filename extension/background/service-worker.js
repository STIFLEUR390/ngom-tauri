import { ALARM_NAME, syncCookiesToNgom } from '../lib/cookies.js';

async function configureAlarm() {
  const { autoSyncEnabled = false, syncIntervalHours = 6 } =
    await chrome.storage.local.get(['autoSyncEnabled', 'syncIntervalHours']);

  await chrome.alarms.clear(ALARM_NAME);
  if (autoSyncEnabled) {
    const periodInMinutes = Math.max(15, Number(syncIntervalHours || 6) * 60);
    await chrome.alarms.create(ALARM_NAME, { periodInMinutes });
  }
}

async function runBackgroundSync() {
  try {
    return await syncCookiesToNgom();
  } catch (err) {
    const message = err instanceof Error ? err.message : 'Erreur de synchronisation';
    await chrome.storage.local.set({
      lastSyncStatus: 'error',
      lastSyncError: message,
    });
    await chrome.action.setBadgeText({ text: 'ERR' });
    await chrome.action.setBadgeBackgroundColor({ color: '#ef4444' });
    throw err;
  }
}

chrome.runtime.onInstalled.addListener(async () => {
  await configureAlarm();
});

chrome.runtime.onStartup.addListener(async () => {
  await configureAlarm();
});

chrome.alarms.onAlarm.addListener(async (alarm) => {
  if (alarm.name !== ALARM_NAME) return;
  try {
    await runBackgroundSync();
  } catch {
    // Error persisted in chrome.storage.local
  }
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  (async () => {
    try {
      if (message?.type === 'SYNC_NOW') {
        const result = await runBackgroundSync();
        sendResponse({ ok: true, result });
      } else if (message?.type === 'UPDATE_ALARM') {
        await configureAlarm();
        sendResponse({ ok: true });
      } else {
        sendResponse({ ok: false, error: 'Action inconnue' });
      }
    } catch (err) {
      sendResponse({
        ok: false,
        error: err instanceof Error ? err.message : 'Erreur inattendue',
      });
    }
  })();
  return true;
});
