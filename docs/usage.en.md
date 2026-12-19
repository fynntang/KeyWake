# Start using KeyWake

[简体中文](usage.md) · **English** · [Build your first plugin](first-plugin.en.md)

## Get the right download

Open [Releases](https://github.com/fynntang/KeyWake/releases) and find the newest release with a **Setup** and **Portable** table. Skip plugin-only releases.

| Computer | Choose | How to check |
| --- | --- | --- |
| Windows | x64 for Intel or AMD, ARM64 for Arm | Settings → System → About → System type |
| Mac | Apple silicon or Intel | Apple menu → About This Mac → Chip or Processor |

Choose one download. Run **Setup** and open KeyWake from Start or Applications. For **Portable**, extract the entire ZIP, then open `KeyWake.exe` or `KeyWake.app`. This alpha has no Windows code-signing certificate or Apple Developer ID signature or notarization. Follow your system's security prompts.

## Try a search

1. Start KeyWake. Press **Ctrl + Alt + K** on Windows or **Control + Option + K** on Mac.
2. Type `downloads` and press Enter. Your Downloads folder should open.
3. Bring KeyWake back and type part of a file name. Use the arrow keys to select a result. Press Space to preview a text file or image, then Esc to return. Control + Enter reveals the file in its folder on both platforms.

Try an app name, a full local path or an HTTP or HTTPS link. Check the domain before opening a link. Executables and scripts found as files are only revealed in their folders.

## Open a terminal

Type `>` and press Enter to open Command Prompt on Windows or Terminal on macOS. To run a command, try `> echo KeyWake`. Check the full line before pressing Enter or clicking the result. Avoid untrusted commands. KeyWake blocks multiline commands, control characters and commands too wide to review. macOS may ask for permission to control Terminal.

## Hide or quit

Esc clears a query. With the input empty, Esc hides search on Windows or minimizes it on Mac. To quit, save any work, search for `settings`, then choose **Quit KeyWake** at the bottom left. On Windows you can also quit from the tray.

## Install a tool

KeyWake starts with no plugins. Search for `marketplace`, open **Plugin marketplace** and choose the calculation scratchpad. Check the author and confirm the install. Search for `scratchpad`, open it and type `128 * 3`. You should see **384**.

Both platforms also offer a to-do list, Markdown notes and structured data tools. In Math Scratchpad, try `2**3` for powers or `LEN("0012")` to count characters.

Screenshot, clipboard history and translation are Windows-only. Open Screenshot and grant access, then select a rectangle, draw freehand or close a polygon. Copy the result or pin it on screen. For scrolling captures, select a rectangle and scroll down slowly. Esc cancels. Images are not saved automatically.

Translation opens an external site and requires WebView2. Avoid entering private information on the site.

Use the outward arrow to detach a tool (Ctrl + D on Windows or ⌘D on Mac). Closing a plugin usually hides it until you open it again. Quitting KeyWake ends the session, including detached windows. Save structured data before quitting.

## If something goes wrong

- **Shortcut taken?** Try adding Shift, then change the shortcut under Settings → General.
- **Missing result?** F5 rescans apps and plugins. For files, check the search folders in General. Search matches names, not file contents.
- **Missing plugin?** Only compatible packages appear. Refresh the marketplace to fetch the official catalog for this session. Refresh again after restarting to see newer entries. It won't replace an installed plugin.
- **Need help?** [Report a launcher issue](https://github.com/fynntang/KeyWake/issues) or open the plugin's details to contact its developer. Remove any private information first.

## Privacy

Native plugins run with your account's privileges. Install only trusted software. Review permissions in Settings → Installed plugins.

On Windows, matching newly copied text when you summon KeyWake is separate from clipboard history. Turn off matching in General and pause history before copying secrets. Closing the panel does not pause recording. Recording requires permission and Windows verification. The encrypted history expires after seven days by default, including favorites. The app asks for verification again to show it. Other programs running as your Windows account may still be able to decrypt local data.

## Upgrades and data

Quit and back up your files first. **Uninstalling a plugin deletes its managed data**, including drafts and history. To upgrade, run the new installer or replace the Mac app. Mac data lives under `~/Library/Application Support/KeyWake`. For Windows Portable, replace the executable, market folder, license and instructions together. Keep `plugins`, `data`, `keywake-config.json` and any custom data folders.

If an old plugin no longer matches the catalog, move its program folder outside `plugins` after backing up, then install the matching version. [Detailed settings and migration notes (Chinese)](settings.md).
