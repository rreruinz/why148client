# Why148 Client

## 1. Update the website (do this first)
Copy into your website repository, then let Vercel redeploy:
- `website/api/app.js` -> `api/app.js` (new)
- `website/api/auth.js` -> `api/auth.js` (replaces yours, 3 lines added)

## 2. Build the app
Push this folder to GitHub. The EXE appears on the **Releases** page.

## How login works
1. Press **Login with Discord**. The app gets a one-time code from the website.
2. Your browser opens. Log in if needed and press **Approve** (or run `/connect` with the code in Discord).
3. Only the owner and people verified with `/usable` get in. Removing someone locks the app within a few minutes.

The login is kept in `%APPDATA%\Why148Client\session` for 7 days. The EXE holds no secrets.
Anyone can modify a program on their own PC, so keep anything private on the website, not inside the app.

- The app logo and EXE icon are in `assets/`. Replace those files to change them.
- Updated `website/api/app.js` also sends your name and profile picture to the app: redeploy it.
