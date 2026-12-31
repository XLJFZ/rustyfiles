<p align="center">
  <b>Italiano</b> ·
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
  <a href="README.pl.md">Polski</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.nl.md">Nederlands</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>Questa è una traduzione; fa fede il <a href="../../README.md">README</a> in inglese.</sub></p>

<img alt="rustyfiles: un gestore di file per Windows e macOS che non si blocca mai. Scritto in Rust. Raffigurato come una finestra di rustyfiles su una cartella di 100,000 file, aperta in 105 ms" src="cover.png" width="100%">

<p align="center">
  <b>Un gestore di file che non aspetta mai il disco.</b><br>
  Schede, doppio riquadro, archivi che si aprono come cartelle e un'anteprima con <kbd>Space</kbd>.<br>
  Scritto da zero in Rust, per Windows e ora anche per macOS.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0.1 s</h3>per aprire una cartella di 100,000 file<br><sub>Esplora file: 1.15 s</sub></td>
    <td align="center" width="25%"><h3>17×</h3>più veloce nel copiare 10,000 file piccoli<br><sub>1.0 s, Esplora file: 17 s</sub></td>
    <td align="center" width="25%"><h3>0.02 s</h3>per spostare 20,000 file nel Cestino<br><sub>Motore di Windows: 2.3 s</sub></td>
    <td align="center" width="25%"><h3>10×</h3>più veloce sui RAR dell'UnRAR ufficiale<br><sub>il nostro motore, rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Ultima versione" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="Download effettuati" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 e ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 su Apple silicon e Intel, beta" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 e ARM, beta" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Ogni versione viene analizzata su VirusTotal: i rapporti sono collegati in fondo alle note di rilascio" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="Licenza MIT" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Scarica per Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="Scarica per macOS (beta)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux (beta)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="Scarica da SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="Sito web" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Entra nel Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Sponsorizza su GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Offrimi un caffè" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Realizzato da una sola persona. Se rustyfiles diventa il tuo gestore di file di tutti i giorni, valuta di sostenerlo.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender e alcuni altri antivirus possono segnalare il download come un trojan (per esempio "Trojan:Win32/Wacatac.B!ml").
> È un falso positivo.** È una stima fatta con il machine learning sul piccolo programma di avvio che l'installer (Velopack) mette
> accanto all'app. Dalla 1.1.6 quel programma di avvio è il nostro, compilato da questo repository (`crates/rf-launcher`), nell'installer,
> nello zip portable e in ogni copia aggiornata. Stiamo ancora aspettando un certificato di firma del codice da SignPath Foundation per
> firmare ogni versione. I file sono stati segnalati a Microsoft. Dettagli e aggiornamenti in [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). Se Defender o il browser rimuovono il download, prova il [mirror su SourceForge](https://sourceforge.net/projects/rustyfiles/): diverse persone riferiscono che da lì la stessa versione si scarica senza l'avviso.

> [!IMPORTANT]
> **Scarica rustyfiles solo dalle [Releases](https://github.com/gelenmedya/rustyfiles/releases) di questo repository, da
> [rustyfiles.com](https://rustyfiles.com) (che rimanda qui), dal suo [bucket Scoop](https://github.com/gelenmedya/scoop-rustyfiles) o dal suo [mirror su SourceForge](https://sourceforge.net/projects/rustyfiles/).**
> Le copie installate si aggiornano da sole dalle Releases. Siti come rustyfiles.org e le copie di questo repository sotto altri account
> non sono miei, e il download offerto da rustyfiles.org non era il nostro file. Nessuno di rustyfiles ti chiederà mai di incollare un comando
> in PowerShell o nella finestra Esegui per installarlo o ripararlo: un commento o un messaggio che lo fa è malware. GitHub mostra lo SHA-256
> di ogni file di una versione accanto al file, e le note di ogni versione terminano con le analisi di VirusTotal.
> rustyfiles non ha gruppi né canali su Telegram: chi offre lì una "beta" non siamo noi. Fuori da GitHub ci trovi su [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/) e [YouTube](https://www.youtube.com/@rustyfilesapp).

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles su Trendshift: repository del giorno" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles su Trendshift: repository Rust del giorno" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Non aspetta mai il disco</b><br>
      Elenco dei file, icone, miniature, menu contestuale e ogni copia girano fuori dal thread della finestra.
      Una cartella di rete lenta o una cartella con 100,000 file non possono bloccarla.
    </td>
    <td width="33%" valign="top">
      <b>Il lavoro di Esplora file, fatto più in fretta</b><br>
      Schede, doppio riquadro, archivi come cartelle, un indice dei nomi per la ricerca istantanea, rinomina in blocco, annulla,
      e un proprio motore di copia: 17 volte più veloce di Esplora file sui file piccoli.
    </td>
    <td width="33%" valign="top">
      <b>Gratuito e tuo</b><br>
      Nessun account, nessuna pubblicità, niente viene inviato da nessuna parte. Licenza MIT, ogni riga è qui da leggere.
      Gli aggiornamenti si installano in silenzio in background.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles che mostra una cartella Projects nella vista dettagli, con schede, una barra del percorso e cartelle fissate nella barra laterale; la finestra è di vetro sopra lo sfondo del desktop" src="projects-light.png" width="100%">
</picture>

<sub>Windows, con lo sfondo HyperGlass, solo con GPU (Impostazioni › Aspetto › Vetro e trasparenza). Quello predefinito è Mica, come in Esplora file.</sub>

## Quanto è veloce

<img alt="Apertura delle cartelle: rustyfiles contro Esplora file, Files, Arke e Sigma" src="compare-speed.png" width="100%">

Una cartella di 100,000 file si apre in 101 ms mentre rustyfiles è in esecuzione in background (Impostazioni › rustyfiles e Windows), e in 237 ms
con un avvio a freddo dell'app; Esplora file impiega 1.15 s. rustyfiles è risultato il più veloce fra tutti i gestori di file che abbiamo
misurato, Arke compreso, su ogni cartella, sia con avvio a freddo sia già in esecuzione in background. I numeri vengono dal test di
velocità integrato nell'app, Impostazioni › Sistema › Diagnostica, così puoi verificarli sul tuo PC.

<details>
<summary><b>Tutte le misure e come sono state prese</b></summary>

#### Aprire una cartella

Tempo dall'avvio dell'app fino a quando l'elenco della cartella è fermo, in una finestra nuova. Mediana di tre esecuzioni dopo un
riscaldamento; la cartella e i programmi sono già nella cache dei file di Windows per tutte le app. "In background": il processo
dell'app era già in esecuzione, come rustyfiles, Arke e Files lo tengono per impostazione predefinita (rustyfiles: Impostazioni › rustyfiles e Windows › Resta in esecuzione in background alla chiusura della finestra).
"Da zero": nessun processo dell'app era in esecuzione.

| Cartella | rustyfiles, in background | rustyfiles, da zero | Esplora file | [Files](https://files.community) (in background) | [Arke](https://github.com/Koimsurai/Arke), in background | Arke, da zero | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Cartella vuota | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1,000 file | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10,000 file | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 100,000 file | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 2,000 immagini | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| Memoria con 100,000 file elencati | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) si avvia in 346 ms; non gli si può indicare quale cartella
aprire, quindi non ha una riga propria. Misurato su una sola macchina (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11): rustyfiles 1.1.5,
Files 4.3 e Arke 0.12 il 2026-12-08; Esplora file (tranne la cartella vuota), Explorer++ e Double Commander il 2026-12-02. La memoria è
il working set privato del processo della finestra (il valore di Gestione attività); per le app con più processi conta solo quello.

#### Una cartella di 100,000 file che cambia di continuo

La cartella aperta, un file selezionato, poi circa 1,000 file rinominati al secondo in background
per 5 secondi:

| | |
|---|--:|
| Dall'avvio alla cartella elencata (100,001 file) | 315 ms |
| L'elenco segue le modifiche | ogni ~750 ms |
| Rilettura della cartella (thread in background) | ~70 ms |
| Lavoro sul thread dell'interfaccia per aggiornamento | 7–8 ms |
| Selezione e cursore | restano sul file selezionato |

Tempi dei fotogrammi mentre la stessa cartella viene fatta scorrere in basso e di nuovo in alto per 7.7 s, con la selezione (e quindi
il riquadro di anteprima) che si sposta ogni mezzo secondo, circa 680 file al secondo rinominati in background, su un
monitor a 200 Hz:

| | mediana | p95 | p99 | peggiore |
|---|--:|--:|--:|--:|
| Costo del fotogramma sul thread dell'interfaccia | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| Tempo tra i fotogrammi | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

2,182 fotogrammi in 7.7 s; un solo intervallo più lungo di un fotogramma a 60 Hz. Puoi misurarlo tu con
`RUSTYFILES_TRACE_LIVE=1` e `RUST_LOG=warn,rf_app=info`, e registrare i fotogrammi con
`GPUI_FRAME_LOG=frames.tsv`.

#### Nuova scheda in una finestra aperta

| Cartella | Tempo per un elenco stabile |
|---|--:|
| 1,000 file | ~48 ms |
| 10,000 file | ~46 ms |
| 100,000 file | ~129 ms |

Ogni scheda in più costa circa 3 MB di memoria (1 scheda: ~32 MB, 25 schede: ~103 MB).

#### Ricerca per nome di file

rustyfiles tiene un indice dei nomi delle unità locali e risponde alle ricerche da lì. Ricerca di "rapor" in tutte le
sottocartelle di una cartella utente con 3.6 milioni di file e cartelle, cronometrata fino a quando i risultati
sullo schermo hanno smesso di cambiare:

| | Tempo |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| Esplora file | 1.8 s (la più veloce di 4 esecuzioni; le altre hanno richiesto 11–32 s) |

L'indice memorizza ogni nome diverso una sola volta: un'unità con 4.8 milioni di voci ma 490 mila
nomi diversi occupa 61 MB. Un controllo delle cartelle lo tiene aggiornato mentre rustyfiles è in esecuzione; tra un'esecuzione e l'altra,
il registro delle modifiche di NTFS (letto senza diritti di amministratore) indica quali cartelle sono cambiate, così all'avvio
vengono rielencate solo quelle: qui 0.2 s per C:, dove una scansione completa ne richiede 30. I dati delle app, le cache,
`node_modules` e `.git` sono esclusi (ognuno si può includere in Impostazioni › Cerca › Cerca nelle cartelle); una ricerca avviata al loro interno scandisce il disco:

| `*.dll` sotto `C:\Windows` (342,492 elementi, 116,851 cartelle, cache calda) | Tempo |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

La ricerca usa sei thread a priorità da background, così il resto del computer rimane reattivo, e
non segue le giunzioni, motivo per cui trova 454 duplicati in meno.

#### Anteprima con Space (DirectLook)

| File | Contenuto pronto, dalla pressione del tasto |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| Codice sorgente, con sintassi evidenziata | 23–44 ms |
| Archivio 7z (contenuto elencato) | 19–31 ms |
| MP3 (tag, testo) | 27–32 ms |
| Video H.264, 1080p | primo fotogramma in 146–185 ms |

#### Archivi

Lettura di RAR con [rarchive](https://github.com/gelenmedya/rarchive), il nostro motore, a confronto con l'UnRAR
ufficiale (decodifica e verifica di ogni CRC, archivi nella cache dei file):

| Archivio | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB, dizionario di 32 MB, 195 file | 2.79 s | **0.28 s** (10×) |
| 400 MB solido | 0.95 s | **0.21 s** (4.5×) |
| 400 MB, 520 file | 1.03 s | **0.063 s** (16×) |

#### Copia

<img alt="Copia: rustyfiles contro Esplora file, robocopy, FastCopy e TeraCopy" src="copy-speed.png" width="100%">

Da un SSD NVMe a un altro (da C: a E:), ogni strumento fino a quando dichiara di aver finito, mediana di tre:

| | rustyfiles | Esplora file / Files (motore di Windows) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10,000 file piccoli (40 MB) | **1.0 s** | 17.0 s | 3.0 s | 5.1 s | 5.3 s |
| 150 foto e filmati (3.3 GB) | **0.70 s** | 1.32 s | 1.11 s | 0.98 s | 3.02 s |
| Un file da 4.3 GB | 1.53 s | 1.92 s | 1.73 s | **1.35 s** | 3.41 s |
| 10,000 file piccoli su un SSD senza DRAM (exFAT) | 3.9 s | 44.9 s | **3.6 s** | 32.5 s | 17.4 s |

Su un disco meccanico (anche in un box USB) rustyfiles copia un file alla volta, come fa Esplora file.

#### Eliminazione ed estrazione

| | rustyfiles | Motore di Windows (Esplora file) |
|---|--:|--:|
| 20,000 file (2.48 GB) nel Cestino | **0.02 s** | 2.3 s |
| Estrazione di uno ZIP con 10,000 file | **3.2 s** | 26.2 s |

La gara del Cestino è [quella di Arke](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 cartelle da 1,000 file,
cronometrate dal tasto Canc fino alla scomparsa della cartella. Arke 0.12 ha impiegato 22 ms sugli stessi file (mediana di tre; rustyfiles 19 ms).

Il motore di copia gestisce da sé i conflitti di nomi
(sostituisci, salta o tieni entrambi), mette in pausa e riprende, può verificare ogni copia byte per byte e può limitare la
velocità. Lo script del test di copia è `crates/rf-win/examples/copybench.rs`.

Tutti i numeri: una sola macchina (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11), novembre e dicembre 2026.

</details>

## Cosa fa

- **Navigazione.** Schede che puoi trascinare fuori in una finestra, sessioni salvate, doppio riquadro, viste Dettagli, griglia, elenco,
  colonne e Foto, raggruppamento, un riquadro di anteprima, tag colorati, lo Scaffale, condivisioni di rete, FTP e SFTP.
- **File.** Annulla e ripeti, rinomina in blocco, dimensioni delle cartelle su richiesta, utilizzo del disco con una mappa ad albero, il
  menu contestuale completo di Esplora file, trascinamento con qualsiasi altra app.
- **Archivi.** ZIP, 7z, RAR, tar e ISO si aprono come cartelle; ZIP, 7z e tar si possono modificare dall'interno.
- **Cloud.** Con il componente aggiuntivo hyperdrive, Google Drive, OneDrive, Dropbox e gli altri servizi che rclone
  conosce si aprono come percorsi nella barra laterale e nelle schede, e le loro copie compaiono in Stato delle operazioni.
- **Conversione.** Clic destro › Converti trasforma immagini, audio, video, documenti, tabelle e archivi in
  altri formati.
- **Ricerca.** Un indice dei nomi delle tue unità e la ricerca rapida (<kbd>Alt</kbd>+<kbd>Space</kbd>) per
  app, file, segnalibri e impostazioni di Windows.
- **Windows.** Facoltativamente il gestore di file predefinito, incluso <kbd>Win</kbd>+<kbd>E</kbd> e le finestre
  Apri e Salva delle altre app. Il Dock, Start e il desktop, anche al posto di Explorer (quest'ultimo modo, la modalità shell, è ancora sperimentale).
- **49 lingue**, seguendo quella del sistema.

<details>
<summary><b>Tutte le funzioni nel dettaglio</b></summary>

**Navigazione.** Schede che puoi trascinare per riordinarle o tirare fuori in una nuova finestra; una scheda si può fissare e
può ricevere un nome. Salva le schede di una finestra,
compresi i riquadri divisi, come sessione con un nome e riaprila più tardi. Una nuova scheda apre la Home o la cartella
in cui ti trovi (Impostazioni › Schede e finestre). Doppio riquadro. Viste Dettagli, griglia, elenco e colonne (l'elenco può riempirsi
una colonna dopo l'altra, come fa Esplora file), una vista Foto che dispone le immagini con le loro proporzioni
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), elementi compatti come nella visualizzazione compatta di Esplora file, raggruppamento,
un riquadro di anteprima, ricerca, tag colorati, lo Scaffale, raccolte, condivisioni di rete, FTP e SFTP (le cartelle di un
server si aprono in una scheda). La vista Dettagli si può ordinare per più colonne: <kbd>Shift</kbd>+clic su una seconda
intestazione. Le miniature vengono conservate su disco, così la seconda volta una cartella si apre più in fretta (Impostazioni › Sistema › Prestazioni).
Una colonna con lo stato di Git. Dimensioni delle cartelle su richiesta: clicca su "Calcola dimensione"; vengono ricordate anche dopo il riavvio e possono
mostrare la dimensione su disco. "Mostra utilizzo del disco" su una cartella o un'unità elenca cosa occupa spazio, dal più grande,
accanto a una mappa ad albero in cui puoi navigare a clic, e trova i file con lo stesso contenuto, così le copie in più
possono finire nel Cestino, tenendone una di ciascuno. Le cartelle virtuali come Raccolte e Galleria si aprono in
rustyfiles, e i dispositivi che Windows elenca in Questo PC (telefoni via USB o Collegamento al telefono) compaiono in
Dispositivi nella pagina Home. Le cartelle cloud che Windows conosce (OneDrive, Proton Drive, Dropbox, MEGA e
altre) sono nella barra laterale.

**File.** Annulla e ripeti per rinomine, copie, spostamenti, eliminazioni nel Cestino e appiattimento
delle cartelle. Rinomina in blocco. Duplica, copia o sposta nell'altro riquadro, e incolla il testo o
un'immagine copiati come nuovo file. Confronta le cartelle dei due riquadri (<kbd>Shift</kbd>+<kbd>F2</kbd>): viene contrassegnato ciò che
all'altra cartella manca, o che ha più recente, più vecchio o di dimensione diversa, "Seleziona le differenze" seleziona cosa
copiare, e "Confronta anche il contenuto dei riquadri" legge i file che sembrano ancora uguali. Orari che differiscono di due secondi
contano come uguali (FAT li conserva con una precisione di due secondi), ma un'unità FAT o exFAT può memorizzare l'ora locale:
i file copiati lì prima di un cambio dell'ora legale possono quindi risultare più recenti o più vecchi di un'ora. Il menu contestuale completo di Esplora file con Invia a, trascinamento con Esplora file, il
desktop, i browser e Outlook, e destinazioni di rilascio su schede, cartelle fissate, cartelle e programmi. Invia
file agli altri tuoi computer con [Ferry](#ferry), e scarica con [HyperDownload](#hyperdownload).

**Archivi.** ZIP, 7z, RAR, la famiglia tar e ISO si aprono come cartelle, compresi ZIP, 7z
e RAR protetti da password. Aggiungi, elimina e rinomina all'interno di ZIP, 7z e tar. Crea ZIP, 7z e tar.zst usando tutti
i core. La lettura è affidata a [rarchive](https://github.com/gelenmedya/rarchive), il nostro motore in puro
Rust (anche [su crates.io](https://crates.io/crates/rarchive)): decodifica un archivio WinRAR da 1.3 GB
dieci volte più in fretta di UnRAR.

**Conversione.** Clic destro › Converti salva immagini (in ingresso JPEG, PNG, WebP, AVIF, GIF, ICO, JPEG XL, SVG
e RAW delle fotocamere), audio (in ingresso MP3, AAC, FLAC, WAV, AIFF, OGG, Opus), video (MP4, solo audio, una
GIF animata, un fotogramma come immagine), documenti (Markdown, HTML e testo in PDF e DOCX; DOCX, ODT ed EPUB in PDF, testo, Markdown e HTML; immagini in un unico PDF, pagine PDF in immagini), tabelle (CSV, TSV, XLSX, ODS, JSON, HTML, Markdown) e archivi
(in ZIP, 7z o tar.zst) in altri formati, accanto agli originali. Il codice è nostro; per AAC e video
usa i codificatori di Windows. Un clic con il tasto centrale su un file apre un anello con i formati in cui può essere convertito;
<kbd>Shift</kbd>+clic chiede le opzioni del formato (qualità, bitrate e così via) e può conservarle
come predefinite. `rustyfiles convert <files> --to <format>` fa lo stesso da un terminale.

**Windows.** Facoltativamente il gestore di file predefinito: cartelle, <kbd>Win</kbd>+<kbd>E</kbd>, Questo PC
e il Cestino si aprono in rustyfiles. Facoltativamente, anche le finestre Apri, Salva e Seleziona cartella delle altre app
si aprono in rustyfiles (Impostazioni › rustyfiles e Windows), e un pulsante a puntina lì conserva una cartella iniziale per ogni
app. Le immagini e i video aperti in Foto o in un'altra app dello Store arrivano con la loro cartella, quindi i suoi
comandi Precedente e Successivo funzionano. I percorsi `/select,` e `shell:` di Explorer funzionano. Mica, modalità scura e il
colore principale del sistema. Quando un gioco o un rendering saturano la GPU, il disegno passa alla CPU e poi torna
indietro senza sfarfallii. Le Impostazioni hanno tredici categorie, e la Configurazione rapida nella Home elenca ciò che permette di
ottenere il massimo da rustyfiles, ognuna a un clic. I lettori di schermo leggono l'elenco dei file, le schede, la barra laterale,
la barra degli strumenti e la finestra Apri e Salva.

**Comandi nella barra degli indirizzi.** Come in Esplora file: premi <kbd>Ctrl</kbd>+<kbd>L</kbd>, scrivi `cmd`,
`powershell`, `wt` o `code .` e premi <kbd>Enter</kbd>. Il testo viene prima interpretato come un luogo (un
percorso, un'unità, `%VAR%`, `shell:`); una cartella o un file con quel nome nella cartella aperta vince sempre.
Solo quando un luogo del genere non esiste, la prima parola viene cercata come programma, come fa la finestra Esegui,
e avviata nella cartella aperta. Nulla viene avviato da un completamento automatico e non vengono chiesti diritti
di amministratore. Un interruttore in Impostazioni › Aspetto › Barra degli strumenti e barra degli indirizzi lo disattiva.

**Organizzazione.** Regole per una cartella: condizioni su nome, estensione, tipo, dimensione ed età, e un'azione
(sposta, sposta in una cartella costruita da un modello, rinomina, o il Cestino). Un'esecuzione manuale mostra
ogni passaggio in un'anteprima e non sposta nulla prima di Applica, e un'esecuzione si può annullare. Nulla viene eliminato
definitivamente e nulla viene sovrascritto. Le regole che si eseguono da sole sono disattivate per impostazione predefinita.

**Ricerca.** La ricerca rapida (<kbd>Alt</kbd>+<kbd>Space</kbd>) trova app, file e cartelle, segnalibri del
browser e pagine delle impostazioni di Windows. Ciò che apri spesso viene per primo, e quello che avevi scelto per le
stesse lettere in precedenza è la prima riga.

**Lingue.** 49, seguendo la lingua di visualizzazione del sistema (oppure scegline una in Impostazioni › Sistema). L'interfaccia è scritta in turco e in inglese; le altre lingue sono partite dalle formulazioni della
comunità di Files e da lì in poi sono tradotte automaticamente. I nomi e i testi da destra a sinistra si leggono da destra
a sinistra (grazie a @ialhabbal); in arabo, ebraico e persiano anche le finestre sono speculari, tranne le isole del Dock, e puoi scegliere tu il lato. Le correzioni sono benvenute:
ogni lingua è un file JSON in `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles che mostra una cartella di sfondi di Windows nella vista a griglia, uno dei quali selezionato e mostrato nel riquadro di anteprima a destra, sullo sfondo HyperGlass" src="grid.png" width="100%">

## DirectLook

Seleziona un file e premi <kbd>Space</kbd>: video e audio con un proprio lettore, immagini, testo e
codice, il contenuto degli archivi e una scheda con i dettagli per tutto il resto. I tasti freccia scorrono la
cartella mentre resta aperto; seleziona due file e premi <kbd>Space</kbd> per confrontarli. Il testo si può
selezionare e copiare. Gira come programma a sé, quindi un video pesante non grava mai sul gestore di
file, e se lo attivi funziona anche in Esplora file e sul desktop (Impostazioni › Anteprime).

## Ferry

Invia file e cartelle a rustyfiles sugli altri tuoi computer della stessa rete, come fa
AirDrop: clic destro › **Invia con Ferry**. Disattivato finché non lo attivi in Impostazioni › Componenti aggiuntivi › Ferry.

<img alt="Impostazioni › Ferry con due dispositivi nelle vicinanze, un PC Windows associato con la sua velocità misurata e un MacBook con una velocità stimata; una notifica di Windows chiede se accettare i file dal MacBook, e la barra di stato mostra un trasferimento al 61 per cento" src="ferry.png" width="100%">

<sub>Un disegno di Impostazioni › Ferry con dispositivi inventati, con le parole e il layout dell'app.</sub>

<details>
<summary><b>Come funziona Ferry</b></summary>

- Crittografato da un capo all'altro (QUIC con TLS 1.3), direttamente da dispositivo a dispositivo: nessun server, nessun account,
  niente esce dalla tua rete.
- Associa i dispositivi come associ il Bluetooth: entrambi mostrano lo stesso codice di sei cifre. I file di un dispositivo
  associato possono arrivare senza chiedere; per tutto il resto viene prima chiesta conferma, in una notifica.
- Scegli tu chi può vedere il tuo computer: nessuno, i tuoi dispositivi associati (impostazione predefinita) o tutti per
  dieci minuti. Mentre Impostazioni › Ferry è aperto tutti possono vederlo, così un nuovo dispositivo può trovarlo.
- Un trasferimento che si interrompe riprende da dove si era fermato, e ogni file viene controllato prima di prendere
  il suo nome. I file ricevuti sono contrassegnati come scaricati, così SmartScreen chiede conferma prima che un programma fra questi
  venga eseguito.
- Ogni dispositivo mostra una velocità stimata, e **Verifica velocità** la misura in entrambe le direzioni in pochi secondi.
- L'app per macOS parla lo stesso protocollo, descritto in [docs/nearby-protocol.md](../nearby-protocol.md).
  Windows Firewall può fare domande su Ferry: consentilo per le reti private.

</details>

## HyperDownload

Il gestore di download di rustyfiles, un componente aggiuntivo: Impostazioni › Componenti aggiuntivi › HyperDownload › **Installa**. Un
file scaricato con molte connessioni insieme, messo in pausa e ripreso da dove si era fermato, torrent e link magnet,
una pagina Download e video che si riproducono in DirectLook prima di aver finito. È un programma
separato ([sorgente](https://github.com/gelenmedya/hyperdownload), MIT), scaricato solo quando clicchi su
Installa, prima verificato con il suo SHA-256 e rimovibile in qualsiasi momento.

## Componenti aggiuntivi

In Impostazioni › Componenti aggiuntivi ce ne sono altri, che si installano allo stesso modo. Realizzati da noi (MIT):

- **hyperdrive**: cartelle cloud tramite rclone, Google Drive, OneDrive, Dropbox e il resto
  ([sorgente](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: catture dello schermo che annoti prima di copiarle (frecce, forme, testo, numeri, sfocatura,
  riflettore, ritaglio) e brevi GIF ([sorgente](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: un gestore attività la cui finestra non si blocca mai, che il Dock può aprire al posto di
  Gestione attività di Windows ([sorgente](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: un controllo del tono per tutto Windows, con bassi, alti, ampiezza e una curva parametrica
  ([sorgente](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: un terminale accelerato dalla GPU per Windows, sperimentale ([sorgente](https://github.com/gelenmedya/inalterm)).

Accanto a questi sono elencati i componenti della community, ciascuno contrassegnato come Community, con il suo sorgente. La pagina
è un negozio: un elenco le cui righe si aprono per mostrare i dettagli, con una sezione Temi che installa un tema di colori e
lo applica.

## Su Windows: HyperGlass (solo GPU), il Dock e il desktop

Disattivati per impostazione predefinita, ognuno con il proprio interruttore. Il Dock e il desktop non sono più sperimentali; la modalità shell, più sotto, lo è ancora. Segnala ciò che trovi. In tre dei quattro modi di eseguire rustyfiles (Impostazioni › rustyfiles e Windows › Come funziona rustyfiles)
Explorer continua a girare sotto e nulla di Windows viene rimosso o sostituito sul disco. Il
quarto, rustyfiles come shell di Windows (sperimentale), non avvia Explorer all'accesso; un piccolo programma di guardia ripristina Explorer
se qualcosa va storto, e la disinstallazione rimette tutto com'era.

<img alt="Un desktop con il Dock di rustyfiles in basso (tre isole: Start e ricerca, le app fissate e in esecuzione, l'area di notifica e l'orologio), il pannello Start del Dock aperto a sinistra con app fissate e file recenti, HyperSearch al centro con le app trovate per adobe, e il centro di controllo a destra con Wi-Fi, Bluetooth, Ethernet, il brano in riproduzione, volume e luminosità" src="shell.png" width="100%">

<sub>Start, HyperSearch e il centro di controllo, composti da tre schermate dello stesso desktop (non si aprono tutti insieme).</sub>

<details>
<summary><b>Cosa fa ogni parte</b></summary>

- **HyperGlass** (Impostazioni › Aspetto › Vetro e trasparenza) è un quinto tipo di sfondo: il fondo della finestra è un vetro che
  piega e appanna ciò che sta dietro. Solo GPU: con il rendering tramite CPU, o su una scheda grafica senza
  Direct3D 11, al suo posto viene usato Acrylic.
- **Il Dock** (Impostazioni › Dock e desktop, un solo interruttore) mette tre isole di vetro in fondo a ogni monitor (o su un altro bordo, se preferisci) al posto della barra delle applicazioni di Windows: un pannello Start e una ricerca propri, le app in esecuzione e fissate con
  le anteprime delle finestre, le icone dell'area di notifica, un centro di controllo e un pannello delle notifiche. Quando è attivo, una pressione
  del tasto Windows apre lo Start del Dock e <kbd>Alt</kbd>+<kbd>Tab</kbd> apre il suo selettore di finestre.
  Disattiva il Dock e tornano quelli di Windows.
- **Il desktop** disegnato da rustyfiles arriva insieme al Dock: il tuo sfondo e le tue icone, con un'opzione
  per gli angoli arrotondati.
- **Stile del Dock** (Impostazioni › Dock e desktop › Aspetto del Dock): isole separate o una sola barra, e le app possono stare subito accanto a
  Start e ricerca.
- **HyperIsland** (Impostazioni › Dock e desktop › App, disattivata per impostazione predefinita): una capsula compare sopra l'isola centrale per
  mostrare ciò che è appena cambiato: il volume, la luminosità, il brano appena iniziato (con una barra di avanzamento), delle
  cuffie, il caricabatterie, la lingua della tastiera, un'unità USB che si può rimuovere in sicurezza, e copie,
  spostamenti e download lunghi con il loro avanzamento.
- **Pannello emoji e cronologia degli appunti.** <kbd>Win</kbd>+<kbd>.</kbd> apre il nostro pannello di emoji,
  kaomoji e simboli, con una ricerca nella tua lingua, nel tuo tema e con il materiale delle tue finestre. In modalità
  shell <kbd>Win</kbd>+<kbd>V</kbd> mostra la cronologia degli appunti, con una piccola anteprima di ogni immagine
  copiata. Attivali in Impostazioni › Tastiera e mouse › Scorciatoie ovunque.
- **Come shell.** Senza Explorer, <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd> e
  <kbd>Win</kbd>+<kbd>Space</kbd> funzionano, le Impostazioni di Windows si aprono, e una cattura dello schermo si fa con
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, con il pulsante del centro di controllo o con `rustyfiles --snip`; la sua
  notifica può copiare il testo presente nell'immagine, letto dall'OCR di Windows.
- **HyperMouse** (disattivato per impostazione predefinita): il movimento del puntatore ha una scia sfocata, e il puntatore
  si ingrandisce quando agiti il mouse. La sfocatura di movimento è ispirata a un'idea di [zox](https://github.com/Tcpzox).
- **Luminosità per ogni monitor.** Windows ha un cursore solo per lo schermo di un portatile; il centro di controllo
  del Dock ne ha uno per ogni monitor. I monitor esterni vengono regolati tramite DDC/CI, che quasi tutti i
  monitor da scrivania degli ultimi quindici anni supportano via DisplayPort, HDMI e DVI. Se un monitor non
  ha il cursore, controlla che DDC/CI sia attivo nel suo menu; alcune docking station, switch KVM e adattatori non
  lo lasciano passare.

</details>

## macOS (beta)

Lo stesso gestore di file, disegnato nativamente con AppKit e Liquid Glass sullo stesso nucleo in Rust: schede,
doppio riquadro, tutte le viste, Quick Look con <kbd>Space</kbd>, archivi come cartelle, rinomina in blocco, utilizzo del disco,
lo Scaffale, tag colorati, stato di Git, Connessione al server, Ferry e le stesse 49 lingue. Il Dock, il
desktop, HyperSearch e DirectLook per ora restano su Windows, e la versione Mac di HyperDownload seguirà in
una release a sé. Mac con Apple silicon e Intel con macOS 26 (Tahoe). Si aggiorna da sola come l'app per Windows.

## Linux (beta)

Il gestore di file su Linux, dallo stesso codice: schede, doppio riquadro, le viste, archivi come cartelle,
DirectLook con <kbd>Space</kbd>, ricerca e temi di icone Freedesktop, su Wayland e X11. I pacchetti per
x86-64 e ARM accompagnano ogni versione: un .deb (Debian, Ubuntu), un .rpm (Fedora, openSUSE) e un'AppImage
per le altre distribuzioni, nella pagina [Releases](https://github.com/gelenmedya/rustyfiles/releases). Il
Dock, il desktop e le altre parti della shell sono solo per Windows. Problema noto finora: su alcune schede grafiche Intel il
testo appare come quadratini bianchi ([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)). Le segnalazioni
sono benvenute nel canale #linux-beta su [Discord](https://discord.gg/rustyfiles) o come issue.

## Installazione

> **Scarica rustyfiles solo dalle Releases di questo repository, da [rustyfiles.com](https://rustyfiles.com), Scoop, Homebrew o [SourceForge](https://sourceforge.net/projects/rustyfiles/).** rustyfiles.org e altri siti simili non sono nostri: rustyfiles.org distribuisce una copia con un miner di criptovalute nascosto ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [Scarica rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(circa 50 MB) e aprilo. Se Windows mostra "PC protetto da Windows", clicca su **Ulteriori informazioni**, poi su
**Esegui comunque**: l'installer non è ancora firmato digitalmente, e ogni versione viene analizzata su
[VirusTotal](https://www.virustotal.com) (i rapporti sono collegati in fondo alle note di rilascio).
rustyfiles si apre da solo ed è nel menu Start. Non serve la password di amministratore; gli aggiornamenti si installano
in silenzio in background.

**macOS (beta).** [Scarica rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg),
aprilo e trascina rustyfiles in Applicazioni. È firmato e autenticato da Apple, quindi si apre come qualsiasi
altra app per Mac.
Oppure con [Homebrew](https://brew.sh), dal suo [tap](https://github.com/gelenmedya/homebrew-rustyfiles):

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, versione portable, ARM64, gestore di file predefinito, disinstallazione</b></summary>

**Con [Scoop](https://scoop.sh):**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**Portable o ARM64:** uno zip portable e un installer ARM64 (`rustyfiles-win-arm64-Setup.exe`) si trovano
nella pagina [Releases](https://github.com/gelenmedya/rustyfiles/releases). È consigliato Windows 11; rustyfiles
funziona anche su Windows 10, dove è testato meno e alcuni effetti grafici di Windows 11 (come Mica) vengono sostituiti da uno sfondo semplice.
I pacchetti Linux (.deb, .rpm e AppImage, per x86-64 e ARM) sono nella stessa pagina: vedi [Linux (beta)](#linux-beta).

**Cartelle e <kbd>Win</kbd>+<kbd>E</kbd> in rustyfiles:** attiva Impostazioni › rustyfiles e Windows › **Apri le cartelle, Win+E ed Esplora file in rustyfiles**. Puoi disattivarlo in qualsiasi momento.

**Disinstallazione** come per qualsiasi app, da Impostazioni di Windows › App. Tutto ciò che rustyfiles ha modificato torna a
Esplora file.

**Le finestre Apri/Salva delle altre app non funzionano o si chiudono** dopo che i file di rustyfiles sono stati rimossi senza una
disinstallazione (un antivirus, un aggiornamento andato male)? Riavviare rustyfiles risolve il problema. Se non si
avvia più, questo comando PowerShell restituisce a tutte le app la finestra di dialogo di Windows:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**Non si apre più nessuna cartella** ("Impossibile accedere al dispositivo, percorso o file specificato") dopo che un
antivirus ha rimosso i file di rustyfiles? La voce che manda le cartelle a rustyfiles è ancora lì e
punta a un programma che non c'è più. Apri PowerShell (Win+R, `powershell`) e restituisci le cartelle a Esplora
file:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
if ((Get-ItemProperty "HKCU:\Software\Classes\Directory\shell\open\command" -ErrorAction SilentlyContinue)."(default)" -like "*rustyfiles*") {
    Remove-Item -Recurse "HKCU:\Software\Classes\Directory\shell\open"
    reg delete "HKCU\Software\Classes\Directory\shell" /ve /f
}
```

</details>

<details>
<summary><b>Compilare dal sorgente</b></summary>

Ti servono [Rust](https://rustup.rs) 1.100 o più recente e Visual Studio Build Tools con il carico di lavoro
"Sviluppo di applicazioni desktop con C++" (una dipendenza, zstd, compila codice C).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles` lo avvia senza installarlo. L'app per macOS si trova in `macos/` e in
`crates/rf-mac`, fuori dal workspace di Windows.

</details>

**Domande o idee?** Passa a salutarci su [Discord](https://discord.gg/rustyfiles), oppure visita
[rustyfiles.com](https://rustyfiles.com).

## Dietro le quinte

<details>
<summary><b>Tastiera</b></summary>

| Tasti | Azione |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Nuova scheda, chiudi scheda, riapri la scheda chiusa |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> o <kbd>Alt</kbd>+<kbd>D</kbd> | Barra degli indirizzi |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Cerca (<kbd>Enter</kbd> cerca anche nelle sottocartelle) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> o <kbd>F1</kbd> | Riquadro comandi |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | Trova una cartella visitata, trova una scheda |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Dettagli, griglia, colonne, schede, elenco, Foto |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | Doppio riquadro, cambia riquadro |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | Copia, sposta nell'altro riquadro |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | Confronta i due riquadri |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | Duplica |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | Riquadro di anteprima, barra laterale |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | Rinomina (rinomina in blocco con più elementi selezionati) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Annulla, ripeti |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Mostra elementi nascosti |

Ogni scorciatoia si può cambiare in Impostazioni › Tastiera e mouse: clicca su un comando, poi premi i nuovi tasti.

</details>

<details>
<summary><b>Struttura del progetto</b></summary>

| Crate | Cosa contiene |
|---|---|
| `crates/rf-app` | L'interfaccia Windows e i suoi due programmi: `rustyfiles` e `directlook` (`src/look/`) |
| `crates/rf-win` | Integrazione con Windows e la shell, il motore delle operazioni sui file |
| `crates/rf-core` | Il modello condiviso dalle due piattaforme: percorsi, cronologia, voci, formati |
| `crates/rf-archive` | Operazioni sugli archivi: sfogliare, estrarre, creare, modificare |
| `crates/rf-nearby` | Ferry, condiviso con l'app per macOS |
| `crates/rf-convert` | Il nucleo del convertitore: cosa diventa cosa, e la scrittura |
| `crates/rf-launcher` | Il piccolo `rustyfiles.exe` che l'installer mette accanto all'app |
| `crates/rf-linux` | Il porting per Linux, in lavorazione |
| `crates/rf-player` | Il lettore video e audio di DirectLook |
| `crates/rustdecoder` | Il nostro motore video, in lavorazione: MP4/MOV e MKV/WebM; H.264, HEVC, VP9 e AV1 decodificati sulla scheda grafica tramite D3D11 Video, identici al bit a ffmpeg / dav1d nei suoi test; ProRes e DNxHR sulla CPU; audio e sincronizzazione A/V ([progettazione](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | L'app per macOS (AppKit) e il suo ponte verso il nucleo in Rust |

L'interfaccia Windows è costruita con [GPUI](https://gpui.rs), il framework che sta dietro all'editor Zed. Lo usiamo attraverso un nostro fork; ciò che aggiunge è nel suo FORK.md: [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>Variabili d'ambiente</b></summary>

| Variabile | Effetto |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu` o `auto` | Forza dove viene disegnata la finestra |
| `RUSTYFILES_CONFIG_DIR` = cartella | Tiene le impostazioni in un'altra cartella (uso portable) |
| `RUSTYFILES_MULTI_INSTANCE=1` | Consente più copie contemporaneamente (test) |
| `GPUI_FRAME_LOG` = file | Registra i tempi dei fotogrammi in quel file |
| `RUSTYFILES_LOOK_TRACE=1` | Scrive i tempi di DirectLook su stderr |
| `RUSTYFILES_MUTE=1` | DirectLook riproduce senza audio (test) |

Le impostazioni sono salvate in `%APPDATA%\rustyfiles\settings.toml`, quelle di DirectLook in `directlook.toml`
lì accanto.

</details>

<details>
<summary><b>Come viene realizzato</b></summary>

rustyfiles è scritto con strumenti di programmazione basati sull'IA, e non è un segreto. Un solo sviluppatore decide cosa viene
realizzato e come deve comportarsi, prova ogni modifica su un PC vero (due monitor, lavoro di tutti i giorni) e
scarta ciò che non regge. L'IA scrive gran parte del codice; non decide cosa viene pubblicato.

Cosa garantisce che sia una cosa seria:

- **Test.** Più di 4,000 test automatici vengono eseguiti prima che ogni modifica venga pubblicata.
- **Misure.** I numeri sulla velocità vengono da un test integrato nell'app (Impostazioni › Sistema › Diagnostica),
  così chiunque può verificarli sul proprio computer.
- **Segnalazioni.** I bug arrivano da chi lo usa. Ogni issue riceve una risposta, la correzione avviene alla luce
  del sole, e a chi l'ha segnalata si chiede di provarla prima di chiuderla.
- **Il codice.** È tutto qui, sotto licenza MIT, da leggere e giudicare.

Perché Rust: un gestore di file deve restare veloce con 100,000 file in una cartella e non deve mai perdere i dati
di nessuno. Rust offre velocità senza garbage collector ed esclude intere categorie di crash prima del
rilascio. rustyfiles è una nuova app scritta da zero, non una riscrittura di Explorer; gira accanto a
Explorer e non cambia nulla di Windows sul disco.

</details>

## Stato del progetto

rustyfiles è giovane, e il suo autore lo usa ogni giorno al posto di Explorer. L'app per macOS è una prima
beta sullo stesso nucleo, e un porting per Linux sta crescendo sul ramo main. Segnalazioni di bug e pull request sono benvenute.

## Parlano di noi

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, dicembre 2026
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, dicembre 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, dicembre 2026
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, dicembre 2026

## Presente in

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), come alternativa a Esplora file
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), nella sezione Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), nella sezione File manager
- [Scoop](https://scoop.sh), dal suo bucket (vedi [Installazione](#installazione))
- [Homebrew](https://brew.sh), dal suo tap (vedi [Installazione](#installazione))

## Contributori

Più di cento persone hanno inviato codice a rustyfiles. Quelle che finora hanno fatto di più: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

Hanno trovato e segnalato in privato problemi di sicurezza, così da poterli correggere prima che chiunque altro ne venisse a conoscenza: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

Ne fa parte anche chiunque abbia aperto una issue, provato una beta o risposto a qualcuno su Discord. L'elenco completo è su [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## Sostenitori

rustyfiles è gratuito e resta gratuito. Queste persone ne sostengono il lavoro su [GitHub Sponsors](https://github.com/sponsors/gelenmedya) e [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Grazie!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## Ringraziamenti

rustyfiles poggia sul lavoro di altre persone, e lungo la strada ha preso in prestito molte idee.

[Files](https://github.com/files-community/Files) ha mostrato cosa può essere un gestore di file moderno per
Windows. Le sue funzioni sono state la nostra lista di controllo, le sue impostazioni e il suo layout hanno dato forma ai nostri, e il suo modo di
sostituire Esplora file come gestore di file predefinito ha guidato il nostro. Grazie alla comunità di Files.

[GPUI](https://gpui.rs), il framework per interfacce dell'editor [Zed](https://github.com/zed-industries/zed),
disegna ogni pixel di rustyfiles su Windows con la GPU e rende possibile una finestra così veloce. Grazie
al team di Zed per averlo creato e condiviso, e a [Longbridge](https://github.com/longbridge)
per i componenti che abbiamo usato nelle versioni precedenti.

DirectLook segue l'idea di Quick Look di macOS, e di [QuickLook](https://github.com/QL-Win/QuickLook)
di Paddy Xu, che l'ha portata per primo su Windows. rarchive ha imparato il formato RAR dal codice sorgente di UnRAR
di Alexander Roshal.

Realizzato con [windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(installazione e aggiornamenti), le icone [Lucide](https://lucide.dev), [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify) e molti altri crate. Le immagini usano
[Bricolage Grotesque](https://github.com/ateliertriay/bricolage) di Atelier Triay,
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans) e
[Doto](https://fonts.google.com/specimen/Doto). Il font integrato dell'interfaccia, Inal Sans, è
[Cal Sans UI](https://github.com/calcom/sans-ui) di Mark Davis, rinominato e con hinting (SIL OFL 1.1, in
`crates/rf-app/assets/fonts`).

## Politica di firma del codice

Firma del codice gratuita fornita da [SignPath.io](https://about.signpath.io), certificato di [SignPath Foundation](https://signpath.org).

Vengono firmati solo i file compilati da questo repository dal suo workflow di rilascio su GitHub Actions, e ogni versione viene approvata a mano prima di
essere firmata. I programmi che provengono da altri progetti e sono distribuiti insieme a rustyfiles non sono firmati da noi.

- Committer e revisori: [gelenmedya](https://github.com/gelenmedya). Le pull request di altri contributori vengono esaminate da questo account
  prima di essere unite.
- Approvatori: [gelenmedya](https://github.com/gelenmedya).

Privacy: rustyfiles non ha telemetria. Questo programma non trasferisce alcuna informazione ad altri sistemi in rete se non su richiesta esplicita
dell'utente o di chi lo installa o lo gestisce. Le connessioni che può effettuare, e come disattivare ciascuna, sono elencate
nell'[informativa sulla privacy](../../PRIVACY.md).

## Licenza

MIT, vedi [LICENSE](../../LICENSE). Il fork di GPUI mantiene la licenza Apache-2.0 di Zed nel proprio repository.
