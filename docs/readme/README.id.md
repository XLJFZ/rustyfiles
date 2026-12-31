<p align="center">
  <b>Bahasa Indonesia</b> ·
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
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.nl.md">Nederlands</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>Ini adalah terjemahan; acuannya adalah <a href="../../README.md">README</a> berbahasa Inggris.</sub></p>

<img alt="rustyfiles: manajer file untuk Windows dan macOS yang tidak pernah macet. Ditulis dalam Rust. Digambar sebagai jendela rustyfiles pada folder berisi 100,000 file, terbuka dalam 105 ms" src="cover.png" width="100%">

<p align="center">
  <b>Manajer file yang tidak pernah menunggu disk.</b><br>
  Tab, panel ganda, arsip yang terbuka seperti folder, dan pratinjau dengan <kbd>Space</kbd>.<br>
  Ditulis dari nol dengan Rust, untuk Windows dan sekarang juga macOS.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0.1 s</h3>untuk membuka folder berisi 100,000 file<br><sub>File Explorer: 1.15 s</sub></td>
    <td align="center" width="25%"><h3>17×</h3>lebih cepat menyalin 10,000 file kecil<br><sub>1.0 s, File Explorer: 17 s</sub></td>
    <td align="center" width="25%"><h3>0.02 s</h3>untuk mengirim 20,000 file ke Keranjang Sampah<br><sub>Mesin bawaan Windows: 2.3 s</sub></td>
    <td align="center" width="25%"><h3>10×</h3>lebih cepat membaca RAR daripada UnRAR resmi<br><sub>mesin kami sendiri, rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Versi terbaru" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="Jumlah unduhan" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 dan ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 pada Apple silicon dan Intel, beta" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 dan ARM, beta" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Setiap rilis dipindai di VirusTotal: laporannya ditautkan di akhir catatan rilis" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="Lisensi MIT" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Unduh untuk Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="Unduh untuk macOS (beta)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux (beta)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="Unduh dari SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="Situs web" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Gabung ke Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Jadi sponsor di GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Traktir saya kopi" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Dibuat oleh satu orang. Kalau rustyfiles menjadi manajer file andalan Anda sehari-hari, mohon pertimbangkan untuk mendukungnya.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender dan beberapa program antivirus lain mungkin menandai unduhan ini sebagai trojan (misalnya "Trojan:Win32/Wacatac.B!ml").
> Ini adalah positif palsu.** Itu tebakan machine learning tentang peluncur kecil yang diletakkan penginstal (Velopack) di samping
> aplikasi. Sejak 1.1.6, peluncur tersebut buatan kami sendiri, dibangun dari repositori ini (`crates/rf-launcher`), baik di penginstal, zip portabel,
> maupun setiap salinan yang diperbarui. Kami masih menunggu sertifikat penandatanganan kode dari SignPath Foundation untuk menandatangani setiap rilis. File-filenya sudah
> dilaporkan ke Microsoft. Detail dan kabar terbarunya ada di [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). Jika Defender atau browser Anda menghapus unduhannya, coba [mirror SourceForge](https://sourceforge.net/projects/rustyfiles/): beberapa orang melaporkan rilis yang sama bisa diunduh dari sana tanpa peringatan.

> [!IMPORTANT]
> **Dapatkan rustyfiles hanya dari [Releases](https://github.com/gelenmedya/rustyfiles/releases) di repositori ini, dari
> [rustyfiles.com](https://rustyfiles.com) (yang menautkan ke sini), dari [bucket Scoop](https://github.com/gelenmedya/scoop-rustyfiles) miliknya, atau dari [mirror SourceForge](https://sourceforge.net/projects/rustyfiles/) miliknya.**
> Salinan yang sudah terpasang memperbarui dirinya dari Releases. Situs seperti rustyfiles.org dan salinan repositori ini di akun lain
> bukan milik saya, dan unduhan yang ditawarkan rustyfiles.org bukan file kami. Tidak seorang pun dari rustyfiles akan meminta Anda menempelkan perintah ke
> PowerShell atau kotak Run untuk menginstal atau memperbaikinya: komentar atau pesan yang meminta begitu adalah malware. GitHub menampilkan SHA-256 setiap file rilis
> di sebelahnya, dan catatan setiap rilis diakhiri dengan hasil pemindaian VirusTotal.
> rustyfiles tidak punya grup atau kanal di Telegram: grup yang menawarkan "beta" di sana bukan milik kami. Di luar GitHub, temukan kami di [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/), dan [YouTube](https://www.youtube.com/@rustyfilesapp).

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles di Trendshift: repositori hari ini" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles di Trendshift: repositori Rust hari ini" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Tidak pernah menunggu disk</b><br>
      Daftar file, ikon, thumbnail, menu konteks, dan setiap penyalinan berjalan di luar thread jendela.
      Folder jaringan yang lambat atau folder berisi 100,000 file tidak bisa membuatnya macet.
    </td>
    <td width="33%" valign="top">
      <b>Pekerjaan Explorer, lebih cepat</b><br>
      Tab, panel ganda, arsip sebagai folder, indeks nama untuk pencarian instan, ubah nama massal, urungkan,
      dan mesin salin sendiri: 17 kali lebih cepat daripada File Explorer untuk file kecil.
    </td>
    <td width="33%" valign="top">
      <b>Gratis dan milik Anda</b><br>
      Tanpa akun, tanpa iklan, tidak ada yang dikirim ke mana pun. Berlisensi MIT, setiap baris kodenya bisa dibaca di sini.
      Pembaruan terpasang diam-diam di latar belakang.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles menampilkan folder Projects dalam tampilan detail, dengan tab, bilah breadcrumb, dan folder yang disematkan di sidebar; jendelanya berupa kaca di atas wallpaper desktop" src="projects-light.png" width="100%">
</picture>

<sub>Windows, dengan latar HyperGlass, hanya GPU (Pengaturan › Tampilan › Kaca dan transparansi). Bawaannya adalah Mica, seperti di Explorer.</sub>

## Seberapa cepat

<img alt="Membuka folder: rustyfiles dibandingkan File Explorer, Files, Arke, dan Sigma" src="compare-speed.png" width="100%">

Folder berisi 100,000 file terbuka dalam 101 ms saat rustyfiles berjalan di latar belakang (Pengaturan › rustyfiles dan Windows), dan dalam 237 ms
dari keadaan aplikasi belum berjalan sama sekali; File Explorer butuh 1.15 s. rustyfiles adalah yang tercepat dari semua manajer file yang kami ukur, termasuk Arke,
pada setiap folder, baik dari keadaan belum berjalan maupun saat berjalan di latar belakang. Angka-angka ini berasal dari uji kecepatan yang tertanam di
aplikasi, Pengaturan › Sistem › Diagnostik, jadi Anda bisa memeriksanya di PC sendiri.

<details>
<summary><b>Semua pengukuran, dan cara mengambilnya</b></summary>

#### Membuka folder

Waktu sejak aplikasi dijalankan sampai daftar isi folder diam, di jendela baru. Median dari tiga kali jalan setelah pemanasan; folder
dan programnya sudah ada di cache file Windows untuk semua aplikasi. "Di latar belakang": proses aplikasi sudah berjalan, seperti yang
dilakukan rustyfiles, Arke, dan Files secara bawaan (rustyfiles: Pengaturan › rustyfiles dan Windows › Tetap berjalan di latar belakang saat jendela ditutup). "Dari nol":
tidak ada proses aplikasi yang berjalan.

| Folder | rustyfiles, di latar belakang | rustyfiles, dari nol | File Explorer | [Files](https://files.community) (di latar belakang) | [Arke](https://github.com/Koimsurai/Arke), di latar belakang | Arke, dari nol | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Folder kosong | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1,000 file | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10,000 file | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 100,000 file | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 2,000 gambar | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| Memori dengan 100,000 file ditampilkan | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) mulai dalam 346 ms; ia tidak bisa diberi tahu folder mana yang harus dibuka,
jadi tidak punya baris sendiri. Diukur di satu mesin (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11): rustyfiles 1.1.5, Files 4.3, dan
Arke 0.12 pada 2026-12-08; File Explorer (kecuali folder kosong), Explorer++, dan Double Commander pada 2026-12-02. Memori adalah private working set dari
proses jendela itu sendiri (angka Task Manager); untuk aplikasi dengan beberapa proses, hanya proses itu yang dihitung.

#### Folder berisi 100,000 file yang terus berubah

Folder terbuka, satu file dipilih, lalu sekitar 1,000 file diganti namanya per detik di latar belakang
selama 5 detik:

| | |
|---|--:|
| Dari dijalankan sampai folder tampil (100,001 file) | 315 ms |
| Daftar mengikuti perubahan | setiap ~750 ms |
| Membaca ulang folder (thread latar belakang) | ~70 ms |
| Kerja di thread UI per pembaruan | 7–8 ms |
| Pilihan dan kursor | tetap pada file yang dipilih |

Waktu frame saat folder yang sama digulir ke bawah lalu kembali ke atas selama 7.7 s, pilihan (dan dengan demikian
panel pratinjau) berpindah setiap setengah detik, sekitar 680 file per detik diganti namanya di latar belakang, pada
layar 200 Hz:

| | median | p95 | p99 | terburuk |
|---|--:|--:|--:|--:|
| Biaya frame di thread UI | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| Jarak waktu antar-frame | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

2,182 frame dalam 7.7 s; satu jeda lebih panjang daripada frame 60 Hz. Ukur sendiri dengan
`RUSTYFILES_TRACE_LIVE=1` dan `RUST_LOG=warn,rf_app=info`, dan catat frame dengan
`GPUI_FRAME_LOG=frames.tsv`.

#### Tab baru di jendela yang sudah terbuka

| Folder | Waktu sampai daftar stabil |
|---|--:|
| 1,000 file | ~48 ms |
| 10,000 file | ~46 ms |
| 100,000 file | ~129 ms |

Setiap tab tambahan memakai sekitar 3 MB memori (1 tab: ~32 MB, 25 tab: ~103 MB).

#### Mencari berdasarkan nama file

rustyfiles menyimpan indeks nama dari drive lokal dan menjawab pencarian dari indeks itu. Mencari "rapor" di semua
subfolder dari sebuah folder pengguna berisi 3.6 juta file dan folder, dihitung sampai hasil
di layar berhenti berubah:

| | Waktu |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| File Explorer | 1.8 s (yang tercepat dari 4 kali jalan; yang lain butuh 11–32 s) |

Indeks menyimpan setiap nama yang berbeda satu kali saja: drive dengan 4.8 juta entri tetapi 490 ribu
nama berbeda memakan 61 MB. Pengawas folder menjaganya tetap mutakhir selama rustyfiles berjalan; di antara sesi,
change journal NTFS (dibaca tanpa hak administrator) memberi tahu folder mana yang berubah, sehingga saat mulai
hanya folder itu yang didaftar ulang: 0.2 s untuk C: di sini, sementara menelusuri semuanya butuh 30 s. Data aplikasi, cache,
`node_modules`, dan `.git` tidak disertakan (masing-masing bisa diikutkan di Pengaturan › Cari › Cari di folder); pencarian yang dimulai dari dalam salah satunya menelusuri disk:

| `*.dll` di bawah `C:\Windows` (342,492 item, 116,851 folder, cache hangat) | Waktu |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

Pencarian berjalan di enam thread berprioritas latar belakang, sehingga bagian lain komputer tetap responsif, dan
tidak mengikuti junction, itulah sebabnya ia menemukan 454 duplikat lebih sedikit.

#### Pratinjau dengan Space (DirectLook)

| File | Konten siap, dihitung sejak tombol ditekan |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| Kode sumber, dengan penyorotan sintaks | 23–44 ms |
| Arsip 7z (isinya ditampilkan) | 19–31 ms |
| MP3 (tag, lirik) | 27–32 ms |
| Video H.264, 1080p | frame pertama dalam 146–185 ms |

#### Arsip

Membaca RAR dengan [rarchive](https://github.com/gelenmedya/rarchive), mesin kami sendiri, dibandingkan
UnRAR resmi (dekode dan periksa setiap CRC, arsip ada di cache file):

| Arsip | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB, kamus 32 MB, 195 file | 2.79 s | **0.28 s** (10×) |
| 400 MB solid | 0.95 s | **0.21 s** (4.5×) |
| 400 MB, 520 file | 1.03 s | **0.063 s** (16×) |

#### Menyalin

<img alt="Menyalin: rustyfiles dibandingkan File Explorer, robocopy, FastCopy, dan TeraCopy" src="copy-speed.png" width="100%">

Dari satu SSD NVMe ke SSD lain (C: ke E:), setiap alat diukur sampai ia menyatakan selesai, median dari tiga kali:

| | rustyfiles | File Explorer / Files (mesin Windows) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10,000 file kecil (40 MB) | **1.0 s** | 17.0 s | 3.0 s | 5.1 s | 5.3 s |
| 150 foto dan klip (3.3 GB) | **0.70 s** | 1.32 s | 1.11 s | 0.98 s | 3.02 s |
| Satu file 4.3 GB | 1.53 s | 1.92 s | 1.73 s | **1.35 s** | 3.41 s |
| 10,000 file kecil ke SSD tanpa DRAM (exFAT) | 3.9 s | 44.9 s | **3.6 s** | 32.5 s | 17.4 s |

Pada hard disk piringan (termasuk di casing USB), rustyfiles menyalin satu file dalam satu waktu, seperti File Explorer.

#### Menghapus dan mengekstrak

| | rustyfiles | Mesin Windows (File Explorer) |
|---|--:|--:|
| 20,000 file (2.48 GB) ke Keranjang Sampah | **0.02 s** | 2.3 s |
| Mengekstrak ZIP berisi 10,000 file | **3.2 s** | 26.2 s |

Adu cepat Keranjang Sampah ini adalah [milik Arke sendiri](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 folder berisi 1,000 file,
dihitung sejak tombol Delete sampai folder hilang. Arke 0.12 butuh 22 ms pada file yang sama (median dari tiga kali; rustyfiles 19 ms).

Mesin salin menangani konflik nama sendiri
(ganti, lewati, atau simpan keduanya), bisa dijeda dan dilanjutkan, bisa memverifikasi setiap salinan byte demi byte, dan bisa membatasi
kecepatannya. Skrip uji salinnya adalah `crates/rf-win/examples/copybench.rs`.

Semua angka: satu mesin (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11), November dan Desember 2026.

</details>

## Apa saja yang bisa dilakukan

- **Menjelajah.** Tab yang bisa diseret menjadi jendela, sesi tersimpan, panel ganda, tampilan Detail, kisi, daftar,
  kolom, dan Foto, pengelompokan, panel pratinjau, tag warna, Shelf, folder jaringan, FTP dan SFTP.
- **File.** Urungkan dan ulangi, ubah nama massal, ukuran folder sesuai permintaan, penggunaan disk dengan treemap, menu
  konteks Explorer lengkap, seret dan lepas dengan semua aplikasi lain.
- **Arsip.** ZIP, 7z, RAR, tar, dan ISO terbuka seperti folder; isi ZIP, 7z, dan tar bisa diedit.
- **Cloud.** Dengan add-on hyperdrive, Google Drive, OneDrive, Dropbox, dan layanan lain yang dikenal rclone
  terbuka sebagai lokasi di sidebar dan tab, dan proses penyalinannya tampil di Status Center.
- **Konversi.** Klik kanan › Konversi mengubah gambar, suara, video, dokumen, tabel, dan arsip ke
  format lain.
- **Pencarian.** Indeks nama untuk drive Anda, dan pencarian cepat (<kbd>Alt</kbd>+<kbd>Space</kbd>) untuk
  aplikasi, file, bookmark, dan pengaturan Windows.
- **Windows.** Bisa dijadikan manajer file default, termasuk <kbd>Win</kbd>+<kbd>E</kbd> dan dialog Open serta Save
  milik aplikasi lain. Dock, Start, dan desktop, bahkan sebagai pengganti Explorer (cara terakhir itu, mode shell, masih eksperimental).
- **49 bahasa**, mengikuti bahasa sistem.

<details>
<summary><b>Semua fitur secara rinci</b></summary>

**Menjelajah.** Tab yang bisa diseret untuk diurutkan ulang atau ditarik keluar menjadi jendela baru; tab bisa disematkan dan
diberi nama. Simpan tab dalam sebuah jendela,
termasuk panel terbaginya, sebagai sesi bernama lalu buka lagi nanti. Tab baru membuka Beranda atau folder
tempat Anda berada (Pengaturan › Tab dan jendela). Panel ganda. Tampilan detail, kisi, daftar, dan kolom (daftar bisa diisi
kolom demi kolom, seperti di Explorer), tampilan Foto yang menata gambar sesuai bentuk aslinya
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), item ringkas seperti tampilan ringkas Explorer, pengelompokan,
panel pratinjau, pencarian, tag warna, Shelf, library, folder jaringan, FTP dan SFTP (folder di server
terbuka dalam tab). Tampilan detail bisa diurutkan menurut beberapa kolom: <kbd>Shift</kbd>+klik pada judul kolom
kedua. Thumbnail disimpan di disk, sehingga folder terbuka lebih cepat saat dibuka kedua kalinya (Pengaturan › Sistem › Performa).
Kolom status Git. Ukuran folder sesuai permintaan: klik "Hitung ukuran"; hasilnya diingat meski aplikasi dimulai ulang dan bisa
menampilkan ukuran di disk. "Tampilkan penggunaan disk" pada folder atau drive mendaftar apa saja yang memakan ruang, dari yang terbesar,
di samping treemap yang bisa Anda klik untuk menelusurinya, dan menemukan file dengan isi yang sama sehingga salinan berlebih
bisa dibuang ke Keranjang Sampah dengan menyisakan satu dari masing-masing. Folder virtual seperti Libraries dan Gallery terbuka di
rustyfiles, dan perangkat yang ditampilkan Windows di PC ini (ponsel lewat USB atau Phone Link) muncul di bawah
Perangkat di halaman Beranda. Folder cloud yang dikenal Windows (OneDrive, Proton Drive, Dropbox, MEGA, dan
lainnya) ada di sidebar.

**File.** Urungkan dan ulangi untuk ubah nama, salin, pindah, hapus ke Keranjang Sampah, dan perataan
folder. Ubah nama massal. Duplikat, salin atau pindahkan ke panel lain, dan tempel teks atau
gambar yang disalin sebagai file baru. Bandingkan folder di kedua panel (<kbd>Shift</kbd>+<kbd>F2</kbd>): apa yang tidak ada di folder
satunya, atau lebih baru, lebih lama, atau berbeda ukurannya akan ditandai, "Pilih yang berbeda" memilih apa yang perlu
disalin, dan "Bandingkan juga isi panel" membaca file yang masih terlihat sama. Selisih waktu dua detik
dianggap sama (FAT menyimpannya dengan ketelitian dua detik), tetapi drive FAT atau exFAT bisa menyimpan waktu lokal:
file yang disalin ke sana sebelum pergantian daylight saving bisa tampak satu jam lebih baru atau lebih lama. Menu konteks Explorer lengkap dengan Send to, seret dan lepas dengan Explorer,
desktop, browser, dan Outlook, serta target lepas pada tab, folder tersemat, folder, dan program. Kirim
file ke komputer Anda yang lain dengan [Ferry](#ferry), dan unduh dengan [HyperDownload](#hyperdownload).

**Arsip.** ZIP, 7z, RAR, keluarga tar, dan ISO terbuka seperti folder, termasuk ZIP, 7z,
dan RAR yang dilindungi kata sandi. Tambah, hapus, dan ganti nama di dalam ZIP, 7z, dan tar. Buat ZIP, 7z, dan tar.zst dengan semua
core. Pembacaan dilakukan oleh [rarchive](https://github.com/gelenmedya/rarchive), mesin kami sendiri yang murni
Rust (juga [ada di crates.io](https://crates.io/crates/rarchive)): ia mendekode arsip WinRAR 1.3 GB
sepuluh kali lebih cepat daripada UnRAR.

**Konversi.** Klik kanan › Konversi menulis gambar (masukan JPEG, PNG, WebP, AVIF, GIF, ICO, JPEG XL, SVG,
dan RAW kamera), suara (masukan MP3, AAC, FLAC, WAV, AIFF, OGG, Opus), video (MP4, suara saja,
GIF animasi, satu frame sebagai gambar), dokumen (Markdown, HTML, dan teks ke PDF dan DOCX; DOCX, ODT, dan EPUB ke PDF, teks, Markdown, dan HTML; gambar menjadi satu PDF, halaman PDF menjadi gambar), tabel (CSV, TSV, XLSX, ODS, JSON, HTML, Markdown), dan arsip
(menjadi ZIP, 7z, atau tar.zst) dalam format lain, di samping file aslinya. Kodenya milik kami; untuk AAC dan video
dipakai encoder bawaan Windows. Klik tengah pada file membuka cincin berisi format yang bisa dituju;
<kbd>Shift</kbd>+klik menanyakan opsi format tersebut (kualitas, bitrate, dan sebagainya) dan bisa menyimpannya
sebagai bawaan. `rustyfiles convert <files> --to <format>` melakukan hal yang sama dari terminal.

**Windows.** Bisa dijadikan manajer file default: folder, <kbd>Win</kbd>+<kbd>E</kbd>, PC ini,
dan Keranjang Sampah terbuka di rustyfiles. Secara opsional, dialog Open, Save, dan Select folder milik aplikasi lain
juga terbuka di rustyfiles (Pengaturan › rustyfiles dan Windows), dan tombol sematkan di sana menyimpan folder awal untuk tiap
aplikasi. Gambar dan video yang dibuka di Photos atau aplikasi Store lain disertai foldernya, sehingga tombol
Previous dan Next-nya berfungsi. Jalur `/select,` dan `shell:` milik Explorer berfungsi. Mica, mode gelap, dan
warna aksen sistem. Saat game atau render membuat GPU penuh, penggambaran pindah ke CPU dan kembali
lagi tanpa kedipan. Pengaturan punya tiga belas kategori, dan Penyiapan cepat di Beranda mendaftar hal-hal yang membuat
rustyfiles paling bermanfaat, masing-masing cukup sekali klik. Pembaca layar membacakan daftar file, tab, sidebar,
toolbar, serta jendela Open dan Save.

**Perintah di bilah alamat.** Seperti di Explorer: tekan <kbd>Ctrl</kbd>+<kbd>L</kbd>, ketik `cmd`,
`powershell`, `wt`, atau `code .` lalu tekan <kbd>Enter</kbd>. Teksnya pertama-tama dianggap sebagai lokasi (jalur,
drive, `%VAR%`, `shell:`); folder atau file dengan nama itu di folder yang sedang terbuka selalu diutamakan.
Hanya jika lokasi seperti itu tidak ada, kata pertamanya dicari sebagai program, sebagaimana kotak Run,
lalu dijalankan di folder yang sedang terbuka. Tidak ada yang dijalankan dari saran pelengkapan otomatis, dan tidak pernah meminta
hak administrator. Sebuah sakelar di Pengaturan › Tampilan › Bilah alat dan bilah alamat bisa mematikannya.

**Menata.** Aturan untuk sebuah folder: kondisi berdasarkan nama, ekstensi, jenis, ukuran, dan umur, serta satu tindakan
(pindahkan, pindahkan ke folder yang dibuat dari templat, ubah nama, atau buang ke Keranjang Sampah). Saat dijalankan manual,
setiap langkah ditampilkan dalam pratinjau dan tidak ada yang dipindahkan sebelum Anda menekan Apply, dan hasilnya bisa diurungkan. Tidak ada yang dihapus
permanen dan tidak ada yang ditimpa. Aturan yang berjalan sendiri dimatikan secara bawaan.

**Pencarian.** Pencarian cepat (<kbd>Alt</kbd>+<kbd>Space</kbd>) menemukan aplikasi, file dan folder, bookmark
browser, serta halaman pengaturan Windows. Yang sering Anda buka muncul paling atas, dan yang pernah Anda pilih untuk
huruf yang sama menjadi baris pertama.

**Bahasa.** Ada 49, mengikuti bahasa tampilan sistem (atau pilih sendiri di Pengaturan › Sistem). Antarmukanya ditulis dalam bahasa Turki dan Inggris; bahasa lain berawal dari istilah yang dipakai komunitas
Files dan selanjutnya diterjemahkan oleh mesin. Nama dan teks dari kanan ke kiri terbaca dari kanan
ke kiri (berkat @ialhabbal); dalam bahasa Arab, Ibrani, dan Persia jendelanya juga dicerminkan, kecuali pulau-pulau Dock, dan Anda bisa memilih sisinya sendiri. Koreksi sangat diterima:
setiap bahasa adalah satu file JSON di `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles menampilkan folder wallpaper Windows dalam tampilan kisi, salah satunya dipilih dan ditampilkan di panel pratinjau di kanan, di atas latar HyperGlass" src="grid.png" width="100%">

## DirectLook

Pilih file lalu tekan <kbd>Space</kbd>: video dan audio dengan pemutarnya sendiri, gambar, teks dan
kode, isi arsip, serta kartu detail untuk jenis lainnya. Tombol panah berpindah di dalam
folder selagi DirectLook tetap terbuka; pilih dua file lalu tekan <kbd>Space</kbd> untuk membandingkannya. Teks bisa
dipilih dan disalin. DirectLook berjalan sebagai program tersendiri, jadi video berat tidak pernah membebani manajer
file, dan jika Anda menyalakannya, ia juga berfungsi di Explorer dan di desktop (Pengaturan › Pratinjau).

## Ferry

Kirim file dan folder ke rustyfiles di komputer Anda yang lain dalam jaringan yang sama, seperti cara kerja
AirDrop: klik kanan › **Kirim dengan Ferry**. Mati sampai Anda menyalakannya di Pengaturan › Add-on › Ferry.

<img alt="Pengaturan › Ferry dengan dua perangkat di sekitar, sebuah PC Windows yang sudah dipasangkan beserta kecepatan terukurnya dan sebuah MacBook dengan kecepatan perkiraan; notifikasi Windows menanyakan apakah akan menerima file dari MacBook, dan bilah status menampilkan transfer yang sudah 61 persen" src="ferry.png" width="100%">

<sub>Gambar Pengaturan › Ferry dengan perangkat rekaan, memakai kata-kata dan tata letak aplikasi itu sendiri.</sub>

<details>
<summary><b>Cara kerja Ferry</b></summary>

- Terenkripsi ujung ke ujung (QUIC dengan TLS 1.3), langsung dari perangkat ke perangkat: tanpa server, tanpa akun,
  tidak ada yang keluar dari jaringan Anda.
- Pasangkan perangkat seperti memasangkan Bluetooth: keduanya menampilkan kode enam angka yang sama. File dari perangkat
  yang sudah dipasangkan bisa masuk tanpa bertanya; selain itu Anda ditanya dulu lewat notifikasi.
- Anda memilih siapa yang bisa melihat komputer Anda: tidak seorang pun, perangkat yang sudah dipasangkan (bawaan), atau semua orang selama
  sepuluh menit. Selama Pengaturan › Ferry terbuka, semua orang bisa melihatnya, agar perangkat baru dapat menemukannya.
- Transfer yang terputus dilanjutkan dari tempat berhentinya, dan setiap file diperiksa sebelum diberi
  nama aslinya. File yang diterima ditandai sebagai hasil unduhan, sehingga SmartScreen akan bertanya sebelum program di antaranya
  dijalankan.
- Setiap perangkat menampilkan perkiraan kecepatan, dan **Uji kecepatan** mengukurnya ke dua arah dalam beberapa detik.
- Aplikasi macOS memakai protokol yang sama, yang dituliskan di [docs/nearby-protocol.md](../nearby-protocol.md).
  Windows Firewall mungkin menanyakan soal Ferry: izinkan untuk jaringan privat.

</details>

## HyperDownload

Pengelola unduhan milik rustyfiles sendiri, berupa add-on: Pengaturan › Add-on › HyperDownload › **Instal**. Satu
file diunduh lewat banyak koneksi sekaligus, bisa dijeda dan dilanjutkan dari tempat berhentinya, torrent dan tautan magnet,
halaman Downloads, serta video yang bisa diputar di DirectLook sebelum selesai diunduh. Ini program
terpisah ([sumber](https://github.com/gelenmedya/hyperdownload), MIT), diunduh hanya saat Anda mengklik
Instal, diperiksa dulu terhadap SHA-256-nya, dan bisa dihapus kapan saja.

## Add-on

Pengaturan › Add-on punya lebih banyak lagi, dipasang dengan cara yang sama. Buatan kami (MIT):

- **hyperdrive**: folder cloud lewat rclone, Google Drive, OneDrive, Dropbox, dan lainnya
  ([sumber](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: tangkapan layar sebagian yang bisa Anda tandai sebelum disalin (panah, bentuk, teks, nomor, buram,
  sorotan, potong) dan GIF pendek ([sumber](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: pengelola tugas yang jendelanya tidak pernah macet, yang bisa dibuka Dock sebagai pengganti
  Task Manager Windows ([sumber](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: pengatur nada untuk seluruh Windows, dengan bass, treble, lebar stereo, dan kurva parametrik
  ([sumber](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: terminal GPU untuk Windows, eksperimental ([sumber](https://github.com/gelenmedya/inalterm)).

Add-on dari komunitas didaftar di sampingnya, masing-masing bertanda Komunitas, beserta sumbernya. Halamannya
berupa toko: daftar yang barisnya bisa dibuka untuk melihat detail, dengan bagian Tema yang memasang tema warna dan
langsung menerapkannya.

## Di Windows: HyperGlass (hanya GPU), Dock, dan desktop

Mati secara bawaan, masing-masing dengan sakelarnya sendiri. Dock dan desktop tidak lagi eksperimental; mode shell, di bawah, masih eksperimental. Tolong laporkan apa yang Anda temukan. Dalam tiga dari empat cara menjalankan rustyfiles (Pengaturan › rustyfiles dan Windows › Cara rustyfiles berjalan), Explorer tetap berjalan di bawahnya dan tidak ada bagian Windows di disk yang dihapus atau diganti. Cara
keempat, rustyfiles sebagai shell Windows (eksperimental), tidak menjalankan Explorer saat masuk; sebuah penjaga kecil mengembalikan
Explorer jika ada yang salah, dan mencopot pemasangan mengembalikan semuanya.

<img alt="Desktop dengan Dock rustyfiles di bagian bawah (tiga pulau: Start dan pencarian, aplikasi yang disematkan dan sedang berjalan, tray dan jam), panel Start milik Dock terbuka di kiri dengan aplikasi tersemat dan file terbaru, HyperSearch di tengah dengan aplikasi yang ditemukan untuk adobe, dan pusat kontrol di kanan dengan Wi-Fi, Bluetooth, Ethernet, lagu yang sedang diputar, volume, dan kecerahan" src="shell.png" width="100%">

<sub>Start, HyperSearch, dan pusat kontrol, digabung dari tiga tangkapan layar desktop yang sama (ketiganya tidak terbuka sekaligus).</sub>

<details>
<summary><b>Fungsi tiap bagian</b></summary>

- **HyperGlass** (Pengaturan › Tampilan › Kaca dan transparansi) adalah jenis latar kelima: latar jendela berupa kaca yang
  membiaskan dan mengaburkan apa yang ada di belakangnya. Hanya GPU: dengan perender CPU, atau pada kartu grafis tanpa
  Direct3D 11, Acrylic dipakai sebagai gantinya.
- **Dock** (Pengaturan › Dock dan desktop, satu sakelar) menempatkan tiga pulau kaca di bagian bawah setiap monitor (atau di tepi lain, jika Anda mau) sebagai pengganti taskbar Windows: panel Start dan pencarian sendiri, aplikasi yang berjalan dan disematkan dengan
  pratinjau jendela, ikon tray, pusat kontrol, dan panel notifikasi. Selama Dock menyala, satu ketukan
  tombol Windows membuka Start milik Dock dan <kbd>Alt</kbd>+<kbd>Tab</kbd> membuka pengalih jendelanya.
  Matikan Dock dan milik Windows kembali.
- **Desktop** yang digambar rustyfiles datang bersama Dock: wallpaper dan ikon Anda, dengan opsi
  sudut membulat.
- **Gaya Dock** (Pengaturan › Dock dan desktop › Tampilan Dock): pulau terpisah atau satu bilah, dan aplikasi bisa diletakkan tepat di samping
  Start dan pencarian.
- **HyperIsland** (Pengaturan › Dock dan desktop › Aplikasi, mati secara bawaan): sebuah kapsul muncul di atas pulau tengah untuk
  menampilkan apa yang baru berubah: volume, kecerahan, lagu yang baru diputar (dengan bilah posisi),
  headset, pengisi daya, bahasa keyboard, drive USB yang aman dilepas, serta penyalinan, pemindahan,
  dan unduhan yang lama beserta kemajuannya.
- **Panel emoji dan riwayat papan klip.** <kbd>Win</kbd>+<kbd>.</kbd> membuka panel kami sendiri berisi emoji,
  kaomoji, dan simbol, dengan pencarian dalam bahasa Anda, mengikuti tema dan material jendela Anda. Dalam mode
  shell, <kbd>Win</kbd>+<kbd>V</kbd> menampilkan riwayat papan klip, dengan gambar kecil dari setiap gambar
  yang disalin. Nyalakan di Pengaturan › Keyboard dan mouse › Pintasan di mana-mana.
- **Sebagai shell.** Tanpa Explorer, <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd>, dan
  <kbd>Win</kbd>+<kbd>Space</kbd> berfungsi, Pengaturan Windows bisa terbuka, dan tangkapan layar sebagian diambil dengan
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, tombol di pusat kontrol, atau `rustyfiles --snip`;
  notifikasinya bisa menyalin teks dalam gambar, dibaca oleh OCR bawaan Windows.
- **HyperMouse** (mati secara bawaan): gerakan penunjuk tampak kabur, dan penunjuk membesar
  saat Anda menggoyangkan mouse. Efek kabur gerakan ini terinspirasi dari ide [zox](https://github.com/Tcpzox).
- **Kecerahan untuk setiap monitor.** Windows hanya punya penggeser untuk layar bawaan laptop; pusat kontrol
  Dock punya satu untuk tiap monitor. Monitor eksternal diatur lewat DDC/CI, yang didukung hampir semua
  monitor desktop keluaran lima belas tahun terakhir melalui DisplayPort, HDMI, dan DVI. Jika sebuah monitor tidak
  punya penggeser, periksa apakah DDC/CI aktif di menu monitor itu; sebagian dock, switch KVM, dan adaptor tidak
  meneruskannya.

</details>

## macOS (beta)

Manajer file yang sama, digambar secara native dengan AppKit dan Liquid Glass di atas inti Rust yang sama: tab,
panel ganda, semua tampilan, Quick Look dengan <kbd>Space</kbd>, arsip sebagai folder, ubah nama massal, penggunaan disk,
Shelf, tag warna, status Git, Connect to Server, Ferry, dan 49 bahasa yang sama. Dock,
desktop, HyperSearch, dan DirectLook untuk saat ini hanya ada di Windows, dan versi Mac dari HyperDownload menyusul dalam
rilisnya sendiri. Mac Apple silicon dan Intel dengan macOS 26 (Tahoe). Ia memperbarui dirinya seperti aplikasi Windows.

## Linux (beta)

Manajer file ini di Linux, dari kode yang sama: tab, panel ganda, berbagai tampilan, arsip sebagai folder,
DirectLook dengan <kbd>Space</kbd>, pencarian, dan tema ikon Freedesktop, di Wayland dan X11. Paket untuk
x86-64 dan ARM disertakan di setiap rilis: .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE), dan
AppImage untuk distro lainnya, di halaman [Releases](https://github.com/gelenmedya/rustyfiles/releases).
Dock, desktop, dan bagian shell lainnya hanya untuk Windows. Masalah yang sudah diketahui: pada sebagian grafis Intel,
teks tampil sebagai kotak putih ([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)). Laporan
sangat diterima di kanal #linux-beta di [Discord](https://discord.gg/rustyfiles) atau sebagai issue.

<a id="install"></a>

## Instalasi

> **Unduh rustyfiles hanya dari Releases di repositori ini, [rustyfiles.com](https://rustyfiles.com), Scoop, Homebrew, atau [SourceForge](https://sourceforge.net/projects/rustyfiles/).** rustyfiles.org dan situs tiruan lainnya bukan milik kami: rustyfiles.org menyajikan salinan berisi penambang mata uang kripto tersembunyi ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [Unduh rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(sekitar 50 MB) lalu buka. Jika Windows menampilkan "Windows protected your PC", klik **More info**, lalu
**Run anyway**: penginstalnya belum ditandatangani kode, dan setiap rilis dipindai di
[VirusTotal](https://www.virustotal.com) (laporannya ditautkan di akhir catatan rilis).
rustyfiles akan terbuka sendiri dan ada di menu Start Anda. Tidak perlu kata sandi administrator; pembaruan terpasang
diam-diam di latar belakang.

**macOS (beta).** [Unduh rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg),
buka, lalu seret rustyfiles ke Applications. Aplikasinya sudah ditandatangani dan dinotarisasi oleh Apple, jadi terbuka seperti
aplikasi Mac lainnya.
Atau lewat [Homebrew](https://brew.sh), dari [tap](https://github.com/gelenmedya/homebrew-rustyfiles) miliknya:

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, portabel, ARM64, manajer file default, mencopot pemasangan</b></summary>

**Dengan [Scoop](https://scoop.sh):**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**Portabel atau ARM64:** zip portabel dan penginstal ARM64 (`rustyfiles-win-arm64-Setup.exe`) tersedia
di halaman [Releases](https://github.com/gelenmedya/rustyfiles/releases). Windows 11 disarankan; rustyfiles
juga berjalan di Windows 10, tetapi lebih jarang diuji di sana dan beberapa tampilan khas Windows 11 (seperti Mica) diganti dengan tampilan polos.
Paket Linux (.deb, .rpm, dan AppImage, untuk x86-64 dan ARM) ada di halaman yang sama: lihat [Linux (beta)](#linux-beta).

**Folder dan <kbd>Win</kbd>+<kbd>E</kbd> di rustyfiles:** nyalakan Pengaturan › rustyfiles dan Windows › **Buka folder, Win+E, dan File Explorer di rustyfiles**. Anda bisa mematikannya kapan saja.

**Copot pemasangan** seperti aplikasi lain, dari Pengaturan Windows › Apps. Semua yang diubah rustyfiles kembali ke
File Explorer.

**Dialog Open/Save di aplikasi lain gagal atau crash** setelah file rustyfiles terhapus tanpa
dicopot dengan benar (pemindai virus, pembaruan yang rusak)? Menjalankan rustyfiles lagi akan memperbaikinya. Jika ia tidak bisa
dijalankan lagi, perintah PowerShell ini mengembalikan dialog bawaan Windows ke semua aplikasi:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**Tidak ada folder yang bisa dibuka lagi** ("Windows cannot access the specified device, path, or file") setelah
pemindai virus menghapus file rustyfiles? Entri yang mengarahkan folder ke rustyfiles masih ada dan
menunjuk ke program yang sudah hilang. Buka PowerShell (Win+R, `powershell`) lalu kembalikan folder ke File
Explorer:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
if ((Get-ItemProperty "HKCU:\Software\Classes\Directory\shell\open\command" -ErrorAction SilentlyContinue)."(default)" -like "*rustyfiles*") {
    Remove-Item -Recurse "HKCU:\Software\Classes\Directory\shell\open"
    reg delete "HKCU\Software\Classes\Directory\shell" /ve /f
}
```

</details>

<details>
<summary><b>Membangun dari sumber</b></summary>

Anda memerlukan [Rust](https://rustup.rs) 1.100 atau lebih baru dan Visual Studio Build Tools dengan
workload "Desktop development with C++" (salah satu dependensi, zstd, mengompilasi kode C).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles` menjalankannya tanpa menginstal. Aplikasi macOS berada di `macos/` dan
`crates/rf-mac`, di luar workspace Windows.

</details>

**Ada pertanyaan atau ide?** Mampir dan sapa kami di [Discord](https://discord.gg/rustyfiles), atau kunjungi
[rustyfiles.com](https://rustyfiles.com).

## Di balik layar

<details>
<summary><b>Keyboard</b></summary>

| Tombol | Tindakan |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Tab baru, tutup tab, buka lagi tab yang ditutup |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> atau <kbd>Alt</kbd>+<kbd>D</kbd> | Bilah alamat |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Cari (<kbd>Enter</kbd> mencari di subfolder juga) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> atau <kbd>F1</kbd> | Palet perintah |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | Temukan folder yang pernah dikunjungi, temukan tab |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Detail, kisi, kolom, kartu, daftar, Foto |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | Panel ganda, pindah panel |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | Salin, pindahkan ke panel lain |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | Bandingkan kedua panel |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | Duplikat |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | Panel pratinjau, sidebar |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | Ubah nama (ubah nama massal jika beberapa item dipilih) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Urungkan, ulangi |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Tampilkan item tersembunyi |

Setiap pintasan bisa diubah di Pengaturan › Keyboard dan mouse: klik sebuah perintah, lalu tekan tombol barunya.

</details>

<details>
<summary><b>Susunan proyek</b></summary>

| Crate | Isinya |
|---|---|
| `crates/rf-app` | Antarmuka Windows, dan dua programnya: `rustyfiles` dan `directlook` (`src/look/`) |
| `crates/rf-win` | Integrasi Windows dan shell, mesin operasi file |
| `crates/rf-core` | Model yang dipakai kedua platform: lokasi, riwayat, entri, format |
| `crates/rf-archive` | Operasi arsip: jelajahi, ekstrak, buat, edit |
| `crates/rf-nearby` | Ferry, dipakai bersama aplikasi macOS |
| `crates/rf-convert` | Inti pengonversi: apa bisa diubah menjadi apa, dan penulisannya |
| `crates/rf-launcher` | `rustyfiles.exe` kecil yang diletakkan penginstal di samping aplikasi |
| `crates/rf-linux` | Port Linux, masih dikerjakan |
| `crates/rf-player` | Pemutar video dan audio DirectLook |
| `crates/rustdecoder` | Mesin video kami sendiri, masih dikerjakan: MP4/MOV dan MKV/WebM; H.264, HEVC, VP9, dan AV1 didekode di kartu grafis lewat D3D11 Video, bit-exact dengan ffmpeg / dav1d dalam pengujiannya; ProRes dan DNxHR di CPU; audio dan sinkronisasi A/V ([desain](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | Aplikasi macOS (AppKit) dan jembatannya ke inti Rust |

Antarmuka Windows dibangun dengan [GPUI](https://gpui.rs), framework di balik editor Zed. GPUI dipakai melalui fork kami sendiri; apa yang ditambahkannya ada di FORK.md: [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>Variabel lingkungan</b></summary>

| Variabel | Efek |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu`, atau `auto` | Memaksa tempat jendela digambar |
| `RUSTYFILES_CONFIG_DIR` = folder | Menyimpan pengaturan di folder lain (pemakaian portabel) |
| `RUSTYFILES_MULTI_INSTANCE=1` | Mengizinkan beberapa salinan sekaligus (pengujian) |
| `GPUI_FRAME_LOG` = file | Mencatat waktu frame ke file itu |
| `RUSTYFILES_LOOK_TRACE=1` | Mencatat waktu-waktu DirectLook ke stderr |
| `RUSTYFILES_MUTE=1` | DirectLook memutar tanpa suara (pengujian) |

Pengaturan disimpan di `%APPDATA%\rustyfiles\settings.toml`, sedangkan milik DirectLook di `directlook.toml` di
sebelahnya.

</details>

<details>
<summary><b>Cara pembuatannya</b></summary>

rustyfiles ditulis dengan alat coding AI, dan itu bukan rahasia. Seorang developer memutuskan apa yang
dibuat dan bagaimana perilakunya, mencoba setiap perubahan di PC sungguhan (dua monitor, pekerjaan sehari-hari), dan
menolak yang tidak lolos. AI menulis sebagian besar kodenya; AI tidak memutuskan apa yang dirilis.

Yang menjaga semua itu tetap jujur:

- **Pengujian.** Lebih dari 4,000 pengujian otomatis dijalankan sebelum setiap perubahan di-push.
- **Pengukuran.** Angka kecepatan berasal dari pengujian yang tertanam di aplikasi (Pengaturan › Sistem › Diagnostik),
  sehingga siapa pun bisa memeriksanya di mesin sendiri.
- **Laporan.** Bug datang dari orang-orang yang memakainya. Setiap issue dijawab, perbaikannya dikerjakan secara
  terbuka, dan pelapornya diminta mencoba sebelum issue ditutup.
- **Kodenya.** Semuanya ada di sini di bawah lisensi MIT, untuk dibaca dan dinilai.

Mengapa Rust: manajer file harus tetap cepat dengan 100,000 file dalam satu folder dan tidak boleh pernah menghilangkan data
siapa pun. Rust memberi kecepatan tanpa garbage collector dan menyingkirkan seluruh golongan crash sebelum sempat
dirilis. rustyfiles adalah aplikasi baru yang ditulis dari nol, bukan penulisan ulang Explorer; ia berjalan berdampingan dengan
Explorer dan tidak mengubah apa pun milik Windows di disk.

</details>

## Status

rustyfiles masih muda, dan pembuatnya memakainya setiap hari sebagai pengganti Explorer. Aplikasi macOS adalah beta
pertama di atas inti yang sama, dan port Linux sedang tumbuh di main. Laporan bug dan pull request sangat diterima.

## Di media

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, Desember 2026
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, Desember 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, Desember 2026
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, Desember 2026

## Terdaftar di

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), sebagai alternatif File Explorer
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), di bagian Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), di bagian File manager
- [Scoop](https://scoop.sh), dari bucket miliknya sendiri (lihat [Instalasi](#install))
- [Homebrew](https://brew.sh), dari tap miliknya sendiri (lihat [Instalasi](#install))

## Kontributor

Lebih dari seratus orang telah mengirimkan kode ke rustyfiles. Yang paling banyak berbuat sejauh ini: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

Orang-orang berikut menemukan dan melaporkan masalah keamanan secara privat, sehingga bisa diperbaiki sebelum diketahui orang lain: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

Semua yang pernah membuka issue, menguji beta, atau menjawab seseorang di Discord juga bagian dari ini. Daftar lengkapnya ada di [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## Pendukung

rustyfiles gratis dan akan tetap gratis. Orang-orang ini mendukung pengerjaannya di [GitHub Sponsors](https://github.com/sponsors/gelenmedya) dan [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Terima kasih!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## Ucapan terima kasih

rustyfiles berdiri di atas karya orang lain, dan meminjam banyak ide di sepanjang jalan.

[Files](https://github.com/files-community/Files) menunjukkan seperti apa manajer file modern untuk Windows
bisa dibuat. Kumpulan fiturnya menjadi daftar periksa kami, pengaturan dan tata letaknya membentuk milik kami, dan caranya
menggantikan Explorer sebagai manajer file default menjadi panduan kami. Terima kasih kepada komunitas Files.

[GPUI](https://gpui.rs), framework UI milik editor [Zed](https://github.com/zed-industries/zed),
menggambar setiap piksel rustyfiles di Windows dengan GPU dan memungkinkan adanya jendela secepat ini. Terima kasih
kepada tim Zed yang telah membuat dan membagikannya, dan kepada [Longbridge](https://github.com/longbridge)
atas komponen yang kami pakai di versi-versi terdahulu.

DirectLook mengikuti gagasan Quick Look di macOS, dan [QuickLook](https://github.com/QL-Win/QuickLook)
karya Paddy Xu, yang lebih dulu membawanya ke Windows. rarchive mempelajari format RAR dari kode sumber UnRAR
karya Alexander Roshal.

Dibangun dengan [windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(instalasi dan pembaruan), ikon [Lucide](https://lucide.dev), [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify), dan masih banyak crate lainnya. Gambar-gambarnya memakai
[Bricolage Grotesque](https://github.com/ateliertriay/bricolage) karya Atelier Triay,
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans), dan
[Doto](https://fonts.google.com/specimen/Doto). Font antarmuka bawaan Inal Sans adalah
[Cal Sans UI](https://github.com/calcom/sans-ui) karya Mark Davis, diganti namanya dan diberi hinting (SIL OFL 1.1, di
`crates/rf-app/assets/fonts`).

## Kebijakan penandatanganan kode

Penandatanganan kode gratis disediakan oleh [SignPath.io](https://about.signpath.io), sertifikat oleh [SignPath Foundation](https://signpath.org).

Hanya file yang dibangun dari repositori ini oleh alur kerja rilis GitHub Actions-nya yang ditandatangani, dan setiap rilis disetujui secara manual sebelum
ditandatangani. Program dari proyek lain yang disertakan bersama rustyfiles tidak kami tandatangani.

- Committer dan peninjau: [gelenmedya](https://github.com/gelenmedya). Pull request dari kontributor lain ditinjau olehnya
  sebelum digabungkan.
- Pemberi persetujuan: [gelenmedya](https://github.com/gelenmedya).

Privasi: rustyfiles tidak memiliki telemetri. Program ini tidak akan mengirimkan informasi apa pun ke sistem lain di jaringan kecuali diminta
secara khusus oleh pengguna atau orang yang menginstal atau menjalankannya. Koneksi yang bisa dibuatnya, dan cara mematikan masing-masing, tercantum dalam
[kebijakan privasi](../../PRIVACY.md).

## Lisensi

MIT, lihat [LICENSE](../../LICENSE). Fork GPUI tetap memakai lisensi Apache-2.0 milik Zed di repositorinya sendiri.
