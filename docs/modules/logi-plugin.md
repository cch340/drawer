# Logi Options+ plugin

**Folder:** `integrations/CropmarkPlugin/` (C#, Logi Actions SDK)

Adds six Cropmark actions to Logi Options+: Capture Area, Capture Full Screen, Copy Text from Area, Scrolling Capture, Capture Full Page and Capture Last Area. Each opens a link with `/usr/bin/open`, so the plugin works on the Mac only (`pluginFolderWin` is left out of `LoupedeckPackage.yaml`).

**Where they can be used.** Plugin actions run only on Logitech's "action-executing" surfaces: the **Actions Ring** (available with any MX device), the MX Creative Console, and Loupedeck consoles. Options+ doesn't offer them for direct mouse-button assignment, so a button can open the Actions Ring but can't run a Cropmark action on its own. For a single-press button, assign a **keystroke** (a Cropmark shortcut such as ⌃⇧2) instead; that needs no plugin.

## How it works

The plugin doesn't capture anything itself. Each action runs `/usr/bin/open cropmark://<action>`, and the Cropmark app does the capture exactly as if its shortcut had been pressed (see `cropmark://` links in [App shell](app-shell.md)). So Cropmark must be installed and have been opened once, which registers the link scheme.

| File | What's in it |
|---|---|
| `src/Actions/CropmarkCommands.cs` | `CropmarkCommand`, a `PluginDynamicCommand` that opens a link, and one subclass per action |
| `src/CropmarkPlugin.cs` | A universal plugin (`HasNoApplication`, `UsesApplicationApiOnly`) |
| `src/package/metadata/LoupedeckPackage.yaml` | Name, description, version (keep it in step with the app's version), icon |
| `src/package/metadata/Icon256x256.png` | The app icon at 256 px |
| `src/CropmarkPlugin.csproj` | Targets `net10.0` and references `PluginApi.dll` inside the installed Logi Plugin Service |
| `install.sh` | Builds and installs the plugin |

The project skeleton came from `logiplugintool generate Cropmark`.

## Requirements

- **The .NET 10 or later SDK.** The installed Logi Plugin Service (6.4.x) ships a `PluginApi.dll` built against .NET 10, and the C# compiler refuses an older target (`CS1705`).
- **LogiPluginTool:** `dotnet tool install --global LogiPluginTool`. Version 6.4 targets .NET 10. With only .NET 11 installed, run it with `DOTNET_ROLL_FORWARD=Major`; both scripts set this. LogiPluginTool 6.1.x can pack plugins but can't install into a 6.4 service ("Plugin installation cannot start").

## Build and install

```sh
integrations/CropmarkPlugin/install.sh
```

1. `dotnet build -c Release`. The project's post-build step also writes a development link, `~/Library/Application Support/Logi/LogiPluginService/Plugins/CropmarkPlugin.link`, pointing at `bin/Release`, and asks the service to reload the plugin (`open loupedeck:plugin/Cropmark/reload`).
2. The script **removes that link**, because a link is loaded before an installed copy and would tie the plugin to this folder.
3. `logiplugintool pack` makes `dist/Cropmark.lplug4`, then `logiplugintool install` installs it into `…/LogiPluginService/Plugins/Cropmark/`.

For quick development, a plain `dotnet build` is enough: the link plus the reload make the change live straight away. Remember to remove the link afterwards.

`macos/scripts/release.sh` packs the same plugin as `dist/Cropmark-Logi-Plugin-<version>.lplug4` for the GitHub release.

## Checking it loaded

```sh
cat ~/Library/Application\ Support/Logi/LogiPluginService/Logs/plugin_logs/Cropmark.log
```

You should see six "Dynamic action added" lines, "6 dynamic actions loaded", and the folder it loaded from. In Options+, the actions are under the **Cropmark** plugin when editing the Actions Ring. If they're missing, use Options+ settings → Restart Logi Plugin Service.

## Adding an action

1. Add the command in the app first (see "Adding a command" in [App shell](app-shell.md)), so a `cropmark://` link exists.
2. Add a `CropmarkCommand` subclass with a display name, a description and that link.
3. Run `install.sh`, then check the log for the new action.
