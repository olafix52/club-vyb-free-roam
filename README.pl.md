# Club VYB (Free Roam)

*[English version](README.md)*

Otwiera klub VYB z misji *Headliners* w swobodnej rozgrywce GTA VI: z tłumem, pokazem świateł i setami DJ-a Steviego J.

![Pełny parkiet klubu VYB w czerwonym świetle, świecą filary i schody](docs/club-red.jpg)

- **Światła:** ekrany LED, schody, filary, sufit, lampy i dym zmieniają kolor razem, tak jak w misji
- **Tłum:** goście na miejscach z misji, DJ za konsolą, działający bar
- **Muzyka:** około 40 minut DJ-a Steviego J, słyszalne od strony konsoli (wycinane z Twoich plików gry)
- **Mapa:** ikona klubu z oryginalną nazwą i opisem z gry
- **Zasady:** w środku nie da się biegać, skakać ani wyciągać broni

![Ta sama sala chwilę później, na niebiesko](docs/club-blue.jpg)

![Ikona i karta klubu na mapie](docs/map-card.jpg)

## Wymagania

Mod powstał i był sprawdzany tylko na tych wersjach, na jednym komputerze z Linuksem:

| | |
|---|---|
| Gra | 1.0.2.1 |
| [PengVIn](https://iris.radicle.network/z2K8fticzSEZb5PF9YDFk2GHY3V3b) | ABI modów 2.5 |
| VISE | 1.2.2-pengvin.2, włączone w PengVIn |
| Do muzyki | [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.3 i ffmpeg z libopus |

Wtyczka używa stałych adresów z wersji gry 1.0.2.1. Przy innej wersji się nie włącza, więc klub pozostaje ciemny; inne wersje nie są obsługiwane.

## Instalacja

1. Pobierz ZIP z zakładki Releases albo zbuduj go przez `tools/build.sh` (wymaga Rusta, wynik jest w `dist/`).
2. Wyłącz grę. Skopiuj zawartość folderu `mods` z ZIP-a, razem z ukrytym `.pengvin`, do folderu modów PengVIn (domyślnie `~/.local/share/PengVIn/mods`).
3. Wytnij muzykę (w ZIP-ie skrypt leży obok tego pliku):

   ```bash
   VICERPF=/sciezka/do/vicerpf ./extract-music.sh "/sciezka/do/twojej/gry"
   ```

4. Uruchom grę. Klub jest zaznaczony na mapie.

Bez kroku 3 działa wszystko oprócz muzyki. **Mod nie zawiera żadnych plików z gry**; wyciętych nagrań nie udostępniaj.

## Ustawienia

Menu VISE → **Club VYB (Free Roam)**: wielkość tłumu, zestawy świateł, jasność, głośność, następny set i inne.

**Zanim zagrasz misję *Headliners*, wyłącz opcję „Headliners Party Guests”.**

## Ograniczenia

- Pełny klub mocno obciąża komputer: na testowym było ok. 43 FPS.
- Między minutowymi częściami setu jest przerwa ok. 0,1 s.

## Usuwanie

Usuń `club-vyb-screens` z folderu modów oraz `club_vyb_freeroam.luau`, `club_vyb_rules.luau` i `club_vyb_audio` z `.pengvin/data/vise/user-scripts`.

## Licencja

GPL-3.0-or-later, zobacz [LICENSE](LICENSE). Plik `plugin/src/abi.rs` odwzorowuje interfejs modów PengVIn (GPL-3.0-or-later).

Nieoficjalny projekt fanowski, niezwiązany z Rockstar Games ani Take-Two Interactive.
