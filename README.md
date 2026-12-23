# Why148 Client

## Discord setup (once, about 2 minutes)
1. Open https://discord.com/developers/applications and press **New Application** ("Why148 Client").
2. In **OAuth2**, turn **Public Client** on.
3. In **OAuth2 > Redirects**, add exactly `http://127.0.0.1:53148/callback` and save.
4. Copy the **Application ID**. You never need the client secret; do not put it in the code.

## Get the EXE from GitHub
1. Make a new repository and upload everything in this folder, including `.github`.
2. Go to **Settings > Secrets and variables > Actions > Variables**, add `DISCORD_CLIENT_ID` with your Application ID.
3. Go to **Actions > Build EXE > Run workflow**.
4. When it turns green, open the run and download **Why148-Client** under Artifacts.

## How login works
- If the Discord app is running, the client asks it who is signed in and you confirm.
- Otherwise Discord's login page opens in your browser.
- The account is saved in `%APPDATA%\Why148Client\account.json`. No tokens or passwords are stored.

The app-detected ID is shown as unverified because it can be faked on the user's own PC.
If you add a server or paid features, require the web login and have the server check it with Discord.
