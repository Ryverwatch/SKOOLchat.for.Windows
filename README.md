# Jynx for Windows

**Your school. Your conversations.**

Jynx is for chatting with your friends at school. This is the Windows app.

Website: https://jynx.figma.site

---

## Install

1. Open the **Releases** page of this repository (right side of the main page).
2. Download **Jynx-Setup.exe** and double-click it.
3. Wait a few seconds. It downloads Jynx, adds a **Desktop** and **Start Menu** shortcut, and opens it.

From then on, open Jynx with the shortcut. You only run the installer once.

**Seeing "Windows protected your PC"?** Click **More info**, then **Run anyway**.
Windows shows this for new apps it doesn't recognize yet.

**Needs:** Windows 10 or 11 with the Microsoft WebView2 Runtime. It's already included on
Windows 11 and up-to-date Windows 10. If it's missing, get it free from
https://developer.microsoft.com/microsoft-edge/webview2/

## Updates

When there's a new version, Jynx shows a **New Version Available** popup each time it opens.
Click **Download and install automatically** and Jynx updates itself in the same place, so your
shortcut and your settings (including staying signed in) stay exactly as they were.

---

## For developers

Every time you save a change to this repository, GitHub Actions builds two programs and
publishes them on the **latest** release:

| File | What it is |
| --- | --- |
| `Jynx-Setup.exe` | The installer people download (`src/setup.rs`) |
| `Jynx.exe` | The app itself, installed to `%LOCALAPPDATA%\Programs\Jynx` and used for updates (`src/main.rs`) |
| `version.txt` | The build number the app compares against to find updates |

Settings and login data are stored in `%LOCALAPPDATA%\Jynx`, separate from the program file.

**Your school. Your conversations.**
