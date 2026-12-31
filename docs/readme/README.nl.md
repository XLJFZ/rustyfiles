<p align="center">
  <b>Nederlands</b> ·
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
  <a href="README.pl.md">Polski</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>Dit is een vertaling; de Engelse <a href="../../README.md">README</a> is leidend.</sub></p>

<img alt="rustyfiles: een bestandsbeheerder voor Windows en macOS die nooit vastloopt. Geschreven in Rust. Getekend als een rustyfiles-venster op een map met 100,000 bestanden, geopend in 105 ms" src="cover.png" width="100%">

<p align="center">
  <b>Een bestandsbeheerder die nooit op de schijf wacht.</b><br>
  Tabbladen, twee deelvensters, archieven die als mappen openen en een voorbeeld met <kbd>Space</kbd>.<br>
  Helemaal opnieuw geschreven in Rust, voor Windows en nu ook macOS.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0.1 s</h3>om een map met 100,000 bestanden te openen<br><sub>Verkenner: 1.15 s</sub></td>
    <td align="center" width="25%"><h3>17×</h3>sneller 10,000 kleine bestanden kopiëren<br><sub>1.0 s, Verkenner: 17 s</sub></td>
    <td align="center" width="25%"><h3>0.02 s</h3>om 20,000 bestanden naar de Prullenbak te sturen<br><sub>De eigen engine van Windows: 2.3 s</sub></td>
    <td align="center" width="25%"><h3>10×</h3>sneller RAR dan de officiële UnRAR<br><sub>onze eigen engine, rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Nieuwste versie" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="Aantal downloads" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 en ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 op Apple silicon en Intel, bèta" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 en ARM, bèta" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Elke release wordt gescand op VirusTotal: de rapporten staan als link onderaan de release-opmerkingen" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="MIT-licentie" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Downloaden voor Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="Downloaden voor macOS (bèta)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux (bèta)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="Downloaden van SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="Website" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Kom op de Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Sponsor op GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Trakteer me op een koffie" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Gemaakt door één persoon. Wordt rustyfiles je dagelijkse bestandsbeheerder, overweeg dan het te steunen.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender en sommige andere virusscanners kunnen de download als trojan aanmerken (bijvoorbeeld "Trojan:Win32/Wacatac.B!ml").
> Dit is vals alarm.** Het is een inschatting op basis van machine learning over het kleine startprogramma dat het installatieprogramma
> (Velopack) naast de app zet. Sinds 1.1.6 is dat startprogramma van onszelf, gebouwd uit deze repository (`crates/rf-launcher`), in het
> installatieprogramma, in de portable zip en in elke bijgewerkte kopie. We wachten nog op een certificaat voor codeondertekening van
> SignPath Foundation om elke release te ondertekenen. De bestanden zijn bij Microsoft gemeld. Details en updates staan in
> [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). Verwijdert Defender of je browser de download, probeer dan de [SourceForge-mirror](https://sourceforge.net/projects/rustyfiles/): meerdere mensen melden dat dezelfde release daar zonder waarschuwing te downloaden is.

> [!IMPORTANT]
> **Haal rustyfiles alleen uit de [Releases](https://github.com/gelenmedya/rustyfiles/releases) van deze repository, van
> [rustyfiles.com](https://rustyfiles.com) (dat hierheen linkt), uit de eigen [Scoop-bucket](https://github.com/gelenmedya/scoop-rustyfiles) of van de [SourceForge-mirror](https://sourceforge.net/projects/rustyfiles/).**
> Geïnstalleerde kopieën werken zichzelf bij vanuit Releases. Sites zoals rustyfiles.org en kopieën van deze repository onder andere accounts
> zijn niet van mij, en de download die rustyfiles.org aanbood was niet ons bestand. Niemand van rustyfiles zal je vragen om een opdracht in
> PowerShell of in het venster Uitvoeren te plakken om het te installeren of te repareren: een reactie of bericht dat dat wel doet, is malware.
> GitHub toont de SHA-256 van elk releasebestand ernaast, en de opmerkingen van elke release eindigen met de VirusTotal-scans.
> rustyfiles heeft geen groep of kanaal op Telegram: een groep die daar een "bèta" aanbiedt, is niet van ons. Buiten GitHub vind je ons op [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/) en [YouTube](https://www.youtube.com/@rustyfilesapp).

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles op Trendshift: repository van de dag" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles op Trendshift: Rust-repository van de dag" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Wacht nooit op de schijf</b><br>
      Mappen inlezen, pictogrammen, miniaturen, het contextmenu en elke kopieeractie draaien buiten de thread van het venster.
      Een trage netwerkshare of een map met 100,000 bestanden kan het niet laten vastlopen.
    </td>
    <td width="33%" valign="top">
      <b>Het werk van Verkenner, maar sneller</b><br>
      Tabbladen, twee deelvensters, archieven als mappen, een index van namen om direct te zoeken, bulk hernoemen, ongedaan maken
      en een eigen kopieerengine: 17 keer sneller dan Verkenner bij kleine bestanden.
    </td>
    <td width="33%" valign="top">
      <b>Gratis en van jou</b><br>
      Geen account, geen advertenties, er wordt niets verstuurd. MIT-licentie, elke regel code staat hier om te lezen.
      Updates worden stil op de achtergrond geïnstalleerd.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles toont een map Projects in de detailweergave, met tabbladen, een broodkruimelbalk en vastgemaakte mappen in de zijbalk; het venster is glas boven de bureaubladachtergrond" src="projects-light.png" width="100%">
</picture>

<sub>Windows, met de HyperGlass-achtergrond, alleen GPU (Instellingen › Vormgeving › Glas en transparantie). Standaard is het Mica, zoals in Verkenner.</sub>

## Hoe snel

<img alt="Mappen openen: rustyfiles tegenover Verkenner, Files, Arke en Sigma" src="compare-speed.png" width="100%">

Een map met 100,000 bestanden opent in 101 ms als rustyfiles op de achtergrond draait (Instellingen › rustyfiles en Windows), en in 237 ms bij
een koude start van de app; Verkenner doet er 1.15 s over. rustyfiles was de snelste van alle bestandsbeheerders die we hebben gemeten,
Arke inbegrepen, bij elke map, zowel bij een koude start als op de achtergrond. De cijfers komen uit de snelheidstest die in de app
zit, Instellingen › Systeem › Diagnose, dus je kunt ze op je eigen pc controleren.

<details>
<summary><b>Alle metingen, en hoe ze zijn gedaan</b></summary>

#### Een map openen

De tijd vanaf het starten van de app tot de lijst van de map stilstaat, in een nieuw venster. Mediaan van drie runs na een opwarmronde;
de map en de programma's staan voor elke app al in de bestandscache van Windows. "Op de achtergrond": het proces van de app draaide al,
zoals rustyfiles, Arke en Files dat standaard doen (rustyfiles: Instellingen › rustyfiles en Windows › Op de achtergrond blijven draaien als het venster wordt gesloten). "Vanaf nul":
er draaide geen enkel proces van de app.

| Map | rustyfiles, op de achtergrond | rustyfiles, vanaf nul | Verkenner | [Files](https://files.community) (op de achtergrond) | [Arke](https://github.com/Koimsurai/Arke), op de achtergrond | Arke, vanaf nul | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Lege map | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1,000 bestanden | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10,000 bestanden | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 100,000 bestanden | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 2,000 afbeeldingen | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| Geheugen met 100,000 bestanden in de lijst | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) start in 346 ms; je kunt niet opgeven welke map het moet openen,
dus het heeft geen eigen rij. Gemeten op één machine (Ryzen 7 9800X3D, 32 GB, NVMe-SSD, Windows 11): rustyfiles 1.1.5, Files 4.3 en
Arke 0.12 op 2026-12-08; Verkenner (behalve de lege map), Explorer++ en Double Commander op 2026-12-02. Geheugen is de privéwerkset van het
eigen proces van het venster (het cijfer van Taakbeheer); bij apps met meerdere processen telt alleen dat ene mee.

#### Een map met 100,000 bestanden die steeds verandert

De map is open, één bestand is geselecteerd, en daarna worden 5 seconden lang ongeveer 1,000 bestanden
per seconde op de achtergrond hernoemd:

| | |
|---|--:|
| Van starten tot een ingelezen map (100,001 bestanden) | 315 ms |
| De lijst volgt de wijzigingen | elke ~750 ms |
| De map opnieuw inlezen (achtergrondthread) | ~70 ms |
| Werk op de UI-thread per bijwerking | 7–8 ms |
| Selectie en cursor | blijven op het geselecteerde bestand |

Frametijden terwijl dezelfde map 7.7 s lang omlaag en weer omhoog wordt gescrold, de selectie (en dus het
voorbeeldvenster) elke halve seconde verspringt en ongeveer 680 bestanden per seconde op de achtergrond
worden hernoemd, op een scherm van 200 Hz:

| | mediaan | p95 | p99 | slechtste |
|---|--:|--:|--:|--:|
| Kosten per frame op de UI-thread | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| Tijd tussen frames | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

2,182 frames in 7.7 s; één gat dat langer was dan een frame op 60 Hz. Meet het zelf met
`RUSTYFILES_TRACE_LIVE=1` en `RUST_LOG=warn,rf_app=info`, en log de frames met
`GPUI_FRAME_LOG=frames.tsv`.

#### Nieuw tabblad in een open venster

| Map | Tijd tot de lijst stilstaat |
|---|--:|
| 1,000 bestanden | ~48 ms |
| 10,000 bestanden | ~46 ms |
| 100,000 bestanden | ~129 ms |

Elk extra tabblad kost ongeveer 3 MB geheugen (1 tabblad: ~32 MB, 25 tabbladen: ~103 MB).

#### Zoeken op bestandsnaam

rustyfiles houdt een index van de namen op de lokale schijven bij en beantwoordt zoekopdrachten daaruit. Zoeken in alle
submappen van een gebruikersmap met 3.6 miljoen bestanden en mappen naar "rapor", gemeten tot de resultaten
op het scherm niet meer veranderden:

| | Tijd |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| Verkenner | 1.8 s (de snelste van 4 runs; de andere duurden 11–32 s) |

De index slaat elke verschillende naam één keer op: een schijf met 4.8 miljoen items maar 490 duizend
verschillende namen neemt 61 MB in. Een mapbewaker houdt de index actueel zolang rustyfiles draait; daartussen
zegt het wijzigingsjournaal van NTFS (gelezen zonder beheerdersrechten) welke mappen zijn veranderd, zodat bij het
starten alleen die opnieuw worden ingelezen: 0.2 s voor C: hier, waar alles doorlopen 30 s kost. App-gegevens, caches,
`node_modules` en `.git` worden overgeslagen (elk is toe te laten onder Instellingen › Zoeken › Zoeken in mappen); een zoekopdracht die daarbinnen begint, doorloopt de schijf:

| `*.dll` onder `C:\Windows` (342,492 items, 116,851 mappen, warme cache) | Tijd |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

Het zoekt op zes threads met achtergrondprioriteit, zodat de rest van de computer vlot blijft reageren, en
volgt geen junctions; daarom vindt het 454 dubbele minder.

#### Voorbeeld met Space (DirectLook)

| Bestand | Inhoud klaar, vanaf de toetsaanslag |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| Broncode, met syntaxiskleuring | 23–44 ms |
| 7z-archief (inhoud weergegeven) | 19–31 ms |
| MP3 (tags, songtekst) | 27–32 ms |
| H.264-video, 1080p | eerste frame na 146–185 ms |

#### Archieven

RAR lezen met [rarchive](https://github.com/gelenmedya/rarchive), onze eigen engine, tegenover de
officiële UnRAR (uitpakken en elke CRC controleren, archieven in de bestandscache):

| Archief | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB, woordenboek van 32 MB, 195 bestanden | 2.79 s | **0.28 s** (10×) |
| 400 MB solid | 0.95 s | **0.21 s** (4.5×) |
| 400 MB, 520 bestanden | 1.03 s | **0.063 s** (16×) |

#### Kopiëren

<img alt="Kopiëren: rustyfiles tegenover Verkenner, robocopy, FastCopy en TeraCopy" src="copy-speed.png" width="100%">

Van de ene NVMe-SSD naar de andere (C: naar E:), elk programma tot het meldt dat het klaar is, mediaan van drie:

| | rustyfiles | Verkenner / Files (engine van Windows) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10,000 kleine bestanden (40 MB) | **1.0 s** | 17.0 s | 3.0 s | 5.1 s | 5.3 s |
| 150 foto's en clips (3.3 GB) | **0.70 s** | 1.32 s | 1.11 s | 0.98 s | 3.02 s |
| Eén bestand van 4.3 GB | 1.53 s | 1.92 s | 1.73 s | **1.35 s** | 3.41 s |
| 10,000 kleine bestanden naar een SSD zonder DRAM (exFAT) | 3.9 s | 44.9 s | **3.6 s** | 32.5 s | 17.4 s |

Op een draaiende harde schijf (ook in een USB-behuizing) kopieert rustyfiles één bestand tegelijk, net als Verkenner.

#### Verwijderen en uitpakken

| | rustyfiles | Engine van Windows (Verkenner) |
|---|--:|--:|
| 20,000 bestanden (2.48 GB) naar de Prullenbak | **0.02 s** | 2.3 s |
| Een ZIP met 10,000 bestanden uitpakken | **3.2 s** | 26.2 s |

De Prullenbak-race is [die van Arke zelf](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 mappen met elk 1,000 bestanden,
gemeten vanaf de Delete-toets tot de map weg is. Arke 0.12 deed er op dezelfde bestanden 22 ms over (mediaan van drie; rustyfiles 19 ms).

De kopieerengine handelt naamconflicten zelf af
(vervangen, overslaan of beide behouden), kan pauzeren en hervatten, kan elke kopie byte voor byte controleren en kan de
snelheid begrenzen. Het testscript voor kopiëren is `crates/rf-win/examples/copybench.rs`.

Alle cijfers: één machine (Ryzen 7 9800X3D, 32 GB, NVMe-SSD, Windows 11), november en december 2026.

</details>

## Wat het doet

- **Bladeren.** Tabbladen die je naar een eigen venster kunt slepen, opgeslagen sessies, twee deelvensters, detail-, raster-, lijst-,
  kolom- en foto's-weergave, groeperen, een voorbeeldvenster, kleurlabels, de Boekenplank, netwerkshares, FTP en SFTP.
- **Bestanden.** Ongedaan maken en opnieuw uitvoeren, bulk hernoemen, mapgroottes op aanvraag, schijfgebruik met een treemap, het volledige
  contextmenu van Verkenner, slepen en neerzetten met elke andere app.
- **Archieven.** ZIP, 7z, RAR, tar en ISO openen als mappen; ZIP, 7z en tar kun je van binnen bewerken.
- **Cloud.** Met de invoegtoepassing hyperdrive openen Google Drive, OneDrive, Dropbox en de andere diensten die rclone
  kent als locaties in de zijbalk en in tabbladen, en hun kopieeracties verschijnen in het Statuscentrum.
- **Converteren.** Rechtsklikken › Converteren zet afbeeldingen, geluid, video, documenten, tabellen en archieven om naar
  andere indelingen.
- **Zoeken.** Een index van de namen op je schijven, en snel zoeken (<kbd>Alt</kbd>+<kbd>Space</kbd>) naar
  apps, bestanden, favorieten en de instellingen van Windows.
- **Windows.** Als je wilt de standaardbestandsbeheerder, ook voor <kbd>Win</kbd>+<kbd>E</kbd> en de vensters Openen en
  Opslaan van andere apps. De Dock, Start en het bureaublad, zelfs in plaats van Verkenner (die laatste manier, de shell-modus, is nog experimenteel).
- **49 talen**, volgens de taal van je systeem.

<details>
<summary><b>Alle functies in detail</b></summary>

**Bladeren.** Tabbladen die je kunt verslepen om de volgorde te wijzigen of naar een nieuw venster kunt trekken; een tabblad kun je
vastmaken en een naam geven. Sla de tabbladen van een venster, inclusief gesplitste deelvensters, op als een sessie met een naam
en open die later weer. Een nieuw tabblad opent Start of de map waarin je bent (Instellingen › Tabbladen en vensters). Twee deelvensters.
Detail-, raster-, lijst- en kolomweergave (de lijst kan kolom voor kolom worden gevuld, zoals in Verkenner), een foto's-weergave
die afbeeldingen in hun eigen verhouding neerlegt (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), compacte items zoals de
compacte weergave van Verkenner, groeperen, een voorbeeldvenster, zoeken, kleurlabels, de Boekenplank, bibliotheken, netwerkshares,
FTP en SFTP (de mappen van een server openen in een tabblad). De detailweergave kan op meerdere kolommen sorteren:
<kbd>Shift</kbd>+klik op een tweede kolomkop. Miniaturen worden op schijf bewaard, zodat een map de tweede keer sneller opent
(Instellingen › Systeem › Prestaties). Een kolom met Git-status. Mapgroottes op aanvraag: klik op "Grootte berekenen"; ze worden onthouden
na een herstart en kunnen de grootte op schijf tonen. "Schijfgebruik tonen" op een map of schijf laat zien wat de ruimte inneemt,
grootste eerst, naast een treemap waar je doorheen kunt klikken, en vindt bestanden met dezelfde inhoud, zodat de extra kopieën
naar de Prullenbak kunnen en van elk er één overblijft. Virtuele mappen zoals Bibliotheken en Galerie openen in rustyfiles, en
apparaten die Windows onder Deze pc toont (telefoons via USB of Telefoonkoppeling) staan onder Apparaten op de Start-pagina.
Cloudmappen die Windows kent (OneDrive, Proton Drive, Dropbox, MEGA en andere) staan in de zijbalk.

**Bestanden.** Ongedaan maken en opnieuw uitvoeren voor hernoemen, kopiëren, verplaatsen, verwijderen naar de Prullenbak en het
platslaan van mappen. Bulk hernoemen. Dupliceren, kopiëren of verplaatsen naar het andere deelvenster, en gekopieerde tekst of een
afbeelding als nieuw bestand plakken. De mappen van de twee deelvensters vergelijken (<kbd>Shift</kbd>+<kbd>F2</kbd>): wat in de
andere map ontbreekt, nieuwer of ouder is of een andere grootte heeft, wordt gemarkeerd, "Selecteer wat verschilt" selecteert wat
je moet kopiëren, en "Ook de inhoud van de deelvensters vergelijken" leest de bestanden die nog gelijk lijken. Tijden die twee
seconden schelen, tellen als gelijk (FAT bewaart ze op twee seconden nauwkeurig), maar een FAT- of exFAT-schijf kan de lokale tijd
opslaan: bestanden die daarheen zijn gekopieerd vóór een wisseling van zomer- of wintertijd kunnen dan een uur nieuwer of ouder
lijken. Het volledige contextmenu van Verkenner met Kopiëren naar, slepen en neerzetten met Verkenner, het bureaublad, browsers en
Outlook, en neerzetdoelen op tabbladen, vastgemaakte mappen, mappen en programma's. Stuur bestanden naar je andere computers met
[Ferry](#ferry), en download met [HyperDownload](#hyperdownload).

**Archieven.** ZIP, 7z, RAR, de tar-familie en ISO openen als mappen, ook ZIP, 7z en RAR met een wachtwoord. Toevoegen, verwijderen
en hernoemen binnen ZIP, 7z en tar. ZIP, 7z en tar.zst maken op alle cores. Het lezen gebeurt door
[rarchive](https://github.com/gelenmedya/rarchive), onze eigen engine in pure Rust (ook
[op crates.io](https://crates.io/crates/rarchive)): die pakt een WinRAR-archief van 1.3 GB tien keer sneller uit dan UnRAR.

**Converteren.** Rechtsklikken › Converteren schrijft afbeeldingen (JPEG, PNG, WebP, AVIF, GIF, ICO, JPEG XL, SVG
en camera-RAW als invoer), geluid (MP3, AAC, FLAC, WAV, AIFF, OGG, Opus als invoer), video (MP4, alleen het geluid, een
geanimeerde GIF, een frame als afbeelding), documenten (Markdown, HTML en tekst naar PDF en DOCX; DOCX, ODT en EPUB naar PDF, tekst, Markdown en HTML; afbeeldingen in één PDF, PDF-pagina's naar afbeeldingen), tabellen (CSV, TSV, XLSX, ODS, JSON, HTML, Markdown) en archieven
(naar ZIP, 7z of tar.zst) als andere indelingen, naast de originelen. De code is van onszelf; voor AAC en video
gebruikt het de encoders van Windows zelf. Een middelklik op een bestand opent een ring met de indelingen waarin het kan
veranderen; <kbd>Shift</kbd>+klik vraagt naar de opties van de indeling (kwaliteit, bitrate enzovoort) en kan die als
standaard bewaren. `rustyfiles convert <files> --to <format>` doet hetzelfde vanuit een terminal.

**Windows.** Als je wilt de standaardbestandsbeheerder: mappen, <kbd>Win</kbd>+<kbd>E</kbd>, Deze pc
en de Prullenbak openen in rustyfiles. Als je wilt openen ook de vensters Openen, Opslaan en Map selecteren van andere apps
in rustyfiles (Instellingen › rustyfiles en Windows), en een speld daar bewaart voor elke app een startmap. Afbeeldingen en video's
die je in Foto's of een andere Store-app opent, komen met hun map mee, zodat Vorige en Volgende daar werken. De paden
`/select,` en `shell:` van Verkenner werken. Mica, donkere modus en de accentkleur van het systeem. Als een game of een
render de GPU volledig bezet, verhuist het tekenen zonder flikkering naar de CPU en weer terug. Instellingen heeft dertien categorieën, en Snelle installatie op Start noemt wat het meeste uit rustyfiles haalt, elk op één klik afstand.
Schermlezers lezen de bestandslijst, de tabbladen, de zijbalk, de werkbalk en het venster Openen en Opslaan.

**Opdrachten in de adresbalk.** Net als in Verkenner: druk op <kbd>Ctrl</kbd>+<kbd>L</kbd>, typ `cmd`,
`powershell`, `wt` of `code .` en druk op <kbd>Enter</kbd>. De tekst wordt eerst als een plek gelezen (een
pad, een schijf, `%VAR%`, `shell:`); een map of bestand met die naam in de geopende map wint altijd.
Alleen als zo'n plek niet bestaat, wordt het eerste woord als programma opgezocht, zoals in het venster Uitvoeren,
en gestart in de geopende map. Er wordt niets gestart vanuit een automatische aanvulling, en er worden geen
beheerdersrechten gevraagd. Met een schakelaar onder Instellingen › Vormgeving › Werkbalk en adresbalk zet je het uit.

**Ordenen.** Regels voor een map: voorwaarden op naam, extensie, soort, grootte en leeftijd, en één actie
(verplaatsen, verplaatsen naar een map die uit een sjabloon wordt opgebouwd, hernoemen, of de Prullenbak). Een
handmatige run toont elke stap in een voorbeeld en verplaatst niets voordat je op Toepassen klikt, en een run kun je
ongedaan maken. Niets wordt definitief verwijderd en niets wordt overschreven. Regels die vanzelf draaien, staan
standaard uit.

**Zoeken.** Snel zoeken (<kbd>Alt</kbd>+<kbd>Space</kbd>) vindt apps, bestanden en mappen, favorieten uit je
browser en de instellingenpagina's van Windows. Wat je vaak opent staat vooraan, en wat je eerder koos bij
dezelfde letters is de eerste rij.

**Talen.** 49 stuks, volgens de weergavetaal van het systeem (of kies er een in Instellingen › Systeem). De interface is geschreven in het Turks en het Engels; de andere talen zijn begonnen met de
formuleringen van de Files-community en zijn vanaf daar machinaal vertaald. Namen en tekst van rechts naar
links worden van rechts naar links gelezen (dank aan @ialhabbal); in het Arabisch, Hebreeuws en Perzisch worden ook de vensters gespiegeld, behalve de eilanden van de Dock, en je kunt de kant zelf kiezen.
Verbeteringen zijn welkom: elke taal is één JSON-bestand in `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles toont een map met achtergronden van Windows in de rasterweergave, waarvan er één is geselecteerd en rechts in het voorbeeldvenster staat, op de HyperGlass-achtergrond" src="grid.png" width="100%">

## DirectLook

Selecteer een bestand en druk op <kbd>Space</kbd>: video en audio met een eigen speler, afbeeldingen, tekst en
code, de inhoud van archieven, en een kaart met gegevens voor al het andere. Met de pijltoetsen loop je door de
map terwijl het open blijft; selecteer twee bestanden en druk op <kbd>Space</kbd> om ze te vergelijken. Tekst kun je
selecteren en kopiëren. Het draait als een eigen programma, zodat een zware video de bestandsbeheerder nooit belast,
en als je het aanzet werkt het ook in Verkenner en op het bureaublad (Instellingen › Voorbeelden).

## Ferry

Stuur bestanden en mappen naar rustyfiles op je andere computers in hetzelfde netwerk, zoals AirDrop dat
doet: rechtsklikken › **Verzenden met Ferry**. Staat uit tot je het aanzet in Instellingen › Invoegtoepassingen › Ferry.

<img alt="Instellingen › Ferry met twee apparaten in de buurt, een gekoppelde Windows-pc met de gemeten snelheid en een MacBook met een geschatte snelheid; een Windows-melding vraagt of je bestanden van de MacBook wilt accepteren, en de statusbalk toont een overdracht op 61 procent" src="ferry.png" width="100%">

<sub>Een tekening van Instellingen › Ferry met verzonnen apparaten, in de woorden en indeling van de app zelf.</sub>

<details>
<summary><b>Hoe Ferry werkt</b></summary>

- Van begin tot eind versleuteld (QUIC met TLS 1.3), rechtstreeks van apparaat naar apparaat: geen server, geen account,
  niets verlaat je netwerk.
- Koppel je apparaten zoals je Bluetooth koppelt: beide tonen dezelfde code van zes cijfers. Bestanden van een gekoppeld
  apparaat kunnen zonder vragen binnenkomen; bij al het andere wordt het eerst gevraagd, in een melding.
- Je kiest zelf wie je computer kan zien: niemand, je gekoppelde apparaten (standaard), of iedereen gedurende
  tien minuten. Zolang Instellingen › Ferry open is, kan iedereen hem zien, zodat een nieuw apparaat hem kan vinden.
- Een afgebroken overdracht gaat verder waar hij stopte, en elk bestand wordt gecontroleerd voordat het zijn naam
  krijgt. Ontvangen bestanden worden als gedownload gemarkeerd, zodat SmartScreen vraagt voordat een programma
  daartussen wordt uitgevoerd.
- Elk apparaat toont een geschatte snelheid, en **Snelheid testen** meet die in een paar seconden in beide richtingen.
- De macOS-app spreekt hetzelfde protocol, beschreven in [docs/nearby-protocol.md](../nearby-protocol.md).
  Windows Firewall kan iets over Ferry vragen: sta het toe voor privénetwerken.

</details>

## HyperDownload

De eigen downloadmanager van rustyfiles, een invoegtoepassing: Instellingen › Invoegtoepassingen › HyperDownload › **Installeren**. Eén
bestand over veel verbindingen tegelijk, pauzeren en hervatten waar het stopte, torrents en magnetlinks,
een pagina Downloads, en video's die in DirectLook afspelen voordat ze klaar zijn. Het is een apart
programma ([broncode](https://github.com/gelenmedya/hyperdownload), MIT), dat alleen wordt gedownload als je op
Installeren klikt, eerst tegen zijn SHA-256 wordt gecontroleerd en op elk moment te verwijderen is.

## Invoegtoepassingen

Onder Instellingen › Invoegtoepassingen staat er meer, op dezelfde manier te installeren. Door ons gemaakt (MIT):

- **hyperdrive**: cloudmappen via rclone, Google Drive, OneDrive, Dropbox en de rest
  ([broncode](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: schermfragmenten die je van aantekeningen voorziet voordat je ze kopieert (pijlen, vormen, tekst, nummers, vervagen,
  spotlight, bijsnijden) en korte GIF's ([broncode](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: een taakbeheerder waarvan het venster nooit vastloopt, en die de Dock kan openen in plaats van
  Taakbeheer van Windows ([broncode](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: een toonregeling voor heel Windows, met lage tonen, hoge tonen, breedte en een parametrische curve
  ([broncode](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: een GPU-terminal voor Windows, experimenteel ([broncode](https://github.com/gelenmedya/inalterm)).

Invoegtoepassingen van de community staan ernaast, elk gemarkeerd als Community, met de broncode. De pagina
is een winkel: een lijst waarvan de rijen openklappen voor details, met een onderdeel Thema's dat een kleurthema
installeert en toepast.

## Op Windows: HyperGlass (alleen GPU), de Dock en het bureaublad

Staan standaard uit, elk met een eigen schakelaar. De Dock en het bureaublad zijn niet meer experimenteel; de shell-modus, hieronder, nog wel. Meld alsjeblieft wat je tegenkomt. Bij drie van de vier manieren om rustyfiles te draaien (Instellingen › rustyfiles en Windows › Hoe rustyfiles werkt) blijft Verkenner eronder draaien en wordt er niets van Windows op de schijf verwijderd of vervangen. De
vierde, rustyfiles als de shell van Windows (experimenteel), start bij het aanmelden geen Verkenner; een kleine bewaker geeft Verkenner
terug als er iets misgaat, en bij het verwijderen wordt alles teruggezet.

<img alt="Een bureaublad met de rustyfiles-Dock onderaan (drie eilanden: Start en zoeken, de vastgemaakte en actieve apps, het systeemvak en de klok), links het geopende Start-paneel van de Dock met vastgemaakte apps en recente bestanden, in het midden HyperSearch met de apps die bij adobe zijn gevonden, en rechts het bedieningscentrum met wifi, Bluetooth, ethernet, het nummer dat speelt, volume en helderheid" src="shell.png" width="100%">

<sub>Start, HyperSearch en het bedieningscentrum, samengesteld uit drie schermafbeeldingen van hetzelfde bureaublad (ze gaan niet allemaal tegelijk open).</sub>

<details>
<summary><b>Wat elk onderdeel doet</b></summary>

- **HyperGlass** (Instellingen › Vormgeving › Glas en transparantie) is een vijfde achtergrond: de achtergrond van het venster is glas dat
  buigt en matteert wat erachter ligt. Alleen GPU: met de CPU-renderer, of op een grafische kaart zonder
  Direct3D 11, wordt in plaats daarvan Acrylic gebruikt.
- **De Dock** (Instellingen › Dock en bureaublad, één schakelaar) zet onderaan elk scherm (of aan een andere rand, als je dat wilt) drie glazen eilanden
  in plaats van de taakbalk van Windows: een eigen Start-paneel en zoekfunctie, de actieve en vastgemaakte apps met
  venstervoorbeelden, de pictogrammen van het systeemvak, een bedieningscentrum en een meldingenpaneel. Zolang hij aan
  staat, opent een tik op de Windows-toets de Start van de Dock en opent <kbd>Alt</kbd>+<kbd>Tab</kbd> zijn eigen
  vensterwisselaar. Zet de Dock uit en die van Windows zelf zijn terug.
- **Het bureaublad**, getekend door rustyfiles, komt met de Dock mee: je achtergrond en pictogrammen, met een optie
  voor afgeronde hoeken.
- **Dockstijl** (Instellingen › Dock en bureaublad › Look van het Dock): losse eilanden of één balk, en de apps kunnen direct naast
  Start en zoeken staan.
- **HyperIsland** (Instellingen › Dock en bureaublad › Apps, standaard uit): boven het middelste eiland verschijnt een capsule om te
  laten zien wat er net is veranderd: het volume, de helderheid, het nummer dat begon (met een zoekbalk), een
  headset, de oplader, de toetsenbordtaal, een USB-station dat veilig kan worden verwijderd, en lange
  kopieeracties, verplaatsingen en downloads met hun voortgang.
- **Emojipaneel en klembordgeschiedenis.** <kbd>Win</kbd>+<kbd>.</kbd> opent ons eigen paneel met emoji,
  kaomoji en symbolen, met zoeken in je eigen taal, in je thema en venstermateriaal. In de shellmodus
  toont <kbd>Win</kbd>+<kbd>V</kbd> de klembordgeschiedenis, met een kleine afbeelding van elke gekopieerde
  afbeelding. Zet ze aan in Instellingen › Toetsenbord en muis › Sneltoetsen overal.
- **Als shell.** Zonder Verkenner werken <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd> en
  <kbd>Win</kbd>+<kbd>Space</kbd>, gaat Windows Instellingen open, en maak je een schermfragment met
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, de knop in het bedieningscentrum of `rustyfiles --snip`; de
  melding daarvan kan de tekst uit de afbeelding kopiëren, gelezen door de eigen OCR van Windows.
- **HyperMouse** (standaard uit): de aanwijzer krijgt bewegingsonscherpte, en hij wordt groter
  als je met de muis schudt. De bewegingsonscherpte is geïnspireerd op een idee van [zox](https://github.com/Tcpzox).
- **Helderheid voor elk scherm.** Windows heeft alleen een schuifregelaar voor het eigen scherm van een laptop; het
  bedieningscentrum van de Dock heeft er een voor elk scherm. Externe schermen worden ingesteld via DDC/CI, dat bijna elke
  desktopmonitor van de laatste vijftien jaar ondersteunt via DisplayPort, HDMI en DVI. Heeft een scherm geen
  schuifregelaar, controleer dan of DDC/CI aan staat in het menu van het scherm zelf; sommige docks, KVM-switches en
  adapters geven het niet door.

</details>

## macOS (bèta)

Dezelfde bestandsbeheerder, native getekend met AppKit en Liquid Glass bovenop dezelfde Rust-kern: tabbladen,
twee deelvensters, alle weergaven, Quick Look met <kbd>Space</kbd>, archieven als mappen, bulk hernoemen, schijfgebruik,
de Boekenplank, kleurlabels, Git-status, Verbinden met server, Ferry en dezelfde 49 talen. De Dock, het
bureaublad, HyperSearch en DirectLook blijven voorlopig op Windows, en de Mac-versie van HyperDownload volgt in
een eigen release. Macs met Apple silicon en Intel met macOS 26 (Tahoe). De app werkt zichzelf bij, net als de Windows-app.

<a id="linux-beta"></a>

## Linux (bèta)

De bestandsbeheerder op Linux, uit dezelfde code: tabbladen, twee deelvensters, de weergaven, archieven als mappen,
DirectLook met <kbd>Space</kbd>, zoeken en Freedesktop-pictogramthema's, op Wayland en X11. Bij elke release horen
pakketten voor x86-64 en ARM: een .deb (Debian, Ubuntu), een .rpm (Fedora, openSUSE) en een
AppImage voor de rest, op de pagina [Releases](https://github.com/gelenmedya/rustyfiles/releases). De
Dock, het bureaublad en de andere shell-onderdelen zijn er alleen voor Windows. Tot nu toe bekend: op sommige grafische
chips van Intel verschijnt de tekst als witte vierkantjes ([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)).
Meldingen zijn welkom in het kanaal #linux-beta op [Discord](https://discord.gg/rustyfiles) of als issue.

<a id="install"></a>

## Installeren

> **Download rustyfiles alleen uit de Releases van deze repository, van [rustyfiles.com](https://rustyfiles.com), via Scoop, Homebrew of [SourceForge](https://sourceforge.net/projects/rustyfiles/).** rustyfiles.org en andere sites die erop lijken zijn niet van ons: rustyfiles.org levert een kopie met een verborgen cryptominer ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [Download rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(ongeveer 50 MB) en open het. Zegt Windows "Uw pc is door Windows beschermd", klik dan op **Meer informatie** en daarna op
**Toch uitvoeren**: het installatieprogramma is nog niet ondertekend, en elke release wordt gescand op
[VirusTotal](https://www.virustotal.com) (de rapporten staan als link onderaan de release-opmerkingen).
rustyfiles gaat vanzelf open en staat in je menu Start. Geen beheerderswachtwoord nodig; updates worden stil
op de achtergrond geïnstalleerd.

**macOS (bèta).** [Download rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg),
open het en sleep rustyfiles naar Apps. Het is door Apple ondertekend en genotariseerd, dus het opent zoals elke
andere Mac-app.
Of met [Homebrew](https://brew.sh), uit de eigen [tap](https://github.com/gelenmedya/homebrew-rustyfiles):

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, portable, ARM64, standaardbestandsbeheerder, verwijderen</b></summary>

**Met [Scoop](https://scoop.sh):**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**Portable of ARM64:** een portable zip en een installatieprogramma voor ARM64 (`rustyfiles-win-arm64-Setup.exe`) staan
op de pagina [Releases](https://github.com/gelenmedya/rustyfiles/releases). Windows 11 wordt aangeraden; rustyfiles
draait ook op Windows 10, waar het minder wordt getest en een paar uiterlijke kenmerken van Windows 11 (zoals Mica) door een eenvoudig uiterlijk worden vervangen.
De Linux-pakketten (.deb, .rpm en AppImage, voor x86-64 en ARM) staan op dezelfde pagina: zie [Linux (bèta)](#linux-beta).

**Mappen en <kbd>Win</kbd>+<kbd>E</kbd> in rustyfiles:** zet Instellingen › rustyfiles en Windows › **Mappen, Win+E en Verkenner openen in rustyfiles** aan. Je kunt het op elk moment weer uitzetten.

**Verwijderen** doe je zoals bij elke app, via Windows Instellingen › Apps. Alles wat rustyfiles heeft veranderd, gaat terug naar
Verkenner.

**Lopen de vensters Openen/Opslaan in andere apps vast of werken ze niet** nadat de bestanden van rustyfiles zijn verwijderd
zonder de installatie ongedaan te maken (een virusscanner, een kapotte update)? rustyfiles opnieuw starten lost dat op. Start het
niet meer, dan geeft deze PowerShell-opdracht elke app het eigen venster van Windows terug:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**Gaat er geen enkele map meer open** ("Windows kan het opgegeven apparaat, pad of bestand niet openen") nadat een
virusscanner de bestanden van rustyfiles heeft verwijderd? De registervermelding die mappen naar rustyfiles stuurt, staat er nog en
wijst naar een programma dat weg is. Open PowerShell (Win+R, `powershell`) en geef de mappen terug aan
Verkenner:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
if ((Get-ItemProperty "HKCU:\Software\Classes\Directory\shell\open\command" -ErrorAction SilentlyContinue)."(default)" -like "*rustyfiles*") {
    Remove-Item -Recurse "HKCU:\Software\Classes\Directory\shell\open"
    reg delete "HKCU\Software\Classes\Directory\shell" /ve /f
}
```

</details>

<details>
<summary><b>Zelf bouwen vanuit de broncode</b></summary>

Je hebt [Rust](https://rustup.rs) 1.100 of nieuwer nodig en de Visual Studio Build Tools met de
workload "Desktop development with C++" (één afhankelijkheid, zstd, compileert C-code).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles` start het zonder te installeren. De macOS-app staat in `macos/` en
`crates/rf-mac`, buiten de Windows-workspace.

</details>

**Vragen of ideeën?** Kom even langs op [Discord](https://discord.gg/rustyfiles), of bezoek
[rustyfiles.com](https://rustyfiles.com).

## Onder de motorkap

<details>
<summary><b>Toetsenbord</b></summary>

| Toetsen | Actie |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Nieuw tabblad, tabblad sluiten, gesloten tabblad heropenen |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> of <kbd>Alt</kbd>+<kbd>D</kbd> | Adresbalk |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Zoeken (<kbd>Enter</kbd> zoekt ook in submappen) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> of <kbd>F1</kbd> | Opdrachtenpalet |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | Een bezochte map zoeken, een tabblad zoeken |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Details, raster, kolommen, kaarten, lijst, foto's |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | Twee deelvensters, van deelvenster wisselen |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | Kopiëren, verplaatsen naar het andere deelvenster |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | De twee deelvensters vergelijken |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | Dupliceren |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | Voorbeeldvenster, zijbalk |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | Naam wijzigen (bulk hernoemen als er meerdere items geselecteerd zijn) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Ongedaan maken, opnieuw uitvoeren |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Verborgen items tonen |

Elke sneltoets kun je wijzigen in Instellingen › Toetsenbord en muis: klik op een opdracht en druk dan op de nieuwe toetsen.

</details>

<details>
<summary><b>Opbouw van het project</b></summary>

| Crate | Wat erin zit |
|---|---|
| `crates/rf-app` | De Windows-interface en haar twee programma's: `rustyfiles` en `directlook` (`src/look/`) |
| `crates/rf-win` | Integratie met Windows en de shell, de engine voor bestandsbewerkingen |
| `crates/rf-core` | Het model dat beide platforms delen: locaties, geschiedenis, items, indelingen |
| `crates/rf-archive` | Bewerkingen op archieven: bladeren, uitpakken, maken, bewerken |
| `crates/rf-nearby` | Ferry, gedeeld met de macOS-app |
| `crates/rf-convert` | De kern van de converter: wat waarin verandert, en het schrijven |
| `crates/rf-launcher` | De kleine `rustyfiles.exe` die het installatieprogramma naast de app zet |
| `crates/rf-linux` | De Linux-port, nog in ontwikkeling |
| `crates/rf-player` | De video- en audiospeler van DirectLook |
| `crates/rustdecoder` | Onze eigen video-engine, nog in ontwikkeling: MP4/MOV en MKV/WebM; H.264, HEVC, VP9 en AV1 gedecodeerd op de grafische kaart via D3D11 Video, in de tests bit-exact met ffmpeg / dav1d; ProRes en DNxHR op de CPU; audio en A/V-synchronisatie ([ontwerp](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | De macOS-app (AppKit) en de brug naar de Rust-kern |

De Windows-interface is gebouwd met [GPUI](https://gpui.rs), het framework achter de editor Zed. We gebruiken het via onze eigen fork; wat die toevoegt staat in de FORK.md ervan: [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>Omgevingsvariabelen</b></summary>

| Variabele | Effect |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu` of `auto` | Afdwingen waar het venster wordt getekend |
| `RUSTYFILES_CONFIG_DIR` = map | Instellingen in een andere map bewaren (portable gebruik) |
| `RUSTYFILES_MULTI_INSTANCE=1` | Meerdere kopieën tegelijk toestaan (tests) |
| `GPUI_FRAME_LOG` = bestand | Frametijden in dat bestand loggen |
| `RUSTYFILES_LOOK_TRACE=1` | De tijden van DirectLook naar stderr loggen |
| `RUSTYFILES_MUTE=1` | DirectLook speelt zonder geluid af (tests) |

De instellingen worden opgeslagen in `%APPDATA%\rustyfiles\settings.toml`, die van DirectLook in `directlook.toml`
ernaast.

</details>

<details>
<summary><b>Hoe het wordt gemaakt</b></summary>

rustyfiles wordt geschreven met AI-programmeertools, en dat is geen geheim. Eén ontwikkelaar beslist wat er wordt
gebouwd en hoe het zich moet gedragen, probeert elke wijziging op een echte pc (twee schermen, dagelijks werk) en
wijst af wat niet standhoudt. De AI schrijft veel van de code; ze beslist niet wat er wordt uitgebracht.

Wat dat eerlijk houdt:

- **Tests.** Meer dan 4,000 geautomatiseerde tests draaien voordat een wijziging wordt gepusht.
- **Metingen.** De snelheidscijfers komen uit een test die in de app is ingebouwd (Instellingen › Systeem › Diagnose),
  dus iedereen kan ze op de eigen computer controleren.
- **Meldingen.** Bugs komen van de mensen die het gebruiken. Elk issue krijgt antwoord, de oplossing wordt openlijk
  gemaakt, en de melder wordt gevraagd die te proberen voordat het issue wordt gesloten.
- **De code.** Alles staat hier onder de MIT-licentie, om te lezen en te beoordelen.

Waarom Rust: een bestandsbeheerder moet snel blijven met 100,000 bestanden in een map en mag nooit iemands gegevens
verliezen. Rust geeft snelheid zonder garbage collector en sluit hele soorten crashes uit voordat ze worden
uitgebracht. rustyfiles is een nieuwe app die helemaal opnieuw is geschreven, geen herschrijving van Verkenner; het
draait naast Verkenner en verandert niets van Windows op de schijf.

</details>

## Stand van zaken

rustyfiles is jong, en de maker gebruikt het elke dag in plaats van Verkenner. De macOS-app is een eerste
bèta op dezelfde kern, en op main groeit een Linux-port. Bugmeldingen en pull requests zijn welkom.

## In de pers

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, december 2026
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, december 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, december 2026
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, december 2026

## Vermeld op

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), als alternatief voor Verkenner
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), in het onderdeel Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), in het onderdeel File manager
- [Scoop](https://scoop.sh), vanuit de eigen bucket (zie [Installeren](#install))
- [Homebrew](https://brew.sh), vanuit de eigen tap (zie [Installeren](#install))

## Bijdragers

Meer dan honderd mensen hebben code naar rustyfiles gestuurd. Degenen die tot nu toe het meest hebben gedaan: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

Zij vonden beveiligingsproblemen en meldden die vertrouwelijk, zodat ze konden worden opgelost voordat iemand anders ervan wist: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

Iedereen die een issue opende, een bèta testte of iemand op Discord antwoordde, hoort hier ook bij. De volledige lijst staat op [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## Supporters

rustyfiles is gratis en blijft gratis. Deze mensen steunen het werk eraan via [GitHub Sponsors](https://github.com/sponsors/gelenmedya) en [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Bedankt!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## Met dank aan

rustyfiles bouwt voort op het werk van anderen en heeft onderweg veel ideeën geleend.

[Files](https://github.com/files-community/Files) liet zien wat een moderne bestandsbeheerder voor Windows kan
zijn. De functies ervan waren onze checklist, de instellingen en indeling hebben die van ons gevormd, en de manier waarop het
Verkenner vervangt als standaardbestandsbeheerder wees ons de weg. Dank aan de Files-community.

[GPUI](https://gpui.rs), het UI-framework van de editor [Zed](https://github.com/zed-industries/zed),
tekent elke pixel van rustyfiles op Windows op de GPU en maakt een venster dat zo snel is mogelijk. Dank aan
het Zed-team dat het heeft gebouwd en gedeeld, en aan [Longbridge](https://github.com/longbridge)
voor de componenten die we in eerdere versies gebruikten.

DirectLook volgt het idee van Quick Look van macOS, en van [QuickLook](https://github.com/QL-Win/QuickLook)
van Paddy Xu, dat het als eerste naar Windows bracht. rarchive heeft de RAR-indeling geleerd uit de broncode van
UnRAR van Alexander Roshal.

Gebouwd met [windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(installatie en updates), [Lucide](https://lucide.dev)-pictogrammen, [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify) en nog veel meer crates. De afbeeldingen gebruiken
[Bricolage Grotesque](https://github.com/ateliertriay/bricolage) van Atelier Triay,
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans) en
[Doto](https://fonts.google.com/specimen/Doto). Het ingebouwde interfacelettertype Inal Sans is
[Cal Sans UI](https://github.com/calcom/sans-ui) van Mark Davis, hernoemd en gehint (SIL OFL 1.1, in
`crates/rf-app/assets/fonts`).

## Beleid voor codeondertekening

Gratis codeondertekening geleverd door [SignPath.io](https://about.signpath.io), certificaat van [SignPath Foundation](https://signpath.org).

Alleen bestanden die door de releaseworkflow in GitHub Actions uit deze repository zijn gebouwd, worden ondertekend, en elke release
wordt vóór het ondertekenen met de hand goedgekeurd. Programma's uit andere projecten die met rustyfiles worden meegeleverd, worden niet door ons ondertekend.

- Committers en reviewers: [gelenmedya](https://github.com/gelenmedya). Pull requests van andere bijdragers worden door hen
  beoordeeld voordat ze worden samengevoegd.
- Goedkeurders: [gelenmedya](https://github.com/gelenmedya).

Privacy: rustyfiles heeft geen telemetrie. Dit programma draagt geen informatie over aan andere netwerksystemen, tenzij de gebruiker
of degene die het installeert of beheert daar uitdrukkelijk om vraagt. De verbindingen die het kan maken, en hoe je ze uitzet, staan
in het [privacybeleid](../../PRIVACY.md).

## Licentie

MIT, zie [LICENSE](../../LICENSE). De GPUI-fork behoudt de Apache-2.0-licentie van Zed in een eigen repository.
