# Ngom — Extension Chrome (YouTube Cookies Sync)

Cette extension Manifest V3 exporte vos cookies `youtube.com` / `google.com` au format Netscape et les envoie directement vers l'endpoint `POST /api/cookies` de votre instance **Ngom**.

## Installation (Mode développeur)

1. Ouvrez `chrome://extensions` dans Google Chrome (ou Brave / Edge).
2. Activez le **Mode développeur** (en haut à droite).
3. Cliquez sur **Charger l'extension non empaquetée** et sélectionnez le dossier `extension/` de ce dépôt.
4. Ouvrez les **Options** de l'extension, saisissez l'URL de votre API Ngom (ex. `https://api.ngom.example.com` ou `http://localhost:8080`), cliquez sur **Enregistrer et tester la connexion**, puis utilisez **Synchroniser maintenant** (ou activez la synchronisation automatique).
