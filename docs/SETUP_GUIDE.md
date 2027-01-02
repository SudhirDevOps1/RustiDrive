# RustiDrive setup guide (with screenshots)

Five steps take you from a fresh install to files in your own Telegram channel. Every screenshot
below is the real RustiDrive window, rendered with sample data.

| Step | What you do | Time |
|---|---|---|
| [1. Install](#1-install) | Run the setup program | 1 minute |
| [2. Get Telegram API credentials](#2-get-telegram-api-credentials) | Create an application at my.telegram.org (once) | 2 minutes |
| [3. Save the credentials in RustiDrive](#3-save-the-credentials-in-rustidrive) | Settings, Storage | 1 minute |
| [4. Sign in to Telegram](#4-sign-in-to-telegram) | Settings, Telegram account | 1 minute |
| [5. Mount the drive (optional)](#5-mount-the-drive-optional) | Install WinFsp, click Mount | 3 minutes |

Before you start: RustiDrive has no servers and no account of its own. You need a Telegram
account and about five minutes.

## 1. Install

Download `RustiDrive-Setup-x.y.z-x64.exe` from the [Releases page](https://github.com/SudhirDevOps1/RustiDrive/releases)
and run it. The installer works per user, so there is no administrator prompt.

- On the *Select Additional Tasks* page, tick **Create a desktop shortcut** and
  **Start automatically when Windows starts** if you want them (both are off by default).
- If WinFsp is not installed, the last page offers to open its download page. You can skip this
  now and come back in step 5.

Windows may show *Windows protected your PC* because the installer is not code-signed yet.
Choose **More info**, then **Run anyway**.

The first start looks like this. The top bar shows **Local storage** and **Drive not mounted**;
both change once you complete the steps below.

![Fresh start](screenshots/setup/fresh-home.png)

Until you sign in, files you upload stay on this computer in local-only mode.

## 2. Get Telegram API credentials

RustiDrive talks to Telegram directly, so it needs your personal application ID. You do this
once per Telegram account.

1. Open <https://my.telegram.org> in a browser and sign in with your phone number.
2. Click **API development tools**.
3. Fill in an *App title* and *Short name* (anything, for example "RustiDrive"), then click
   **Create application**.
4. Note the **App api_id** (a number) and **App api_hash** (32 hexadecimal characters).

Keep these two values private: they grant API access as your application.

## 3. Save the credentials in RustiDrive

Open **Settings, Storage** in RustiDrive.

![Storage settings](screenshots/setup/setup-1-storage.png)

1. Enter the **api_id** and **api_hash** from step 2.
2. Click **Validate and save**. RustiDrive checks the pair with Telegram before saving it.
3. Leave **Channel title** as it is, or choose the name of the private channel the app creates
   for you.
4. **Part size** controls how large files are split. Keep 1900 MiB unless you know your
   account allows more.

The api_hash is stored only on this computer. After saving, the field stays empty and the
value is never shown again.

## 4. Sign in to Telegram

Open **Settings, Telegram account**.

![Telegram account settings](screenshots/setup/setup-2-account.png)

1. Enter your phone number in international format (for example `+91…`).
2. Click **Send code**. Telegram sends the login code to your Telegram apps, not by SMS.
3. Enter the code in RustiDrive. If your account has two-step verification, enter that
   password when asked.

Prefer scanning? Switch to the **QR link** tab, then open Telegram on your phone:
**Settings, Devices, Link Desktop Device**.

After signing in, the top bar changes from **Local storage** to **Telegram**, and the app
creates a private channel with the title you chose.

## 5. Mount the drive (optional)

The file manager works without this step. Install WinFsp only if you want a `T:` drive in
Windows Explorer.

1. Download and run the WinFsp installer from <https://winfsp.dev/rel/>. Its installer asks
   for administrator rights once.
2. In RustiDrive, open **Settings, Virtual drive**.

![Virtual drive settings](screenshots/setup/setup-3-drive.png)

3. Check that the status shows **WinFsp found**, pick a free drive letter and click
   **Mount now**.
4. Open the new drive in Explorer. Files you see there are the same ones the file manager shows.

Enable **Mount automatically** to get the drive every time RustiDrive starts.

## Optional: encrypt your files

A vault encrypts files on this computer before anything is uploaded. Telegram then stores
ciphertext only. Without a vault, files are stored as they are.

Open **Settings, Encryption** and click **Create a vault**.

![Encryption settings](screenshots/setup/setup-4-encryption.png)

- Choose a password you can remember. There is no reset: losing the password means losing
  access to every file in the vault.
- **Encrypted cache** keeps local copies encrypted as well. It needs a vault.
- **Lock on sleep** locks the vault after a period without activity. Choose **15 minutes** or
  shorter on a shared computer.

Lock and unlock the vault from the sidebar at any time.

## Everyday use

| I want to | Do this |
|---|---|
| Add files | Open **My Drive**, click **Upload**, or drag files into the window |
| Use the drive in other programs | Mount it (step 5) and open `T:\` |
| Keep a file available offline | Right-click the file, then **Pin offline** |
| Find a file | Press `Ctrl+K` and type; filters narrow by type, size or date |
| See progress | Open **Transfers**: pause, resume, retry or cancel each job |
| Stop the app fully | Tray icon, right-click, **Quit** (closing the window only hides it to the tray) |
| Check storage usage | **Storage Analytics** shows usage, cache and duplicates |

## What the status chips mean

| Chip | Meaning |
|---|---|
| **Local storage** | Not signed in to Telegram; files stay on this computer |
| **Telegram** | Connected to your private channel |
| **Drive not mounted** | The `T:\` drive is not active; file manager still works |
| **Mounted at T:\** | The drive is available in Explorer |
| **Changes pending** (Sync) | Local changes wait for the next sync round |
| **Up to date** (Sync) | Nothing left to sync |

## If something does not work

See [TROUBLESHOOTING.md](TROUBLESHOOTING.md) for error messages and fixes, or open
**Help & Diagnostics** in the app and export a diagnostics report (secrets are removed
automatically).
