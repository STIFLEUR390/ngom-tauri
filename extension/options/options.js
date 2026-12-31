import { getOriginPattern, normalizeApiUrl } from '../lib/cookies.js';

const form = document.getElementById('optionsForm');
const apiUrlInput = document.getElementById('apiUrl');
const autoSyncInput = document.getElementById('autoSync');
const intervalSelect = document.getElementById('intervalHours');
const saveBtn = document.getElementById('saveBtn');
const statusMsg = document.getElementById('statusMsg');

async function loadOptions() {
  const {
    ngomApiUrl = '',
    autoSyncEnabled = false,
    syncIntervalHours = 6,
  } = await chrome.storage.local.get([
    'ngomApiUrl',
    'autoSyncEnabled',
    'syncIntervalHours',
  ]);
  apiUrlInput.value = ngomApiUrl;
  autoSyncInput.checked = Boolean(autoSyncEnabled);
  intervalSelect.value = String(syncIntervalHours || 6);
}

form.addEventListener('submit', async (event) => {
  event.preventDefault();
  statusMsg.className = 'status';
  statusMsg.textContent = '';

  let apiUrl;
  let originPattern;
  try {
    apiUrl = normalizeApiUrl(apiUrlInput.value);
    originPattern = getOriginPattern(apiUrl);
  } catch (err) {
    statusMsg.className = 'status err';
    statusMsg.textContent = err instanceof Error ? err.message : 'URL invalide';
    return;
  }

  // Request optional host permission as first await to preserve user gesture
  const granted = await chrome.permissions.request({ origins: [originPattern] });
  if (!granted) {
    statusMsg.className = 'status err';
    statusMsg.textContent = "Permission refusée pour contacter l'URL de l'API Ngom.";
    return;
  }

  saveBtn.disabled = true;
  saveBtn.textContent = 'Test en cours...';
  try {
    const res = await fetch(`${apiUrl}/health`);
    if (!res.ok) {
      throw new Error(`L'API a répondu ${res.status}`);
    }

    await chrome.storage.local.set({
      ngomApiUrl: apiUrl,
      autoSyncEnabled: autoSyncInput.checked,
      syncIntervalHours: Number(intervalSelect.value || 6),
    });

    await chrome.runtime.sendMessage({ type: 'UPDATE_ALARM' });

    statusMsg.className = 'status ok';
    statusMsg.textContent = 'Connexion réussie et paramètres enregistrés !';
  } catch (err) {
    statusMsg.className = 'status err';
    statusMsg.textContent =
      err instanceof Error ? `Échec du test /health : ${err.message}` : 'Échec de connexion';
  } finally {
    saveBtn.disabled = false;
    saveBtn.textContent = 'Enregistrer et tester la connexion';
  }
});

loadOptions();
