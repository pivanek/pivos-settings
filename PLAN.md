# Plan

Polishing ("First") goes on alongside; new pages were started on request (December 2026).

## First: polish what is there

- **Optimisation**: less memory and less work, faster start.
- **Smoother**: make the app feel smoother to use.

Polished so far (December 2026): Tab leaves the sidebar instead of switching pages, the
focus stays put after "Check for updates", tools/measure-ram.sh. Known: GTK warns
"Trying to measure …" for sidebar rows while searching (harmless, cause not found).

To fix in **pivos-displayd**:

- It ends with "Broken pipe" and exit code 1 at every logout: the compositor going away is
  the normal end, it should exit quietly with 0.
- Applying the layout after a monitor comes back is not tested yet on a real monitor
  (a headless labwc cannot plug one in).
- Release pivos-settings 0.1.3 (with pivos-displayd) before PivOS lists `pivos-displayd`
  in `packages/pivos.txt`, otherwise installing from the published [pivos] fails.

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
- **Optional PivOS apps** on PivOS Apps > Optional components, like Passwords: install
  pivos-overview (window overview) and pivos-shot (screenshots) there instead of with
  the system, each with a setting for its key binding (labwc rc.xml). Later each of
  these extensions gets a few small settings of its own where needed.
- **Window overview** (pivos-overview, its own repository): draw with the CPU (default:
  no animation, about 30 MB while open) or the GPU (animated, about 140 MB on NVIDIA while
  open), and its key binding. Until then the overview reads `PIVOS_OVERVIEW_GPU=1`; the
  setting needs a config file it reads instead.

System:

- **User**: password, name, automatic login.
- **Firewall**: on or off, allowed ports.
- **Graphics and games**: NVIDIA driver, multilib and the gaming packages.
- **Snapshots**: a system snapshot before updates and a way back. The `@snapshots` subvolume
  exists, nothing uses it yet.
- **Storage** (wanted soon, the disk keeps filling up): free space per disk/subvolume,
  then two parts:
  - **What takes the space**: the biggest folders, largest first, click to go deeper
    (like `du -x` sorted). Home without root, the system with pkexec. Scan in a background
    thread with a progress indicator, the window stays responsive; nothing kept in memory
    after leaving the page. Open a folder in the file manager / terminal.
  - **Caches, each on its own row** with its size and its own "Clean" button (never one
    "clean all"), a confirmation that says what goes and whether it comes back:
    - pacman package cache (`paccache -rk1`, keep the installed version; or all of it),
      root, lives in the `@pkg` subvolume
    - AUR helper build cache (`~/.cache/paru`, `~/.cache/yay`)
    - journal (`journalctl --vacuum-size=…`) and coredumps (`/var/lib/systemd/coredump`)
    - Trash (`~/.local/share/Trash`) and thumbnails (`~/.cache/thumbnails`)
    - browser caches (Firefox, Chromium), only while the browser is closed
    - Steam shader cache, only for games that are not installed any more
    - developer caches: cargo registry, Rust `target/` folders in projects (listed, picked
      one by one), npm, pip, Go
    - Docker (`docker system prune`: images and stopped containers), only with the dev layer
    - orphaned packages (`pacman -Qdtq`) shown as a list, removed only after confirmation
    - the rest of `~/.cache` as one row, with its largest subfolders listed
    Sizes on btrfs with compression: show what is really freed (`compsize` or `du` on disk),
    not the apparent size. Rows for things that are not installed stay hidden.
  - Connected disks: list, mount/unmount (later).

## Later

- **Panel (waybar)**: which items it shows and where.
- **Explanations** (long term): next to settings like CPU or GPU drawing, a short plain
  explanation of what they really do and cost (memory, smoothness, battery), with the
  measured numbers, so the choice is an informed one.
- **pivos-tune** (optional package): measures what settings cost on this hardware and
  proposes a profile for minimum RAM/CPU/GPU. Design in `pivos-tune/PLAN.md`; it would
  also supply the numbers for Explanations.
