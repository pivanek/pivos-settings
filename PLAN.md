# Plan

Nothing under "New settings" or "Later" starts before "First" is done.

## First: polish what is there

- **Optimisation**: less memory and less work, faster start.
- **Smoother**: make the app feel smoother to use.

## New settings

Everyday:

- **Updates**: the whole system (the app's own version is already on Packages): available updates, run them in a terminal, say when a restart is needed
  (new kernel). Builds on Packages.
- **Mouse and touchpad**: speed, acceleration (off for games), natural scrolling, tap to click.
- **Bluetooth**: pair and connect devices.
- **Date and time**: time zone, synchronisation.
- **Power and lock**: screen off, lock, sleep, battery, power profile. Likely needs new packages.

Desktop:

- **Keyboard shortcuts**: show and edit the labwc ones.
- **Startup apps**: what runs after login, on or off.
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
