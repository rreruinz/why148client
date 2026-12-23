# Why148 Client

## 1. Update the website (do this first)
Copy both files into your website repository, then let Vercel redeploy:
- `website/api/app.js` -> `api/app.js`
- `website/api/auth.js` -> `api/auth.js`

## 2. Build the app
Push this folder to GitHub. The EXE appears on the **Releases** page.

## How login works
1. The app detects the Discord account on your PC and shows a small startup panel.
2. The first time, your browser opens. Press **Approve** once. After that it is automatic for 7 days.
3. Only the owner and people verified with `/usable` get in. Removing someone locks the app within a few minutes.

The login is kept in `%APPDATA%\Why148Client\session` for 7 days. The EXE holds no secrets.
Anyone can modify a program on their own PC, so keep anything private on the website, not inside the app.

- The app logo and EXE icon are in `assets/`. Replace those files to change them.
- Updated `website/api/app.js` also sends your name and profile picture to the app: redeploy it.
