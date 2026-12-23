# The installer's window, for dmgbuild (run by scripts/make-dmg.sh).
# The arrow and text are in background.tiff: scripts/make-dmg-background.swift.
app = defines["app"]  # noqa: F821 (dmgbuild provides it)

format = "UDZO"
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
background = "dmg/background.tiff"
window_rect = ((200, 200), (640, 530))
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
icon_size = 112
text_size = 13
icon_locations = {"Drawer.app": (170, 160), "Applications": (470, 160)}
