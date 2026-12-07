<img src="logo.svg" width="96" alt="Occam logo: a green safety razor blade">

# Occam

A small, open-source game booster for Windows, written in Rust. Named after Occam's razor: the simplest fix wins.

It frees up your PC while you play and puts everything back when you stop.

## Features

- **Game library**: finds your installed Steam games (with cover art). You can also add any `.exe` yourself. Click a game to boost and play it. Right-click a game to hide it.
- **Boost**, each step can be switched on or off:
  - Switch to the *High performance* power plan, and put your old plan back afterwards.
  - Close background apps from your list. They get a normal close request, so they can save first.
  - Clear RAM: empties working sets and the standby cache. While boosted, it purges the standby cache again whenever free memory gets low. Needs admin.
  - Keep the PC from sleeping.
- **Auto-boost**: boosts when a game from your library starts, even if you start it from Steam. Restores when the game closes.
- **Diagnostics**: live CPU, memory and disk usage, plus health checks. Shows which programs use the most RAM and which write the most to disk, and lets you stop a program that writes heavily (you confirm first). Copy everything as a text report.
- **Settings**: start with Windows, rescan the library, unhide games.

## Requirements

- Windows 10 or 11
- [Rust](https://rustup.rs) (to build it)
- Administrator rights for *Clear RAM* and for stopping some processes. Use **Restart as admin** in the app.

## Build and run

```powershell
cargo build --release
.\target\release\occam.exe
```

Run the tests:

```powershell
cargo test
# Clear RAM test, from an administrator terminal:
cargo test -- --ignored --nocapture
```

## Where it keeps its data

Everything is stored as plain text files next to `occam.exe`:

| File | What it holds |
|------|---------------|
| `settings.txt` | Which boost options are on |
| `kill_list.txt` | Apps to close when boosting, one exe name per line |
| `games.txt` | Games you added yourself, one `.exe` path per line |
| `hidden.txt` | Games you hid from the library |
| `previous_scheme.txt` | Your power plan before boosting (deleted after restore) |

*Start with Windows* adds an `Occam` entry to `HKCU\...\CurrentVersion\Run`.

## Good to know

- Cleared RAM fills back up as your other apps keep running. That's normal: clearing gives a game room to load, it doesn't make the room permanent.
- Stopping a program from Diagnostics force-closes it, so anything unsaved in it is lost. Windows core processes can't be stopped from the app. NVIDIA background services restart on their own.
- Only Steam is detected automatically. For other launchers, add the game's `.exe` yourself.
- Early project, tested on one PC.

## License

[GPL-3.0](LICENSE)
