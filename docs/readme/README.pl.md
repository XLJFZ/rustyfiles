<p align="center">
  <b>Polski</b> ·
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.hi.md">हिंदी</a> ·
  <a href="README.ml.md">മലയാളം</a> ·
  <a href="README.gu.md">ગુજરાતી</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.fa.md">فارسی</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.nl.md">Nederlands</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>To jest tłumaczenie; wiążącą wersją jest angielski <a href="../../README.md">README</a>.</sub></p>

<img alt="rustyfiles: menedżer plików dla Windows i macOS, który nigdy się nie zawiesza. Napisany w Rust. Narysowany jako okno rustyfiles z folderem ze 100 000 plików, otwartym w 105 ms" src="cover.png" width="100%">

<p align="center">
  <b>Menedżer plików, który nigdy nie czeka na dysk.</b><br>
  Karty, dwa panele, archiwa otwierane jak foldery i podgląd pod klawiszem <kbd>Space</kbd>.<br>
  Napisany od zera w Rust, dla Windows, a teraz także dla macOS.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0,1 s</h3>na otwarcie folderu ze 100 000 plików<br><sub>Eksplorator plików: 1,15 s</sub></td>
    <td align="center" width="25%"><h3>17×</h3>szybsze kopiowanie 10 000 małych plików<br><sub>1,0 s, Eksplorator plików: 17 s</sub></td>
    <td align="center" width="25%"><h3>0,02 s</h3>na wysłanie 20 000 plików do Kosza<br><sub>własny silnik Windows: 2,3 s</sub></td>
    <td align="center" width="25%"><h3>10×</h3>szybsza obsługa RAR niż w oficjalnym UnRAR<br><sub>nasz własny silnik, rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Najnowsza wersja" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="Liczba pobrań" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 i ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 na Apple silicon i Intel, wersja beta" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 i ARM, wersja beta" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Każde wydanie jest skanowane w VirusTotal: raporty są podlinkowane na końcu informacji o wydaniu" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="Licencja MIT" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Pobierz dla Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="Pobierz dla macOS (beta)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux (beta)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="Pobierz z SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="Strona internetowa" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Dołącz do Discorda" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Sponsoruj na GitHubie" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Postaw mi kawę" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Tworzony przez jedną osobę. Jeśli rustyfiles stanie się Twoim codziennym menedżerem plików, rozważ wsparcie projektu.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender i niektóre inne programy antywirusowe mogą oznaczyć pobrany plik jako trojana (na przykład „Trojan:Win32/Wacatac.B!ml”).
> To fałszywy alarm.** To zgadywanka uczenia maszynowego dotycząca małego programu uruchamiającego, który instalator (Velopack) umieszcza obok
> aplikacji. Od wersji 1.1.6 ten program uruchamiający jest nasz własny, budowany z tego repozytorium (`crates/rf-launcher`), w instalatorze, przenośnym pliku zip i
> każdej zaktualizowanej kopii. Wciąż czekamy na certyfikat do podpisywania kodu od SignPath Foundation, aby podpisywać każde wydanie. Pliki zostały
> zgłoszone firmie Microsoft. Szczegóły i aktualizacje są w [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). Jeśli Defender lub przeglądarka usuwa pobrany plik, spróbuj [kopii lustrzanej na SourceForge](https://sourceforge.net/projects/rustyfiles/): kilka osób zgłasza, że to samo wydanie pobiera się stamtąd bez ostrzeżenia.

> [!IMPORTANT]
> **Pobieraj rustyfiles tylko z [Releases](https://github.com/gelenmedya/rustyfiles/releases) tego repozytorium, ze strony
> [rustyfiles.com](https://rustyfiles.com) (która prowadzi tutaj), z jego [bucketa Scoop](https://github.com/gelenmedya/scoop-rustyfiles) albo z jego [kopii lustrzanej na SourceForge](https://sourceforge.net/projects/rustyfiles/).**
> Zainstalowane kopie aktualizują się same z Releases. Strony takie jak rustyfiles.org i kopie tego repozytorium na innych kontach
> nie są moje, a plik oferowany przez rustyfiles.org nie był naszym plikiem. Nikt z rustyfiles nie poprosi Cię o wklejenie polecenia do
> PowerShella ani do okna Uruchamianie, żeby coś zainstalować lub naprawić: komentarz lub wiadomość z taką prośbą to złośliwe oprogramowanie. GitHub pokazuje sumę SHA-256
> obok każdego pliku wydania, a informacje o każdym wydaniu kończą się wynikami jego skanowania w VirusTotal.
> rustyfiles nie ma grupy ani kanału na Telegramie: grupa, która oferuje tam „betę”, nie jest nasza. Poza GitHubem znajdziesz nas na [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/) i [YouTube](https://www.youtube.com/@rustyfilesapp).

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles na Trendshift: repozytorium dnia" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles na Trendshift: repozytorium Rust dnia" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Nigdy nie czeka na dysk</b><br>
      Listowanie, ikony, miniatury, menu kontekstowe i każde kopiowanie działają poza wątkiem okna.
      Wolny udział sieciowy czy folder ze 100 000 plików go nie zawiesi.
    </td>
    <td width="33%" valign="top">
      <b>Robota Eksploratora, tylko szybciej</b><br>
      Karty, dwa panele, archiwa jako foldery, indeks nazw do błyskawicznego wyszukiwania, zbiorcza zmiana nazw, cofanie
      i własny silnik kopiowania: 17 razy szybszy od Eksploratora plików przy małych plikach.
    </td>
    <td width="33%" valign="top">
      <b>Darmowy i Twój</b><br>
      Bez konta, bez reklam, nic nie jest nigdzie wysyłane. Licencja MIT, każdy wiersz kodu jest tu do przeczytania.
      Aktualizacje instalują się po cichu w tle.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles pokazujący folder Projects w widoku szczegółów, z kartami, paskiem ścieżki i przypiętymi folderami na pasku bocznym; okno jest szkłem na tle tapety pulpitu" src="projects-light.png" width="100%">
</picture>

<sub>Windows, z tłem HyperGlass, tylko na GPU (Ustawienia › Wygląd › Szkło i przezroczystość). Domyślnie używana jest Mica, jak w Eksploratorze.</sub>

## Jak szybko

<img alt="Otwieranie folderów: rustyfiles w porównaniu z Eksploratorem plików, Files, Arke i Sigma" src="compare-speed.png" width="100%">

Folder ze 100 000 plików otwiera się w 101 ms, gdy rustyfiles działa w tle (Ustawienia › rustyfiles i Windows), i w 237 ms przy
zimnym starcie aplikacji; Eksplorator plików potrzebuje 1,15 s. rustyfiles był najszybszy ze wszystkich zmierzonych przez nas menedżerów plików, łącznie z Arke,
dla każdego folderu, zarówno przy zimnym starcie, jak i podczas działania w tle. Liczby pochodzą z testu szybkości wbudowanego
w aplikację, Ustawienia › System › Diagnostyka, więc możesz je sprawdzić na własnym komputerze.

<details>
<summary><b>Wszystkie pomiary i sposób ich wykonania</b></summary>

#### Otwieranie folderu

Czas od uruchomienia aplikacji do chwili, gdy lista folderu przestaje się zmieniać, w nowym oknie. Mediana z trzech przebiegów po rozgrzewce; folder
i programy są już w pamięci podręcznej plików Windows w przypadku każdej aplikacji. „W tle”: proces aplikacji już działał, tak jak
domyślnie utrzymują go rustyfiles, Arke i Files (rustyfiles: Ustawienia › rustyfiles i Windows › Działaj w tle po zamknięciu okna). „Od zera”:
żaden proces aplikacji nie działał.

| Folder | rustyfiles, w tle | rustyfiles, od zera | Eksplorator plików | [Files](https://files.community) (w tle) | [Arke](https://github.com/Koimsurai/Arke), w tle | Arke, od zera | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Pusty folder | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1000 plików | **52 ms** | 195 ms | 1147 ms | 1489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10 000 plików | **55 ms** | 216 ms | 1088 ms | 1707 ms | 84 ms | 313 ms | 1986 ms | 589 ms |
| 100 000 plików | **101 ms** | 237 ms | 1148 ms | 3962 ms | 111 ms | 362 ms | 14 913 ms | 1395 ms |
| 2000 zdjęć | **49 ms** | 191 ms | 1152 ms | 1401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| Pamięć przy wyświetlonych 100 000 plików | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) uruchamia się w 346 ms; nie da się mu wskazać, który folder otworzyć,
więc nie ma własnego wiersza. Pomiary wykonano na jednym komputerze (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11): rustyfiles 1.1.5, Files 4.3 i
Arke 0.12 dnia 2026-12-08; Eksplorator plików (z wyjątkiem pustego folderu), Explorer++ i Double Commander dnia 2026-12-02. Pamięć to prywatny zestaw roboczy
procesu samego okna (wartość z Menedżera zadań); w aplikacjach z kilkoma procesami liczony jest tylko ten jeden.

#### Folder ze 100 000 plików, który ciągle się zmienia

Folder otwarty, zaznaczony jeden plik, a potem w tle przez 5 sekund zmieniane są nazwy
około 1000 plików na sekundę:

| | |
|---|--:|
| Od uruchomienia do wyświetlonego folderu (100 001 plików) | 315 ms |
| Lista nadąża za zmianami | co ~750 ms |
| Ponowny odczyt folderu (wątek w tle) | ~70 ms |
| Praca w wątku interfejsu na aktualizację | 7–8 ms |
| Zaznaczenie i kursor | pozostają na zaznaczonym pliku |

Czasy klatek, gdy ten sam folder jest przez 7,7 s przewijany w dół i z powrotem, zaznaczenie (a więc i
panel podglądu) przesuwa się co pół sekundy, a w tle zmieniane są nazwy około 680 plików na sekundę, na
ekranie 200 Hz:

| | mediana | p95 | p99 | najgorzej |
|---|--:|--:|--:|--:|
| Koszt klatki w wątku interfejsu | 2,1 ms | 4,6 ms | 7,9 ms | 16,8 ms |
| Czas między klatkami | 3,3 ms | 5,3 ms | 9,9 ms | 17,3 ms |

2182 klatki w 7,7 s; jedna przerwa dłuższa niż klatka przy 60 Hz. Możesz zmierzyć to samodzielnie, ustawiając
`RUSTYFILES_TRACE_LIVE=1` i `RUST_LOG=warn,rf_app=info`, a klatki zapisać do dziennika przez
`GPUI_FRAME_LOG=frames.tsv`.

#### Nowa karta w otwartym oknie

| Folder | Czas do ustabilizowania listy |
|---|--:|
| 1000 plików | ~48 ms |
| 10 000 plików | ~46 ms |
| 100 000 plików | ~129 ms |

Każda dodatkowa karta kosztuje około 3 MB pamięci (1 karta: ~32 MB, 25 kart: ~103 MB).

#### Wyszukiwanie po nazwie pliku

rustyfiles prowadzi indeks nazw z dysków lokalnych i z niego odpowiada na wyszukiwania. Przeszukanie wszystkich
podfolderów folderu użytkownika z 3,6 miliona plików i folderów w poszukiwaniu „rapor”, mierzone do chwili, gdy wyniki
na ekranie przestały się zmieniać:

| | Czas |
|---|--:|
| rustyfiles 0.4 | **0,38 s** |
| Eksplorator plików | 1,8 s (najszybszy z 4 przebiegów; pozostałe trwały 11–32 s) |

Indeks przechowuje każdą różną nazwę tylko raz: dysk z 4,8 miliona pozycji, ale 490 tysiącami
różnych nazw, zajmuje 61 MB. Obserwator folderów utrzymuje go na bieżąco, gdy rustyfiles działa; między uruchomieniami
dziennik zmian NTFS (odczytywany bez uprawnień administratora) wskazuje, które foldery się zmieniły, więc po starcie
listowane są ponownie tylko one: tutaj 0,2 s dla C:, podczas gdy przejście całego dysku trwa 30 s. Dane aplikacji, pamięci podręczne,
`node_modules` i `.git` są pomijane (każde można dopuścić w Ustawienia › Szukaj › Szukaj w folderach); wyszukiwanie rozpoczęte wewnątrz jednego z nich przechodzi po dysku:

| `*.dll` w `C:\Windows` (342 492 elementy, 116 851 folderów, rozgrzana pamięć podręczna) | Czas |
|---|--:|
| rustyfiles | **7,8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

Wyszukuje na sześciu wątkach o priorytecie tła, więc reszta komputera pozostaje responsywna, i
nie podąża za punktami połączeń (junction), dlatego znajduje o 454 duplikaty mniej.

#### Podgląd klawiszem Space (DirectLook)

| Plik | Zawartość gotowa, od naciśnięcia klawisza |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| Kod źródłowy z podświetlaniem składni | 23–44 ms |
| Archiwum 7z (lista zawartości) | 19–31 ms |
| MP3 (tagi, tekst utworu) | 27–32 ms |
| Wideo H.264, 1080p | pierwsza klatka w 146–185 ms |

#### Archiwa

Odczyt RAR za pomocą [rarchive](https://github.com/gelenmedya/rarchive), naszego własnego silnika, w porównaniu z
oficjalnym UnRAR (dekodowanie i sprawdzenie każdej sumy CRC, archiwa w pamięci podręcznej plików):

| Archiwum | UnRAR | rarchive |
|---|--:|--:|
| 1,3 GB, słownik 32 MB, 195 plików | 2,79 s | **0,28 s** (10×) |
| 400 MB, ciągłe (solid) | 0,95 s | **0,21 s** (4,5×) |
| 400 MB, 520 plików | 1,03 s | **0,063 s** (16×) |

#### Kopiowanie

<img alt="Kopiowanie: rustyfiles w porównaniu z Eksploratorem plików, robocopy, FastCopy i TeraCopy" src="copy-speed.png" width="100%">

Z jednego dysku SSD NVMe na drugi (z C: na E:), każde narzędzie do chwili, gdy zgłosi koniec, mediana z trzech prób:

| | rustyfiles | Eksplorator plików / Files (silnik Windows) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10 000 małych plików (40 MB) | **1,0 s** | 17,0 s | 3,0 s | 5,1 s | 5,3 s |
| 150 zdjęć i klipów (3,3 GB) | **0,70 s** | 1,32 s | 1,11 s | 0,98 s | 3,02 s |
| Jeden plik 4,3 GB | 1,53 s | 1,92 s | 1,73 s | **1,35 s** | 3,41 s |
| 10 000 małych plików na SSD bez pamięci DRAM (exFAT) | 3,9 s | 44,9 s | **3,6 s** | 32,5 s | 17,4 s |

Na dysku talerzowym (także w obudowie USB) rustyfiles kopiuje po jednym pliku naraz, tak jak Eksplorator plików.

#### Usuwanie i rozpakowywanie

| | rustyfiles | Silnik Windows (Eksplorator plików) |
|---|--:|--:|
| 20 000 plików (2,48 GB) do Kosza | **0,02 s** | 2,3 s |
| Rozpakowanie ZIP z 10 000 plików | **3,2 s** | 26,2 s |

Wyścig do Kosza to [test samego Arke](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 folderów po 1000 plików,
mierzone od naciśnięcia klawisza Delete do zniknięcia folderu. Arke 0.12 potrzebował 22 ms na tych samych plikach (mediana z trzech; rustyfiles 19 ms).

Silnik kopiowania sam obsługuje konflikty nazw
(zastąp, pomiń lub zachowaj oba), wstrzymuje i wznawia, potrafi zweryfikować każdą kopię bajt po bajcie i ograniczać
prędkość. Skrypt testu kopiowania to `crates/rf-win/examples/copybench.rs`.

Wszystkie liczby: jeden komputer (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11), listopad i grudzień 2026.

</details>

## Co potrafi

- **Przeglądanie.** Karty, które można wyciągnąć do osobnego okna, zapisane sesje, dwa panele, widoki szczegółów, siatki, listy,
  kolumn i zdjęć, grupowanie, panel podglądu, kolorowe tagi, Półka, udziały sieciowe, FTP i SFTP.
- **Pliki.** Cofanie i ponawianie, zbiorcza zmiana nazw, rozmiary folderów na żądanie, użycie dysku z mapą drzewa, pełne
  menu kontekstowe Eksploratora, przeciąganie i upuszczanie między wszystkimi innymi aplikacjami.
- **Archiwa.** ZIP, 7z, RAR, tar i ISO otwierają się jak foldery; ZIP, 7z i tar można edytować od środka.
- **Chmura.** Z dodatkiem hyperdrive Google Drive, OneDrive, Dropbox i pozostałe usługi obsługiwane przez rclone
  otwierają się jako miejsca na pasku bocznym i w kartach, a ich kopiowania widać w Centrum statusu.
- **Konwersja.** Prawy przycisk myszy › Konwertuj zamienia obrazy, dźwięk, wideo, dokumenty, tabele i archiwa na
  inne formaty.
- **Wyszukiwanie.** Indeks nazw z Twoich dysków oraz szybkie wyszukiwanie (<kbd>Alt</kbd>+<kbd>Space</kbd>)
  aplikacji, plików, zakładek i ustawień Windows.
- **Windows.** Opcjonalnie domyślny menedżer plików, łącznie z <kbd>Win</kbd>+<kbd>E</kbd> i oknami Otwórz oraz Zapisz
  w innych aplikacjach. Dock, Start i pulpit, nawet zamiast Eksploratora (ten ostatni sposób, tryb powłoki, jest nadal eksperymentalny).
- **49 języków**, zgodnie z językiem systemu.

<details>
<summary><b>Wszystkie funkcje szczegółowo</b></summary>

**Przeglądanie.** Karty, które można przeciągać, by zmienić ich kolejność, lub wyciągnąć do nowego okna; kartę można przypiąć i
nadać jej nazwę. Zapisz karty okna,
łącznie z podzielonymi panelami, jako nazwaną sesję i otwórz ją później. Nowa karta otwiera stronę główną albo folder,
w którym jesteś (Ustawienia › Karty i okna). Dwa panele. Widoki szczegółów, siatki, listy i kolumn (lista może wypełniać się
kolumna po kolumnie, jak w Eksploratorze), widok zdjęć układający obrazy w ich własnych proporcjach
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), kompaktowe elementy jak w widoku kompaktowym Eksploratora, grupowanie,
panel podglądu, wyszukiwanie, kolorowe tagi, Półka, biblioteki, udziały sieciowe, FTP i SFTP (foldery serwera
otwierają się w karcie). Widok szczegółów można sortować według kilku kolumn: <kbd>Shift</kbd>+kliknięcie drugiego
nagłówka. Miniatury są przechowywane na dysku, więc za drugim razem folder otwiera się szybciej (Ustawienia › System › Wydajność).
Kolumna ze stanem Git. Rozmiary folderów na żądanie: kliknij „Oblicz rozmiar”; są pamiętane po ponownym uruchomieniu i mogą
pokazywać rozmiar na dysku. „Pokaż użycie dysku” dla folderu lub dysku wypisuje, co zajmuje miejsce, od największych,
obok mapy drzewa, po której można się przeklikiwać, a także znajduje pliki o tej samej zawartości, aby nadmiarowe kopie
mogły trafić do Kosza, z zachowaniem jednej z każdych. Foldery wirtualne, takie jak Biblioteki i Galeria, otwierają się w
rustyfiles, a urządzenia, które Windows pokazuje w sekcji Ten komputer (telefony przez USB lub Łącze z telefonem), pojawiają się w
sekcji Urządzenia na stronie głównej. Foldery chmurowe znane systemowi Windows (OneDrive, Proton Drive, Dropbox, MEGA i
inne) są na pasku bocznym.

**Pliki.** Cofanie i ponawianie zmian nazw, kopiowania, przenoszenia, usuwania do Kosza i spłaszczania
folderów. Zbiorcza zmiana nazw. Duplikowanie, kopiowanie lub przenoszenie do drugiego panelu oraz wklejanie skopiowanego tekstu lub
obrazu jako nowego pliku. Porównywanie folderów z obu paneli (<kbd>Shift</kbd>+<kbd>F2</kbd>): oznaczane jest to, czego
drugiemu folderowi brakuje, co ma nowsze, starsze lub o innym rozmiarze, „Zaznacz różnice” zaznacza to, co należy
skopiować, a „Porównuj także zawartość paneli” odczytuje pliki, które nadal wyglądają na takie same. Czasy różniące się o dwie sekundy
liczą się jako takie same (FAT przechowuje je z dokładnością do dwóch sekund), ale dysk FAT lub exFAT może przechowywać czas lokalny:
pliki skopiowane na niego przed zmianą czasu letniego mogą wtedy wyglądać na o godzinę nowsze lub starsze. Pełne menu kontekstowe Eksploratora z pozycją Wyślij do, przeciąganie i upuszczanie z Eksploratorem,
pulpitem, przeglądarkami i Outlookiem oraz cele upuszczania na kartach, przypiętych folderach, folderach i programach. Wysyłaj
pliki na swoje inne komputery przez [Ferry](#ferry) i pobieraj przez [HyperDownload](#hyperdownload).

**Archiwa.** ZIP, 7z, RAR, rodzina tar i ISO otwierają się jak foldery, w tym ZIP, 7z
i RAR chronione hasłem. Dodawanie, usuwanie i zmiana nazw wewnątrz ZIP, 7z i tar. Tworzenie ZIP, 7z i tar.zst na wszystkich
rdzeniach. Odczytem zajmuje się [rarchive](https://github.com/gelenmedya/rarchive), nasz własny silnik w czystym
Rust (dostępny też [na crates.io](https://crates.io/crates/rarchive)): dekoduje archiwum WinRAR o rozmiarze 1,3 GB
dziesięć razy szybciej niż UnRAR.

**Konwersja.** Prawy przycisk myszy › Konwertuj zapisuje obrazy (JPEG, PNG, WebP, AVIF, GIF, ICO, na wejściu także JPEG XL, SVG
i RAW z aparatu), dźwięk (MP3, AAC, FLAC, WAV, AIFF, na wejściu także OGG i Opus), wideo (MP4, sam dźwięk,
animowany GIF, klatka jako obraz), dokumenty (Markdown, HTML i tekst do PDF i DOCX; DOCX, ODT i EPUB do PDF, tekstu, Markdown i HTML; obrazy w jeden PDF, strony PDF na obrazy), tabele (CSV, TSV, XLSX, ODS, JSON, HTML, Markdown) i archiwa
(do ZIP, 7z lub tar.zst) w innych formatach, obok oryginałów. Kod jest nasz; do AAC i wideo
używane są własne kodery Windows. Kliknięcie pliku środkowym przyciskiem myszy otwiera pierścień formatów, w które można go zamienić;
<kbd>Shift</kbd>+kliknięcie pyta o opcje formatu (jakość, przepływność i tak dalej) i może zapamiętać je
jako domyślne. `rustyfiles convert <files> --to <format>` robi to samo z terminala.

**Windows.** Opcjonalnie domyślny menedżer plików: foldery, <kbd>Win</kbd>+<kbd>E</kbd>, Ten komputer
i Kosz otwierają się w rustyfiles. Opcjonalnie okna Otwórz, Zapisz i wyboru folderu w innych aplikacjach również
otwierają się w rustyfiles (Ustawienia › rustyfiles i Windows), a przycisk przypinania w nich zapamiętuje folder startowy dla każdej
aplikacji. Zdjęcia i filmy otwierane w aplikacji Zdjęcia lub innej aplikacji ze Sklepu są przekazywane razem z folderem, więc działają w nich
przyciski Poprzedni i Następny. Działają ścieżki Eksploratora `/select,` i `shell:`. Mica, tryb ciemny i
kolor akcentu systemu. Gdy gra lub renderowanie zajmuje całe GPU, rysowanie przechodzi na CPU i z powrotem
bez migotania. Ustawienia mają trzynaście kategorii, a Szybka konfiguracja na stronie głównej wypisuje to, co pozwala
najlepiej wykorzystać rustyfiles, każda rzecz o jedno kliknięcie. Czytniki ekranu odczytują listę plików, karty, pasek boczny,
pasek narzędzi oraz okno otwierania i zapisywania.

**Polecenia na pasku adresu.** Jak w Eksploratorze: naciśnij <kbd>Ctrl</kbd>+<kbd>L</kbd>, wpisz `cmd`,
`powershell`, `wt` lub `code .` i naciśnij <kbd>Enter</kbd>. Tekst jest najpierw traktowany jako miejsce (ścieżka,
dysk, `%VAR%`, `shell:`); folder lub plik o takiej nazwie w otwartym folderze zawsze ma pierwszeństwo.
Dopiero gdy takiego miejsca nie ma, pierwsze słowo jest szukane jako program, tak jak robi to okno Uruchamianie,
i uruchamiane w otwartym folderze. Nic nie jest uruchamiane z podpowiedzi i nie są wymagane uprawnienia
administratora. Przełącznik w Ustawienia › Wygląd › Pasek narzędzi i pasek adresu to wyłącza.

**Porządkowanie.** Reguły dla folderu: warunki dotyczące nazwy, rozszerzenia, rodzaju, rozmiaru i wieku oraz jedna akcja
(przeniesienie, przeniesienie do folderu tworzonego z szablonu, zmiana nazwy lub Kosz). Uruchomienie ręczne pokazuje
każdy krok w podglądzie i nic nie przenosi przed kliknięciem Zastosuj, a uruchomienie można cofnąć. Nic nie jest usuwane
na zawsze i nic nie jest nadpisywane. Reguły uruchamiane automatycznie są domyślnie wyłączone.

**Wyszukiwanie.** Szybkie wyszukiwanie (<kbd>Alt</kbd>+<kbd>Space</kbd>) znajduje aplikacje, pliki i foldery, zakładki
przeglądarek i strony ustawień Windows. To, co otwierasz często, jest na początku, a to, co wcześniej wybrane zostało po
wpisaniu tych samych liter, jest w pierwszym wierszu.

**Języki.** Jest ich 49, zgodnie z językiem wyświetlania systemu (lub wybierz inny w Ustawienia › System). Interfejs powstaje po turecku i angielsku; pozostałe języki zaczęły od słownictwa społeczności
Files, a dalej są tłumaczone maszynowo. Nazwy i tekst pisane od prawej do lewej są wyświetlane od prawej
do lewej (dzięki @ialhabbal); po arabsku, hebrajsku i persku odbijane lustrzanie są też okna, oprócz wysp Docka, a stronę możesz wybrać samodzielnie. Poprawki są mile widziane:
każdy język to jeden plik JSON w `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles pokazujący folder z tapetami Windows w widoku siatki, z jedną zaznaczoną i wyświetloną w panelu podglądu po prawej, na tle HyperGlass" src="grid.png" width="100%">

## DirectLook

Zaznacz plik i naciśnij <kbd>Space</kbd>: wideo i dźwięk z własnym odtwarzaczem, obrazy, tekst i
kod, zawartość archiwów, a dla wszystkiego innego karta ze szczegółami. Klawisze strzałek pozwalają poruszać się po
folderze, gdy podgląd pozostaje otwarty; zaznacz dwa pliki i naciśnij <kbd>Space</kbd>, aby je porównać. Tekst można
zaznaczać i kopiować. Działa jako osobny program, więc ciężkie wideo nigdy nie obciąża menedżera
plików, a po włączeniu działa też w Eksploratorze i na pulpicie (Ustawienia › Podglądy).

## Ferry

Wysyłaj pliki i foldery do rustyfiles na swoich innych komputerach w tej samej sieci, tak jak robi to
AirDrop: prawy przycisk myszy › **Wyślij przez Ferry**. Wyłączone, dopóki nie włączysz tego w Ustawienia › Dodatki › Ferry.

<img alt="Ustawienia › Ferry z dwoma urządzeniami w pobliżu, sparowanym komputerem z Windows ze zmierzoną prędkością i MacBookiem z prędkością szacowaną; powiadomienie Windows pyta, czy przyjąć pliki od MacBooka, a pasek stanu pokazuje transfer na poziomie 61 procent" src="ferry.png" width="100%">

<sub>Rysunek ekranu Ustawienia › Ferry z wymyślonymi urządzeniami, z tekstami i układem z samej aplikacji.</sub>

<details>
<summary><b>Jak działa Ferry</b></summary>

- Szyfrowanie od końca do końca (QUIC z TLS 1.3), prosto z urządzenia na urządzenie: bez serwera, bez konta,
  nic nie opuszcza Twojej sieci.
- Paruj urządzenia tak jak przez Bluetooth: oba pokazują ten sam sześciocyfrowy kod. Pliki ze sparowanego urządzenia
  mogą przychodzić bez pytania; o wszystko inne najpierw zapyta powiadomienie.
- Ty wybierasz, kto widzi Twój komputer: nikt, sparowane urządzenia (domyślnie) albo wszyscy przez
  dziesięć minut. Gdy otwarte są Ustawienia › Ferry, widzą go wszyscy, więc nowe urządzenie może go znaleźć.
- Przerwany transfer jest wznawiany od miejsca, w którym się zatrzymał, a każdy plik jest sprawdzany, zanim otrzyma
  swoją nazwę. Odebrane pliki są oznaczane jako pobrane, więc SmartScreen pyta przed uruchomieniem programu,
  który się wśród nich znalazł.
- Przy każdym urządzeniu widać szacowaną prędkość, a **Testuj prędkość** mierzy ją w obie strony w kilka sekund.
- Aplikacja na macOS używa tego samego protokołu, opisanego w [docs/nearby-protocol.md](../nearby-protocol.md).
  Zapora Windows może zapytać o Ferry: zezwól na dostęp w sieciach prywatnych.

</details>

## HyperDownload

Własny menedżer pobierania rustyfiles, jako dodatek: Ustawienia › Dodatki › HyperDownload › **Zainstaluj**. Jeden
plik przez wiele połączeń naraz, wstrzymywany i wznawiany od miejsca zatrzymania, torrenty i linki magnet,
strona Pobrane oraz filmy, które można odtwarzać w DirectLook, zanim skończą się pobierać. To osobny
program ([kod źródłowy](https://github.com/gelenmedya/hyperdownload), MIT), pobierany tylko po kliknięciu
Zainstaluj, najpierw sprawdzany pod kątem sumy SHA-256 i możliwy do usunięcia w każdej chwili.

## Dodatki

W Ustawienia › Dodatki jest ich więcej, instalowanych w ten sam sposób. Tworzone przez nas (MIT):

- **hyperdrive**: foldery w chmurze przez rclone, Google Drive, OneDrive, Dropbox i reszta
  ([kod źródłowy](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: wycinki ekranu, które można opisać przed skopiowaniem (strzałki, kształty, tekst, numery, rozmycie,
  reflektor, przycinanie), oraz krótkie GIF-y ([kod źródłowy](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: menedżer zadań, którego okno nigdy się nie zawiesza i który Dock może otwierać zamiast
  Menedżera zadań Windows ([kod źródłowy](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: regulacja barwy dźwięku dla całego Windows, z basami, sopranami, szerokością i krzywą parametryczną
  ([kod źródłowy](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: terminal dla Windows korzystający z GPU, eksperymentalny ([kod źródłowy](https://github.com/gelenmedya/inalterm)).

Obok nich znajdują się dodatki od społeczności, każdy oznaczony jako Społeczność i z kodem źródłowym. Ta strona
to sklep: lista, której wiersze otwierają się ze szczegółami, z sekcją Motywy, która instaluje motyw kolorystyczny i
go stosuje.

## W Windows: HyperGlass (tylko GPU), Dock i pulpit

Domyślnie wyłączone, każde z własnym przełącznikiem. Dock i pulpit nie są już eksperymentalne; tryb powłoki, opisany niżej, nadal jest. Zgłaszaj to, co znajdziesz. W trzech z czterech sposobów działania rustyfiles (Ustawienia › rustyfiles i Windows › Jak działa rustyfiles)
Eksplorator nadal działa w tle i nic z Windows nie jest usuwane ani zastępowane na dysku. W
czwartym, rustyfiles jako powłoka Windows (eksperymentalna), przy logowaniu nie uruchamia się Eksplorator; mały strażnik przywraca Eksploratora,
jeśli coś pójdzie nie tak, a odinstalowanie przywraca wszystko do poprzedniego stanu.

<img alt="Pulpit z Dockiem rustyfiles na dole (trzy wyspy: Start i wyszukiwanie, przypięte i uruchomione aplikacje, zasobnik i zegar), otwartym po lewej panelem Start Docka z przypiętymi aplikacjami i ostatnimi plikami, HyperSearch pośrodku z aplikacjami znalezionymi dla hasła adobe oraz centrum sterowania po prawej z Wi-Fi, Bluetooth, Ethernet, odtwarzanym utworem, głośnością i jasnością" src="shell.png" width="100%">

<sub>Start, HyperSearch i centrum sterowania, złożone z trzech zrzutów tego samego pulpitu (nie otwierają się wszystkie naraz).</sub>

<details>
<summary><b>Co robi każda część</b></summary>

- **HyperGlass** (Ustawienia › Wygląd › Szkło i przezroczystość) to piąte tło: tłem okna jest szkło, które
  załamuje i matowi to, co za nim. Tylko na GPU: przy rysowaniu przez CPU lub na karcie graficznej bez
  Direct3D 11 zamiast niego używany jest Acrylic.
- **Dock** (Ustawienia › Dock i pulpit, jeden przełącznik) umieszcza na dole każdego monitora (albo przy innej krawędzi, jeśli wolisz) trzy szklane wyspy
  zamiast paska zadań Windows: własny panel Start i wyszukiwanie, uruchomione i przypięte aplikacje z
  podglądami okien, ikony zasobnika, centrum sterowania i panel powiadomień. Gdy jest włączony, naciśnięcie
  klawisza Windows otwiera Start Docka, a <kbd>Alt</kbd>+<kbd>Tab</kbd> otwiera jego przełącznik.
  Wyłącz Dock, a wrócą elementy Windows.
- **Pulpit** rysowany przez rustyfiles przychodzi razem z Dockiem: Twoja tapeta i ikony, z opcją
  zaokrąglonych narożników.
- **Styl Docka** (Ustawienia › Dock i pulpit › Wygląd Docka): osobne wyspy lub jeden pasek, a aplikacje mogą stać tuż obok
  przycisku Start i wyszukiwania.
- **HyperIsland** (Ustawienia › Dock i pulpit › Aplikacje, domyślnie wyłączone): nad środkową wyspą pojawia się kapsułka, aby
  pokazać, co się właśnie zmieniło: głośność, jasność, utwór, który się zaczął (z paskiem przewijania),
  zestaw słuchawkowy, ładowarka, język klawiatury, dysk USB, który można bezpiecznie usunąć, oraz długie kopiowania,
  przenoszenia i pobierania wraz z postępem.
- **Panel emoji i historia schowka.** <kbd>Win</kbd>+<kbd>.</kbd> otwiera nasz własny panel emoji,
  kaomoji i symboli, z wyszukiwaniem w Twoim języku, w Twoim motywie i materiale okna. W trybie
  powłoki <kbd>Win</kbd>+<kbd>V</kbd> pokazuje historię schowka z małym podglądem każdego skopiowanego
  obrazu. Włącz je w Ustawienia › Klawiatura i mysz › Skróty wszędzie.
- **Jako powłoka.** Bez Eksploratora działają <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd> i
  <kbd>Win</kbd>+<kbd>Space</kbd>, otwierają się Ustawienia Windows, a wycinek ekranu robi się przez
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, przycisk w centrum sterowania lub `rustyfiles --snip`; z jego
  powiadomienia można skopiować tekst z obrazu, odczytany przez własne OCR systemu Windows.
- **HyperMouse** (domyślnie wyłączone): ruch wskaźnika jest rozmywany, a wskaźnik rośnie,
  gdy potrząśniesz myszą. Rozmycie ruchu zainspirował pomysł [zoxa](https://github.com/Tcpzox).
- **Jasność dla każdego monitora.** Windows ma suwak tylko dla własnego ekranu laptopa; centrum
  sterowania Docka ma osobny dla każdego monitora. Monitory zewnętrzne są ustawiane przez DDC/CI, które niemal każdy
  monitor z ostatnich piętnastu lat obsługuje przez DisplayPort, HDMI i DVI. Jeśli monitor nie ma
  suwaka, sprawdź, czy DDC/CI jest włączone w jego własnym menu; niektóre stacje dokujące, przełączniki KVM i przejściówki go nie
  przepuszczają.

</details>

## macOS (beta)

Ten sam menedżer plików, rysowany natywnie przez AppKit i Liquid Glass na tym samym rdzeniu w Rust: karty,
dwa panele, wszystkie widoki, Quick Look pod klawiszem <kbd>Space</kbd>, archiwa jako foldery, zbiorcza zmiana nazw, użycie dysku,
Półka, kolorowe tagi, stan Git, łączenie z serwerem, Ferry i te same 49 języków. Dock,
pulpit, HyperSearch i DirectLook na razie zostają w Windows, a wersja HyperDownload na Maca pojawi się w
osobnym wydaniu. Komputery Mac z Apple silicon i Intel z systemem macOS 26 (Tahoe). Aktualizuje się sam, tak jak aplikacja dla Windows.

## Linux (beta)

Menedżer plików na Linuksie, z tego samego kodu: karty, dwa panele, widoki, archiwa jako foldery,
DirectLook pod klawiszem <kbd>Space</kbd>, wyszukiwanie i motywy ikon Freedesktop, na Wayland i X11. Pakiety dla
x86-64 i ARM są dołączane do każdego wydania: .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE) oraz
AppImage dla pozostałych, na stronie [Releases](https://github.com/gelenmedya/rustyfiles/releases).
Dock, pulpit i pozostałe elementy powłoki są tylko dla Windows. Znany dotąd problem: na niektórych układach graficznych Intel
tekst wyświetla się jako białe kwadraty ([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)). Zgłoszenia
są mile widziane na kanale #linux-beta na [Discordzie](https://discord.gg/rustyfiles) lub jako issue.

## Instalacja

> **Pobieraj rustyfiles wyłącznie z Releases tego repozytorium, ze strony [rustyfiles.com](https://rustyfiles.com), przez Scoop, Homebrew lub z [SourceForge](https://sourceforge.net/projects/rustyfiles/).** rustyfiles.org i inne podobnie wyglądające strony nie są nasze: rustyfiles.org udostępnia kopię z ukrytą koparką kryptowalut ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [Pobierz rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(około 50 MB) i otwórz go. Jeśli Windows wyświetli „System Windows ochronił ten komputer”, kliknij **Więcej informacji**, a potem
**Uruchom mimo to**: instalator nie jest jeszcze podpisany, a każde wydanie jest skanowane w
[VirusTotal](https://www.virustotal.com) (raporty są podlinkowane na końcu informacji o wydaniu).
rustyfiles otwiera się sam i jest w menu Start. Hasło administratora nie jest potrzebne; aktualizacje instalują
się po cichu w tle.

**macOS (beta).** [Pobierz rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg),
otwórz go i przeciągnij rustyfiles do folderu Aplikacje. Jest podpisany i notaryzowany przez Apple, więc otwiera się jak każda
inna aplikacja na Maca.
Można też przez [Homebrew](https://brew.sh), z własnego [tapa](https://github.com/gelenmedya/homebrew-rustyfiles):

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, wersja przenośna, ARM64, domyślny menedżer plików, odinstalowywanie</b></summary>

**Przez [Scoop](https://scoop.sh):**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**Wersja przenośna lub ARM64:** przenośny plik zip i instalator ARM64 (`rustyfiles-win-arm64-Setup.exe`) są
na stronie [Releases](https://github.com/gelenmedya/rustyfiles/releases). Zalecany jest Windows 11; rustyfiles
działa też w Windows 10, gdzie jest mniej testowany, a kilka elementów wyglądu z Windows 11 (takich jak Mica) zastępuje zwykły wygląd.
Pakiety dla Linuksa (.deb, .rpm i AppImage, dla x86-64 i ARM) są na tej samej stronie: zobacz [Linux (beta)](#linux-beta).

**Foldery i <kbd>Win</kbd>+<kbd>E</kbd> w rustyfiles:** włącz Ustawienia › rustyfiles i Windows › **Otwieraj foldery, Win+E i Eksplorator plików w rustyfiles**. Możesz to w każdej chwili wyłączyć.

**Odinstaluj** jak każdą aplikację, przez Ustawienia Windows › Aplikacje. Wszystko, co zmienił rustyfiles, wraca do
Eksploratora plików.

**Okna Otwórz/Zapisz w innych aplikacjach nie działają lub powodują awarie** po usunięciu plików rustyfiles bez
odinstalowania (skaner antywirusowy, nieudana aktualizacja)? Ponowne uruchomienie rustyfiles to naprawia. Jeśli program już się nie
uruchamia, to polecenie PowerShell przywróci każdej aplikacji własne okno Windows:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**Żaden folder się już nie otwiera** („System Windows nie może uzyskać dostępu do określonego urządzenia, ścieżki lub pliku”) po tym, jak
skaner antywirusowy usunął pliki rustyfiles? Wpis kierujący foldery do rustyfiles nadal istnieje i
wskazuje program, którego już nie ma. Otwórz PowerShell (Win+R, `powershell`) i oddaj foldery
Eksploratorowi plików:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
if ((Get-ItemProperty "HKCU:\Software\Classes\Directory\shell\open\command" -ErrorAction SilentlyContinue)."(default)" -like "*rustyfiles*") {
    Remove-Item -Recurse "HKCU:\Software\Classes\Directory\shell\open"
    reg delete "HKCU\Software\Classes\Directory\shell" /ve /f
}
```

</details>

<details>
<summary><b>Budowanie ze źródeł</b></summary>

Potrzebujesz [Rust](https://rustup.rs) 1.100 lub nowszego oraz Visual Studio Build Tools z
obciążeniem „Programowanie aplikacji klasycznych w języku C++” (jedna z zależności, zstd, kompiluje kod w C).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles` uruchamia go bez instalacji. Aplikacja na macOS znajduje się w `macos/` i
`crates/rf-mac`, poza obszarem roboczym Windows.

</details>

**Pytania lub pomysły?** Przywitaj się na [Discordzie](https://discord.gg/rustyfiles) albo odwiedź
[rustyfiles.com](https://rustyfiles.com).

## Pod maską

<details>
<summary><b>Klawiatura</b></summary>

| Klawisze | Działanie |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Nowa karta, zamknięcie karty, przywrócenie zamkniętej karty |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> lub <kbd>Alt</kbd>+<kbd>D</kbd> | Pasek adresu |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Wyszukiwanie (<kbd>Enter</kbd> przeszukuje też podfoldery) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> lub <kbd>F1</kbd> | Paleta poleceń |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | Znajdowanie odwiedzonego folderu, znajdowanie karty |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Szczegóły, siatka, kolumny, kafelki, lista, Zdjęcia |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | Podwójny widok, przełączenie panelu |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | Kopiowanie, przenoszenie do drugiego panelu |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | Porównanie obu paneli |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | Duplikowanie |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | Panel podglądu, pasek boczny |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | Zmiana nazwy (zbiorcza, gdy zaznaczono kilka elementów) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Cofnij, ponów |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Pokaż ukryte elementy |

Każdy skrót można zmienić w Ustawienia › Klawiatura i mysz: kliknij polecenie, a potem naciśnij nowe klawisze.

</details>

<details>
<summary><b>Układ projektu</b></summary>

| Crate | Co zawiera |
|---|---|
| `crates/rf-app` | Interfejs dla Windows i jego dwa programy: `rustyfiles` i `directlook` (`src/look/`) |
| `crates/rf-win` | Integracja z Windows i powłoką, silnik operacji na plikach |
| `crates/rf-core` | Model wspólny dla obu platform: lokalizacje, historia, wpisy, formaty |
| `crates/rf-archive` | Operacje na archiwach: przeglądanie, rozpakowywanie, tworzenie, edycja |
| `crates/rf-nearby` | Ferry, wspólne z aplikacją na macOS |
| `crates/rf-convert` | Rdzeń konwertera: co w co się zamienia oraz zapis |
| `crates/rf-launcher` | Mały `rustyfiles.exe`, który instalator umieszcza obok aplikacji |
| `crates/rf-linux` | Port na Linuksa, w trakcie prac |
| `crates/rf-player` | Odtwarzacz wideo i dźwięku w DirectLook |
| `crates/rustdecoder` | Nasz własny silnik wideo, w trakcie prac: MP4/MOV i MKV/WebM; H.264, HEVC, VP9 i AV1 dekodowane na karcie graficznej przez D3D11 Video, w testach zgodne co do bitu z ffmpeg / dav1d; ProRes i DNxHR na CPU; dźwięk i synchronizacja A/V ([projekt](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | Aplikacja na macOS (AppKit) i jej most do rdzenia w Rust |

Interfejs dla Windows jest zbudowany na [GPUI](https://gpui.rs), frameworku stojącym za edytorem Zed. Używamy go przez nasz własny fork; to, co on dodaje, opisuje jego FORK.md: [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>Zmienne środowiskowe</b></summary>

| Zmienna | Działanie |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu` lub `auto` | Wymusza, gdzie rysowane jest okno |
| `RUSTYFILES_CONFIG_DIR` = folder | Trzyma ustawienia w innym folderze (użycie przenośne) |
| `RUSTYFILES_MULTI_INSTANCE=1` | Pozwala na kilka kopii naraz (testy) |
| `GPUI_FRAME_LOG` = plik | Zapisuje czasy klatek w tym pliku |
| `RUSTYFILES_LOOK_TRACE=1` | Wypisuje czasy DirectLook na stderr |
| `RUSTYFILES_MUTE=1` | DirectLook odtwarza bez dźwięku (testy) |

Ustawienia są zapisane w `%APPDATA%\rustyfiles\settings.toml`, a ustawienia DirectLook w `directlook.toml` obok
niego.

</details>

<details>
<summary><b>Jak powstaje</b></summary>

rustyfiles jest pisany z pomocą narzędzi AI do kodowania i nie jest to tajemnicą. Jeden programista decyduje, co
powstaje i jak ma się zachowywać, wypróbowuje każdą zmianę na prawdziwym komputerze (dwa monitory, codzienna praca) i
odrzuca to, co się nie sprawdza. AI pisze znaczną część kodu; nie decyduje o tym, co trafia do wydania.

Co pilnuje uczciwości:

- **Testy.** Przed wypchnięciem każdej zmiany uruchamia się ponad 4000 testów automatycznych.
- **Pomiary.** Liczby o szybkości pochodzą z testu wbudowanego w aplikację (Ustawienia › System › Diagnostyka),
  więc każdy może je sprawdzić na własnym komputerze.
- **Zgłoszenia.** Błędy zgłaszają ludzie, którzy używają programu. Każde issue dostaje odpowiedź, poprawka powstaje
  otwarcie, a osoba zgłaszająca jest proszona o jej wypróbowanie przed zamknięciem.
- **Kod.** Całość jest tutaj na licencji MIT, do przeczytania i oceny.

Dlaczego Rust: menedżer plików musi pozostać szybki przy 100 000 plików w folderze i nigdy nie może utracić niczyich
danych. Rust daje szybkość bez odśmiecania pamięci i wyklucza całe klasy awarii, zanim trafią
do użytkowników. rustyfiles to nowa aplikacja napisana od zera, a nie przepisany Eksplorator; działa obok
Eksploratora i niczego w Windows na dysku nie zmienia.

</details>

## Status

rustyfiles jest młodym projektem, a jego autor używa go codziennie zamiast Eksploratora. Aplikacja na macOS to pierwsza
beta na tym samym rdzeniu, a port na Linuksa rozwija się w gałęzi main. Zgłoszenia błędów i pull requesty są mile widziane.

## W prasie

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, grudzień 2026
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, grudzień 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, grudzień 2026
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, grudzień 2026

## Gdzie jest na listach

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), jako alternatywa dla Eksploratora plików
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), w sekcji Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), w sekcji File manager
- [Scoop](https://scoop.sh), z własnego bucketa (zobacz [Instalacja](#instalacja))
- [Homebrew](https://brew.sh), z własnego tapa (zobacz [Instalacja](#instalacja))

## Współtwórcy

Ponad sto osób przesłało kod do rustyfiles. Najwięcej jak dotąd zrobili: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

Te osoby znalazły i prywatnie zgłosiły problemy z bezpieczeństwem, dzięki czemu można je było naprawić, zanim dowiedział się o nich ktokolwiek inny: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

Każdy, kto otworzył issue, przetestował wersję beta lub odpowiedział komuś na Discordzie, też ma w tym udział. Pełna lista jest na [GitHubie](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## Wspierający

rustyfiles jest darmowy i taki pozostanie. Te osoby wspierają pracę nad nim przez [GitHub Sponsors](https://github.com/sponsors/gelenmedya) i [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Dziękujemy!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## Podziękowania

rustyfiles opiera się na pracy innych ludzi i po drodze zapożyczył wiele pomysłów.

[Files](https://github.com/files-community/Files) pokazał, jaki może być nowoczesny menedżer plików dla
Windows. Jego zestaw funkcji był naszą listą kontrolną, jego ustawienia i układ ukształtowały nasze, a jego sposób
zastępowania Eksploratora w roli domyślnego menedżera plików poprowadził nasz. Dziękujemy społeczności Files.

[GPUI](https://gpui.rs), framework interfejsu edytora [Zed](https://github.com/zed-industries/zed),
rysuje na GPU każdy piksel rustyfiles w Windows i sprawia, że tak szybkie okno jest możliwe. Dziękujemy
zespołowi Zed za jego zbudowanie i udostępnienie oraz [Longbridge](https://github.com/longbridge)
za komponenty, których używaliśmy we wcześniejszych wersjach.

DirectLook realizuje pomysł macOS Quick Look oraz programu [QuickLook](https://github.com/QL-Win/QuickLook)
autorstwa Paddy Xu, który jako pierwszy przeniósł go do Windows. rarchive nauczył się formatu RAR ze źródeł UnRAR
autorstwa Alexandra Roshala.

Zbudowany z użyciem [windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(instalacja i aktualizacje), ikon [Lucide](https://lucide.dev), [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify) i wielu innych crate'ów. Grafiki używają czcionek
[Bricolage Grotesque](https://github.com/ateliertriay/bricolage) od Atelier Triay,
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans) i
[Doto](https://fonts.google.com/specimen/Doto). Wbudowana czcionka interfejsu Inal Sans to
[Cal Sans UI](https://github.com/calcom/sans-ui) autorstwa Marka Davisa, ze zmienioną nazwą i z hintingiem (SIL OFL 1.1, w
`crates/rf-app/assets/fonts`).

## Zasady podpisywania kodu

Darmowe podpisywanie kodu zapewnia [SignPath.io](https://about.signpath.io), certyfikat od [SignPath Foundation](https://signpath.org).

Podpisywane są tylko pliki zbudowane z tego repozytorium przez jego proces wydawania w GitHub Actions, a każde wydanie jest przed
podpisaniem zatwierdzane ręcznie. Programy pochodzące z innych projektów i dostarczane razem z rustyfiles nie są przez nas podpisywane.

- Osoby zatwierdzające commity i recenzujące: [gelenmedya](https://github.com/gelenmedya). Pull requesty od innych współtwórców są przez te osoby
  recenzowane przed scaleniem.
- Osoby zatwierdzające wydania: [gelenmedya](https://github.com/gelenmedya).

Prywatność: rustyfiles nie ma telemetrii. Ten program nie przekazuje żadnych informacji do innych systemów sieciowych, chyba że wyraźnie
zażąda tego użytkownik lub osoba, która go instaluje lub obsługuje. Połączenia, które może nawiązywać, oraz sposób wyłączenia każdego z nich są wymienione w
[polityce prywatności](../../PRIVACY.md).

## Licencja

MIT, zobacz [LICENSE](../../LICENSE). Fork GPUI zachowuje licencję Apache-2.0 edytora Zed we własnym repozytorium.
