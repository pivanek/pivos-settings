# PivOS Settings

Nastavení distribuce [PivOS](https://github.com/pivanek/PivOS): jedna aplikace se
stránkami, Rust + GTK 4, pro labwc (Wayland). Priorita je nízká spotřeba RAM a stabilita.
Plány jsou v `PLAN.md`, popis pro uživatele v `README.md`.

## Příkazy

```
cargo build --release
cargo test --release
tools/build-repo.sh      # balíček + pacman repozitář v out/repo/ (jako běžný uživatel)
tools/install-user.sh    # instalace do ~/.local (--uninstall ji odebere)
tools/measure-ram.sh     # paměť po startu stránek v headless labwc (limit MAX_RSS, výchozí 65 MB)
tools/test-headless.sh   # každá stránka v headless labwc: PASS/FAIL/SKIP + screenshot v out/test-headless/

cargo watch -x 'run -- --page about'                   # po uložení přeloží a znovu otevře stránku
GTK_DEBUG=interactive cargo run -- --page about        # s GTK Inspectorem (widgety, CSS)
```

`cargo` je `/usr/bin/cargo` z balíčku rustup, `cargo watch` z balíčku `cargo-watch`.
Ladicí sestavení (`cargo run`) běží vedle nainstalované aplikace (`NON_UNIQUE`), release
jen vytáhne okno té, která už běží. `Cargo.lock` se commituje, balíček se staví s `--locked`.

## Struktura

- `src/main.rs`: příkazová řádka; bez parametrů otevře okno
- `src/ui/`: GUI kolem stránek a jejich společné prvky; stránky volají všechno jako `ui::jméno`
  (`mod.rs` vypisuje, co je ve kterém souboru): `window.rs` aplikace, okno a CSS, `sidebar.rs`
  lišta s vyhledáváním, `activity.rs` sloupec aktivity (`log`), `widgets.rs` stavebnice stránky
  (`page`, `page_content` = bez posuvníku, `group`, `row`, `dim`, `note`, `item_texts`, `dot`, `button`, `styled_button`,
  `icon_button`, `footer`, ...), `status.rs` stavový řádek
  `Status` (`info`, `error`, `done`, `result`, `run` = akce mimo GUI vlákno, `terminal`),
  `dialogs.rs` dialogy (`Dialog` = formulář s chybovým řádkem a tlačítky, `picker` a
  `search_dialog` = seznam s hledáním, `open_file`/`save_file`), `tasks.rs` (`bg`, `bg_button` = tlačítko je
  vypnuté, dokud práce běží, a vrátí se mu fokus, `watch`, `on_return` = okno je zase aktivní,
  `open_terminal`)
- `src/pages/`: stránky; `mod.rs` je jejich registr
- `src/*.rs`: backendy bez GUI (displays, theme, net, audio, locale, labwc, defapps, packages,
  pointer = myš v rc.xml, clock = timedatectl, autostart = XDG autostart, repo = aplikace z [pivos], secrets = hesla přes oo7 a D-Bus, ...)
- `src/command.rs`: spouštění programů, jejichž výstup se čte (`run`, `output`, `new`, `child`
  běží s `LC_ALL=C.UTF-8`, tedy anglicky), a `quote` pro sh. Nepoužívat pro terminál ani
  aplikace, které vidí uživatel.
- `src/files.rs`: cesty (`home`, `config_home` = `$XDG_CONFIG_HOME` nebo `~/.config`,
  `cache_home`), `current_desktops`, `desktop_files`, `write_atomic` (tmp + rename), `ini_set`
  (klíč v sekci .desktop/.ini souboru) a `size_text`. Každý zápis do konfigurace jde
  přes `write_atomic` a `config_home()`, takže test s vlastním `XDG_CONFIG_HOME` nesáhne na
  skutečný `~/.config`.
- `src/bin/pivos-displayd.rs`: samostatný balíček `pivos-displayd` (split PKGBUILD) – služba,
  která po připojení/odpojení monitoru znovu použije uložené rozložení. Bere `displays.rs`,
  `files.rs` a `xprimary.rs` přes `#[path]`, **bez GTK** (binárka linkuje jen libc, ~3 MB RSS). Nesmí
  záviset na ničem s GTK/glib. Spouští ji `/etc/xdg/autostart/org.pivos.Displayd.desktop`
  (`data/`), vypíná se ve Startup Apps; pivos-settings ji má jen v `optdepends`.
- `src/style.css`: vzhled; blok `@define-color pv_*` nahrazuje za běhu `theme.rs`
- `data/`: ikona a launcher, `packaging/PKGBUILD`, `.github/workflows/release.yml`

Nová stránka: modul v `src/pages/` s konstantou `PAGE` (id, title, section, icon, keywords
anglicky i česky, available, build; `available` skryje stránku volitelné součásti, když chybí) a řádek v `all()`. Stránky jedné sekce musí být vedle sebe, hlídá
to test. Pak přidat stránku do seznamu v `PivOS/tests/pivos-test` a do README.

Tvar stránky (všechny kromě malých `about` a `apps`): `struct Ui` s popsanými widgety a
stavem, které používají funkce mimo `build`, sdílený přes `Rc`. `build` jen staví a na konci
volá `connect`, který napojí signály stylem `let u = ui.clone(); x.connect_…(move |_| f(&u));`.
Delší obsluha je pojmenovaná funkce s popisem (`apply`, `save`, `refresh`, …). Reload,
Refresh a Apply mají zkratku (`with_mnemonic("_Reload")`, `styled_button("_Apply", …)`).

## Pravidla kódu

- Rozhraní, komentáře a hlášky anglicky; odpovědi v chatu česky.
- Nic neblokuje GUI: příkazy a čtení disku přes `ui::bg`.
- Vykreslování je `GSK_RENDERER=cairo` (GL/Vulkan berou několikanásobek).
- Paměť: stránka se vytvoří, až když se otevře (`build_shown_page`). Ikony jen jednoduché
  vektorové (některé „legacy“ ikony v Adwaita mají vložené velké obrázky, jedna stála
  29 MB) a vlastní obrázky v PNG (SVG spouští pomocný proces). Spotřebu měřit, neodhadovat:
  po každé změně kódu `cargo build --release && tools/measure-ram.sh` (nová stránka se
  přidá do argumentů). Prosinec 2026: 55–60 MB RSS, 34–37 MB PSS na každé stránce.
- Jen nativní GTK widgety. Vzhled „Dev Console“: záznam je v `DESIGN.md` a
  `.impeccable/` v repozitáři PivOS. Barvy jen přes tokeny `pv_*`, aby fungovaly palety.
- Uživatelovy soubory se nepřepisují: zapisuje se do `~/.config/pivos/`, labwc
  `environment.d` a do standardních souborů jen po jednotlivých položkách.
- Změna, která může rozbít obraz, se potvrzuje a sama se vrací.
- Root práva jen přes terminál se sudo (`Status::terminal`, ten ohlásí i výsledek). pacman nikdy s `--noconfirm`, názvy
  balíčků se před vložením do skriptu kontrolují (`packages::remove_script`).
- Hesla nikdy v argumentech příkazů (viz `net.rs`).

## Testování

- Backendy mají jednotkové testy. GUI ověřuje VM z repozitáře PivOS (klon vedle tohoto):
  `tests/pivos-test install` sestaví balíček odsud a nainstaluje ho instalátorem,
  `tests/pivos-test check` zkontroluje hotový disk, ale **novou verzi do něj nenahraje**.
- Před testem ověřit, že VM nepoužívá jiná session (`pgrep -af pivos-test`).
- Zkoušet zápisy s vlastním `XDG_CONFIG_HOME`, ne na uživatelově konfiguraci. Motiv na
  jeho ploše neaplikovat.

## Balíček a vydání

PivOS instaluje balíček `pivos-settings` (`packages/pivos.txt`) z repozitáře `[pivos]`:
`build.sh` zkopíruje do ISO místní `out/repo/`, instalátor z něj instaluje. Vydání: zvýšit
`version` v `Cargo.toml`, tag `vX.Y.Z`; GitHub Actions ověří, že sedí, a nahraje balíček.
Balíčky zatím nejsou podepsané.

## Pravidla pro asistenta

- Odpovídej česky, stručně a prakticky. Jasně říkej, co je ověřené a co ne.
- Commit a push jen na výslovnou žádost.
