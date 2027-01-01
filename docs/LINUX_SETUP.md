# Linux setup

## Requirements

- A 64-bit distribution from the last few years (Ubuntu 22.04/24.04, Debian 12,
  Fedora, Arch).
- `fuse3` and `fusermount3` for the virtual drive.
- A Telegram account and your own `api_id` / `api_hash`
  ([TELEGRAM_SETUP.md](TELEGRAM_SETUP.md)).

## Install

### AppImage

1. Download `RustiDrive_x.y.z_amd64.AppImage` from Releases.
2. `chmod +x RustiDrive*.AppImage` and run it. On some distributions you also
   need `libfuse2` for AppImage itself, which is separate from the `fuse3`
   RustiDrive mounts with.
3. Set `RUSTIDRIVE_API_HASH` in the environment before launching.

### deb

```sh
sudo apt install ./RustiDrive_x.y.z_amd64.deb
```

The package installs the binary and a desktop entry. It does not configure
autostart; use the in-app toggle.

## fuse3

The drive is mounted with `fuser::spawn_mount`, which calls `fusermount3`.
Install the package your distribution names `fuse3` (Debian/Ubuntu:
`fuse3 libfuse3-3`; Fedora: `fuse3`; Arch: `fuse3`).

### `user_allow_other`

By default a FUSE mount is visible only to the user who mounted it. Flatpak or
snap applications, and any process running as another user, will see an empty
or inaccessible mount point. To let other users access it:

1. Make sure `/etc/fuse.conf` exists (it is created by the fuse package).
2. Add or uncomment the line `user_allow_other`.

RustiDrive must be restarted to pick up the change. Do not add this if you do
not need it; it widens who can read the mounted drive.

## Mount point

- Default: `~/RustiDrive`. The directory is created if it does not exist.
- Change it in **Settings, Mount point**. The path must be an empty directory
  you own.
- The mount is reported as mounted only after the kernel confirms it. Unmount
  with **Unmount** in the app, or `fusermount3 -u ~/RustiDrive` if the app is
  not running.
- Auto-mount on start is on by default.

## Autostart

The in-app toggle writes `~/.config/autostart/rustidrive.desktop` with
`--minimized`. Desktop environments that honour the XDG autostart specification
(GNOME, KDE Plasma, XFCE, Cinnamon, MATE) start RustiDrive at sign-in. Wayland
and X11 sessions are both supported by the Tauri shell (WebKitGTK).

The `RUSTIDRIVE_API_HASH` variable must be visible to the autostarted process.
Set it in `~/.profile` or your environment, or edit the `.desktop` file to
launch a small script that exports it first.

## Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| Mount fails: `/dev/fuse: Permission denied` | Your user is not in the `fuse` group (older distributions) | `sudo usermod -aG fuse $USER`, then sign out and back in. On current distributions `fusermount3` is setuid and no group is needed |
| `fusermount3: not found` | fuse3 not installed, or only fuse2 is present | Install `fuse3` |
| Mount fails with "user_allow_other" in the error | Another user or a sandboxed app tried to use the mount | See above; or do not run the accessing app in a sandbox |
| AppImage does not start | AppImage runtime needs `libfuse2` | `sudo apt install libfuse2`, or use the `.deb` |
| Window does not render | WebKitGTK 4.1 missing | Install `libwebkit2gtk-4.1-0` (Debian/Ubuntu) or the equivalent |
| Tray icon missing | No notification area, or the extension is disabled | Enable the tray extension in GNOME or use `close_to_tray = off` |
| Drive disappears after resume from suspend | Mount was lost during suspend | Remount from **Drive**; the app reports the mount state |

## Uninstall

Remove the package (`sudo apt remove rustidrive`) or delete the AppImage.
User data stays in `~/.config/rustidrive`, `~/.local/share/rustidrive` and
`~/.cache/rustidrive`; delete those directories to remove it all, and remove
`~/.config/autostart/rustidrive.desktop` if autostart was enabled.
