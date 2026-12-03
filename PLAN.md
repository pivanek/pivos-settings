# Plan

Polishing ("First") goes on alongside; new pages were started on request (December 2026).

## First: polish what is there

- **Optimisation**: less memory and less work, faster start.
- **Smoother**: make the app feel smoother to use.

Polished so far (December 2026): Tab leaves the sidebar instead of switching pages, the
focus stays put after "Check for updates", tools/measure-ram.sh. Known: GTK warns
"Trying to measure …" for sidebar rows while searching (harmless, cause not found).

## New settings

Done: Mouse & Touchpad, Date & Time, Startup Apps, PivOS Apps (December 2026).

Everyday:

- **Updates**: the whole system (the app's own version is already on Packages): available updates, run them in a terminal, say when a restart is needed
  (new kernel). Builds on Packages.
- **Bluetooth**: pair and connect devices.
- **Power and lock**: screen off, lock, sleep, battery, power profile. Likely needs new packages.

Desktop:

- **Keyboard shortcuts**: show and edit the labwc ones.
- **Night light**: warmer colours in the evening. Needs a small program.
- **Wallpaper, font and cursor**: in Appearance.

System:

- **User**: password, name, automatic login.
- **Firewall**: on or off, allowed ports.
- **Graphics and games**: NVIDIA driver, multilib and the gaming packages.
- **Snapshots**: a system snapshot before updates and a way back. The `@snapshots` subvolume
  exists, nothing uses it yet.
- **Storage**: analysis of what takes up the most space, connected disks.

## Later

- **Panel (waybar)**: which items it shows and where.
