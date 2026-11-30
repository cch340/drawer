#!/bin/bash
# Rebuilds the Cropmark plugin for Logi Options+ and installs it into Logi Plugin Service.
# Needs the .NET 10+ SDK and LogiPluginTool (dotnet tool install --global LogiPluginTool).
# Usage: integrations/CropmarkPlugin/install.sh
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$PATH:$HOME/.dotnet/tools"
export DOTNET_ROLL_FORWARD=Major  # LogiPluginTool targets .NET 10; let it run on a newer .NET

dotnet build -c Release

# The build also drops a development link that would load the plugin straight from bin/.
# Remove it so Logi uses the installed copy (which keeps working if this folder moves).
rm -f "$HOME/Library/Application Support/Logi/LogiPluginService/Plugins/CropmarkPlugin.link"

mkdir -p dist
logiplugintool pack ./bin/Release ./dist/Cropmark.lplug4
logiplugintool install ./dist/Cropmark.lplug4
