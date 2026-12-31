import { getOriginPattern, normalizeApiUrl, syncCookiesToNgom } from '../lib/cookies.js';

const apiUrlLabel = document.getElementById('apiUrlLabel');
const lastSyncLabel = document.getElementById('lastSyncLabel');
const syncBtn = document.getElementById('syncBtn');
const optionsBtn = document.getElementById('optionsBtn');
const statusMsg = document.getElementById('statusMsg');

let cachedApiUrl = '';

async function refreshState() {
  const data = await chrome.storage.local.get([
    'ngomApiUrl',
    'lastSyncAt',
    'lastSyncStatus',
    'lastSyncCount',
    'lastSyncError',
  ]);
  cachedApiUrl = data.ngomApiUrl || '';
  apiUrlLabel.textContent = cachedApiUrl || 'Non configurée';

  if (data.lastSyncAt) {
    const dt = new Date(data.lastSyncAt).toLocaleString();
    const countInfo = data.lastSyncCount ? ` (${data.lastSyncCount} cookies)` : '';
    lastSyncLabel.textContent = `${dt}${countInfo}`;
  } else {
    lastSyncLabel.textContent = 'Jamais';
  }

  if (data.lastSyncStatus === 'error' && data.lastSyncError) {
    statusMsg.className = 'status err';
    statusMsg.textContent = data.lastSyncError;
  }
}

syncBtn.addEventListener('click', async () => {
  statusMsg.className = 'status';
  statusMsg.textContent = '';

  let apiUrl;
  let originPattern;
  try {
    apiUrl = normalizeApiUrl(cachedApiUrl);
    originPattern = getOriginPattern(apiUrl);
  } catch (err) {
    statusMsg.className = 'status err';
    statusMsg.textContent = err instanceof Error ? err.message : 'URL invalide';
    return;
  }

  // Request optional host permission immediately on user click before any other await
  const granted = await chrome.permissions.request({ origins: [originPattern] });
  if (!granted) {
    statusMsg.className = 'status err';
    statusMsg.textContent = "Permission refusée pour accéder à l'API Ngom.";
    return;
  }

  syncBtn.disabled = true;
  syncBtn.textContent = 'Synchronisation...';
  try {
    const result = await syncCookiesToNgom();
    statusMsg.className = 'status ok';
    statusMsg.textContent = `${result.count} cookies envoyés à Ngom.`;
    await refreshState();
  } catch (err) {
    statusMsg.className = 'status err';
    statusMsg.textContent = err instanceof Error ? err.message : 'Erreur inattendue';
  } finally {
    syncBtn.disabled = false;
    syncBtn.textContent = 'Synchroniser maintenant';
  }
});

optionsBtn.addEventListener('click', () => {
  chrome.runtime.openOptionsPage();
});

refreshState();
