# pivos-tune: plan (design only, nothing written yet)

An optional package next to `pivos-settings`, like `pivos-displayd`. The user says what
matters to them (RAM, CPU, GPU, power), an algorithm tries settings on their hardware for
up to an hour, proposes a tuned profile and shows what each setting costs.

Status (December 2026): idea and design. No code, nothing measured. The whole idea stands
or falls on step 1 of the MVP: whether measurements are stable enough to tell apart
settings that cost a few MB.

## 1. Package and integration

- Split package `pivos-tune` built from this repository, binary `src/bin/pivos-tune.rs`.
  Like pivos-displayd: **no GTK**, reuses backends (`labwc.rs`, `autostart.rs`, ...) via
  `#[path]`. pivos-settings lists it only in `optdepends`.
- CLI and measuring engine: `pivos-tune run --goal ram --budget 60m`,
  `pivos-tune show`, `pivos-tune apply`, `pivos-tune restore`.
- When installed, Settings shows a **Performance** page (`available` hides it otherwise)
  and small cost labels next to settings on other pages ("~18 MB, 0.3 % CPU").
- System-wide settings (zram, sysctl, services, governor) follow the existing rule: root
  only through `ui::open_terminal` and sudo, a fixed script per setting, nothing generic.

## 2. Catalogue of settings (the core)

A declarative file (TOML) in `pivos-tune/`, one entry per setting:

- `id`, area (labwc, waybar, autostart, pipewire, kernel, ...), possible values;
- **how to apply and revert it**: through the same code Settings uses to write it, never
  a separate writer, so configurations do not drift apart;
- what has to restart, which processes it touches;
- **what the user loses**, as text ("no thumbnails in Alt+Tab"): it is for the decision,
  not a number;
- risk level: user setting or root.

Candidates: thumbnails in pivos-overview, wallpaper vs. solid colour, waybar modules and
their refresh intervals, pivos-displayd on/off, autostart entries, foot server mode
(shared memory between terminals, a good interaction example), PipeWire quantum, zram
size and algorithm, `vm.swappiness`, CPU governor, services (bluetooth, cups), journald
size limit.

## 3. The user's goal = a cost function

- Presets: **Minimum RAM**, **Gaming** (least background CPU/GPU, RAM second),
  **Balanced**, **Power saving**.
- Advanced: weights for RAM/CPU/GPU/power and **locks** ("do not touch this", e.g. keep
  Alt+Tab thumbnails).
- The algorithm minimises `sum(weight * metric)` while respecting the locks.

## 4. Measuring

- **Repeatable workload scenarios**: idle desktop (60 s), opening and closing windows,
  Alt+Tab, video playback, GPU load (e.g. `vkcube`) for the gaming preset.
- **Metrics**: system-wide `MemAvailable` (catches interactions and shared memory), sum of
  PSS of PivOS processes, CPU time from `/proc/stat` and per process, GPU busy
  (`nvidia-smi`, amdgpu `gpu_busy_percent`), energy via RAPL on Intel/AMD.
- **Noise**: every measurement repeated, median taken. The engine first measures the
  spread of the baseline; anything below it is reported as "below noise", not as zero.
- **Where**: RAM and CPU in a separate headless labwc (`WLR_BACKENDS=headless`, as
  `tools/measure-ram.sh` does), so the user is not disturbed. GPU settings need the real
  session: a "measuring, leave the PC alone" full-screen layer with progress and Cancel.

## 5. Algorithm (phases, driven by the time budget)

1. **Screening**: from the baseline, change one setting at a time, measure the main effect
   of each. Settings with no measurable effect drop out (estimate: 20–30 settings in,
   5–10 left).
2. **Interactions**: for the remaining ones, a fractional factorial design
   (Plackett–Burman or 2^(k-p)) instead of all combinations; it finds the main two-way
   interactions in a fraction of the time.
3. **Optimisation**: from the model (main effects + significant interactions) compute the
   candidate optimum within the locks, **measure it for real**, then refine locally
   (flip single settings, keep only what measurement confirms).
4. **Final check**: baseline vs. optimum, alternating several times (A/B/A/B), so drift of
   the system does not skew the result.

A scheduler keeps track of the remaining budget and lowers repetitions or value levels to
fit: 15 minutes gives a rough result, an hour a more precise one. Bayesian optimisation
is possible, but for a few dozen mostly on/off settings this is simpler, transparent and
can be explained to the user.

## 6. Result and applying it

- The proposal is a **list of changes**: what changes, measured saving ± uncertainty,
  what the user loses. Each change can be ticked off.
- Before applying, a **snapshot** of the touched configurations (`~/.config/pivos/tune/`);
  Settings offers "Restore previous".
- After applying, a **safety timer** as for display changes: reverts unless confirmed
  within 20 s. Settings that need a new session arm it after the next login.

## 7. Showing the impact

- Performance page: table or bars "setting → RAM / CPU / GPU" with measurement date and
  uncertainty; unmeasurable ones marked "below noise".
- Labels next to settings on other pages from the last saved results.
- **Fingerprint** (hardware, GPU driver, package versions, kernel): when it changes,
  results are marked stale and a new run is offered.

## 8. Limits to state up front

- Scenarios are synthetic: the effect in a particular game can differ.
- A VM gives different numbers than real hardware, especially for the GPU; the NVIDIA
  proprietary driver and nouveau behave very differently.
- The honest claim is "measured Y in scenario X on this computer", never "the optimal
  settings".

## 9. Order of work (MVP)

1. Catalogue with 5–6 user settings (no root) + screening engine, RAM and CPU only, in
   headless labwc. **Check that the numbers are stable.**
2. Goals, locks, factorial phase, final check, CLI output.
3. Performance page in Settings, snapshot/restore, safety timer.
4. Root settings (zram, sysctl, services, governor), GPU scenarios, labels on pages.
