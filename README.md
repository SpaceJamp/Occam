<img src="logo.svg" width="96" alt="Occam logo: a green safety razor blade">

# Occam

A small, open-source game booster for Windows, written in Rust. Named after Occam's razor: the simplest fix wins.

It frees up your PC while you play and puts everything back when you stop.

## Features

- **Game library**: finds your installed Steam games (with cover art), GOG games and Roblox. You can also add any `.exe` yourself. Click a game to boost and play it, with your normal rights rather than Occam's admin rights. Right-click a game to hide it.
- **Boost**, each step can be switched on or off:
  - Switch to the *High performance* power plan, and put your old plan back afterwards.
  - Close background apps from your list. They get a normal close request, so they can save first.
  - Clear RAM: empties working sets and the standby cache. While boosted, it purges the standby cache again whenever free memory gets low. Needs admin.
  - Keep the PC from sleeping.
  - Run the game at High priority.
  - Turn off the Sticky Keys shortcut (pressing Shift five times), so it can't pop up mid-game.
  - Pause Windows telemetry and error reporting (the DiagTrack, dmwappushservice and WerSvc services), started again on restore.
  - Stop Windows services from your list (off by default). Only services that were running get stopped, and they are started again on restore.
- **Hotkeys**: Ctrl+Alt+B boosts and Ctrl+Alt+R restores, even while a game has focus.
- **Tray**: closing the window hides Occam to the tray, where auto-boost keeps running. Right-click the tray icon to boost, restore or quit. You can make closing the window quit instead.
- **Startup**: start with Windows, in the tray or in a window, after a delay, and boosted right away if you like.
- **Recovers by itself**: if Occam crashes or the graphics driver resets, it restarts, undoes what was left and boosts again if needed.
- **Boost popup**: a small card fades in at the bottom left of the screen when a boost turns on or off, and says how long you were boosted.
- **Auto-boost**: boosts when a game from your library starts, even if you start it from Steam. Restores when the game closes.
- **Diagnostics**: live CPU, memory and disk usage, plus health checks. Shows which programs use the most RAM and which write the most to disk, and lets you stop a program that writes heavily (you confirm first). Copy everything as a text report.
- **Updates**: Occam looks for a new version on GitHub shortly after it starts and once a day, and shows what's new when there is one (never while boosted). You can also check in Settings. Nothing is installed until you say so. Occam only installs newer builds signed with the author's key, checked before anything is replaced. The build number is under the logo.
- **Commands**: `Occam.exe --boost`, `--restore` and `--quit` control the copy that's already running.

## Install

You need Windows 10 or 11 and administrator rights.

1. Download `Occam.exe` from the [latest release](https://github.com/SpaceJamp/Occam/releases/latest). The other files there are for the updater.
2. Make a folder `C:\Program Files\Occam` and move `Occam.exe` into it. Only admins can change files there, so no other program can swap Occam for something else.
3. Open it. Windows may say "Windows protected your PC", because Occam doesn't have a paid publisher certificate. If you downloaded it from the link above, choose *More info*, then *Run anyway*.
4. Say yes to the admin prompt. Windows asks each time you open Occam, but not when it starts with Windows (turn that on in Settings).

After that, Occam tells you when there's an update.

To uninstall, turn off *Start Occam with Windows* in Settings, quit Occam from its tray icon and delete the folder.

## Build it yourself

You need [Rust](https://rustup.rs) and Git.

```powershell
cargo build --release
.\target\release\Occam.exe
```

Run the tests:

```powershell
cargo test
# Clear RAM test, from an administrator terminal:
cargo test -- --ignored --nocapture
```

## Publish an update

Describe the changes in `whats-new.txt`: people see that text when Occam offers the update. Then `.\release.ps1` builds, signs and publishes a release. The first run creates the signing key, protected by a password you choose. That PC remembers the password, encrypted for your Windows account; delete `release-key.pem.password` to be asked again. Keep a backup of `%USERPROFILE%\.occam\release-key.pem`: without it, copies people already have can't update anymore. Anyone who gets the key and its password can put anything on their PCs.

## Where it keeps its data

Everything is stored as plain text files next to `Occam.exe`:

| File | What it holds |
|------|---------------|
| `settings.txt` | Your settings |
| `kill_list.txt` | Apps to close when boosting, one exe name per line |
| `games.txt` | Games you added yourself, one `.exe` path per line |
| `hidden.txt` | Games you hid from the library |
| `excluded.txt` | Programs that never count as a game, one exe or game name per line (Lossless Scaling by default) |
| `previous_scheme.txt` | Your power plan before boosting (deleted after restore) |
| `services.txt` | Services to stop when boosting, one service name per line |
| `stopped_services.txt` | Services Occam stopped, to start again on restore (deleted after restore) |
| `sticky_keys.txt` | Your Sticky Keys setting before boosting (deleted after restore) |
| `crash.txt` | What went wrong the last time Occam crashed |

*Start with Windows* creates an `Occam` task in Task Scheduler that starts it as admin when you sign in, without a UAC prompt.

## Good to know

- Cleared RAM fills back up as your other apps keep running. That's normal: clearing gives a game room to load, it doesn't make the room permanent.
- Stopping a program from Diagnostics force-closes it, so anything unsaved in it is lost. Windows core processes can't be stopped from the app. NVIDIA background services restart on their own.
- Keep Occam in a folder only admins can change, such as `C:\Program Files\Occam`, especially with *Start with Windows* on. Anything that can replace `Occam.exe` gets admin rights.
- Only Steam, GOG and Roblox are detected automatically. For other launchers, add the game's `.exe` yourself.
- Early project, tested on one PC.

## License

[GPL-3.0](LICENSE)
