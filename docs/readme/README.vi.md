<p align="center">
  <b>Tiếng Việt</b> ·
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
  <a href="README.nl.md">Nederlands</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>Đây là bản dịch; bản <a href="../../README.md">README</a> tiếng Anh mới là bản chuẩn.</sub></p>

<img alt="rustyfiles: trình quản lý tệp cho Windows và macOS không bao giờ bị đơ. Viết bằng Rust. Minh họa là một cửa sổ rustyfiles đang hiện thư mục 100,000 tệp, mở trong 105 ms" src="cover.png" width="100%">

<p align="center">
  <b>Trình quản lý tệp không bao giờ phải chờ ổ đĩa.</b><br>
  Thẻ, hai ngăn, tệp nén mở như thư mục và xem trước bằng phím <kbd>Space</kbd>.<br>
  Viết từ đầu bằng Rust, cho Windows và nay có cả macOS.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0.1 s</h3>để mở thư mục 100,000 tệp<br><sub>File Explorer: 1.15 s</sub></td>
    <td align="center" width="25%"><h3>17×</h3>sao chép 10,000 tệp nhỏ nhanh hơn<br><sub>1.0 s, File Explorer: 17 s</sub></td>
    <td align="center" width="25%"><h3>0.02 s</h3>để đưa 20,000 tệp vào Thùng rác<br><sub>Bộ máy riêng của Windows: 2.3 s</sub></td>
    <td align="center" width="25%"><h3>10×</h3>xử lý RAR nhanh hơn UnRAR chính thức<br><sub>bộ máy của chính chúng tôi, rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Phiên bản mới nhất" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="Lượt tải" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 và ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 trên Apple silicon và Intel, bản beta" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 và ARM, bản beta" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="Mọi bản phát hành đều được quét trên VirusTotal: liên kết báo cáo nằm ở cuối ghi chú phát hành" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="Giấy phép MIT" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Tải cho Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="Tải cho macOS (beta)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux (beta)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="Tải từ SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="Trang web" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Tham gia Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Tài trợ trên GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Mời tôi một ly cà phê" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Do một người làm ra. Nếu rustyfiles trở thành trình quản lý tệp bạn dùng hằng ngày, mong bạn cân nhắc ủng hộ.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender và một số phần mềm diệt virus khác có thể gắn cờ bản tải về là trojan (ví dụ "Trojan:Win32/Wacatac.B!ml").
> Đây là cảnh báo nhầm.** Đó là phỏng đoán của mô hình học máy về trình khởi chạy nhỏ mà bộ cài đặt (Velopack) đặt cạnh
> ứng dụng. Từ bản 1.1.6, trình khởi chạy này là của chính chúng tôi, được biên dịch từ kho mã này (`crates/rf-launcher`), có trong bộ cài đặt, bản zip portable và
> mọi bản đã cập nhật. Chúng tôi vẫn đang chờ chứng chỉ ký mã của SignPath Foundation để ký mọi bản phát hành. Các tệp đã
> được báo cáo cho Microsoft. Chi tiết và cập nhật ở [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). Nếu Defender hoặc trình duyệt xóa mất tệp tải về, hãy thử [bản mirror trên SourceForge](https://sourceforge.net/projects/rustyfiles/): một số người cho biết cùng bản phát hành đó tải ở đấy không bị cảnh báo.

> [!IMPORTANT]
> **Chỉ tải rustyfiles từ mục [Releases](https://github.com/gelenmedya/rustyfiles/releases) của kho mã này, từ
> [rustyfiles.com](https://rustyfiles.com) (trang này dẫn về đây), từ [bucket Scoop](https://github.com/gelenmedya/scoop-rustyfiles) hoặc từ [bản mirror trên SourceForge](https://sourceforge.net/projects/rustyfiles/) của dự án.**
> Các bản đã cài tự cập nhật từ Releases. Những trang như rustyfiles.org và các bản sao kho mã này dưới tài khoản khác
> không phải của tôi, và tệp mà rustyfiles.org cho tải không phải tệp của chúng tôi. Không ai thuộc rustyfiles sẽ bảo bạn dán lệnh vào
> PowerShell hay hộp Run để cài đặt hoặc sửa lỗi: bình luận hay tin nhắn nào làm vậy đều là mã độc. GitHub hiện mã SHA-256 của từng tệp phát hành
> ngay bên cạnh, và ghi chú của mỗi bản phát hành đều kết thúc bằng kết quả quét VirusTotal.
> rustyfiles không có nhóm hay kênh nào trên Telegram: nhóm nào mời dùng bản "beta" ở đó đều không phải của chúng tôi. Ngoài GitHub, bạn có thể tìm chúng tôi trên [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/) và [YouTube](https://www.youtube.com/@rustyfilesapp).

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles trên Trendshift: kho mã nổi bật trong ngày" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles trên Trendshift: kho mã Rust nổi bật trong ngày" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Không bao giờ chờ ổ đĩa</b><br>
      Liệt kê tệp, biểu tượng, hình thu nhỏ, menu ngữ cảnh và mọi thao tác sao chép đều chạy ngoài luồng của cửa sổ.
      Một thư mục chia sẻ mạng chậm hay thư mục 100,000 tệp cũng không làm nó đơ được.
    </td>
    <td width="33%" valign="top">
      <b>Việc của Explorer, làm nhanh hơn</b><br>
      Thẻ, hai ngăn, tệp nén dùng như thư mục, chỉ mục tên để tìm tức thì, đổi tên hàng loạt, hoàn tác,
      và bộ máy sao chép riêng: nhanh hơn File Explorer 17 lần với tệp nhỏ.
    </td>
    <td width="33%" valign="top">
      <b>Miễn phí và là của bạn</b><br>
      Không tài khoản, không quảng cáo, không gửi gì đi đâu. Giấy phép MIT, từng dòng mã đều có ở đây để bạn đọc.
      Bản cập nhật được cài âm thầm trong nền.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles đang hiện thư mục Projects ở chế độ xem Chi tiết, có các thẻ, thanh đường dẫn và các thư mục đã ghim ở thanh bên; cửa sổ là lớp kính trên hình nền màn hình" src="projects-light.png" width="100%">
</picture>

<sub>Windows, với nền HyperGlass, chỉ dùng GPU (Cài đặt › Giao diện › Kính và độ trong suốt). Mặc định là Mica, như trong Explorer.</sub>

## Nhanh đến đâu

<img alt="Mở thư mục: rustyfiles so với File Explorer, Files, Arke và Sigma" src="compare-speed.png" width="100%">

Thư mục 100,000 tệp mở trong 101 ms khi rustyfiles đang chạy nền (Cài đặt › rustyfiles và Windows), và trong 237 ms khi
ứng dụng khởi động từ đầu; File Explorer mất 1.15 s. rustyfiles nhanh nhất trong mọi trình quản lý tệp chúng tôi đã đo, kể cả Arke,
ở mọi thư mục, cả khi khởi động từ đầu lẫn khi đang chạy nền. Các con số lấy từ bài kiểm tra tốc độ tích hợp sẵn
trong ứng dụng, Cài đặt › Hệ thống › Chẩn đoán, nên bạn có thể tự kiểm chứng trên máy của mình.

<details>
<summary><b>Toàn bộ số đo và cách đo</b></summary>

#### Mở thư mục

Thời gian từ lúc khởi động ứng dụng đến khi danh sách của thư mục đứng yên, trong cửa sổ mới. Lấy trung vị của ba lần chạy sau một lần chạy làm nóng; thư mục
và các chương trình đã nằm sẵn trong bộ nhớ đệm tệp của Windows đối với mọi ứng dụng. "Chạy nền": tiến trình của ứng dụng đang chạy sẵn, như
rustyfiles, Arke và Files mặc định vẫn giữ (rustyfiles: Cài đặt › rustyfiles và Windows › Tiếp tục chạy ở chế độ nền khi đóng cửa sổ). "Từ đầu":
không có tiến trình nào của ứng dụng đang chạy.

| Thư mục | rustyfiles, chạy nền | rustyfiles, từ đầu | File Explorer | [Files](https://files.community) (chạy nền) | [Arke](https://github.com/Koimsurai/Arke), chạy nền | Arke, từ đầu | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Thư mục trống | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1,000 tệp | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10,000 tệp | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 100,000 tệp | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 2,000 ảnh | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| Bộ nhớ khi đang liệt kê 100,000 tệp | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) khởi động trong 346 ms; không thể chỉ định cho nó thư mục cần mở,
nên nó không có dòng riêng. Đo trên một máy (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11): rustyfiles 1.1.5, Files 4.3 và
Arke 0.12 ngày 2026-12-08; File Explorer (trừ thư mục trống), Explorer++ và Double Commander ngày 2026-12-02. Bộ nhớ là private working set của
chính tiến trình cửa sổ (con số trong Task Manager); với ứng dụng có nhiều tiến trình thì chỉ tính tiến trình đó.

#### Thư mục 100,000 tệp liên tục thay đổi

Thư mục đang mở, một tệp được chọn, rồi khoảng 1,000 tệp bị đổi tên mỗi giây trong nền
suốt 5 giây:

| | |
|---|--:|
| Từ lúc khởi chạy đến khi liệt kê xong thư mục (100,001 tệp) | 315 ms |
| Danh sách cập nhật theo thay đổi | mỗi ~750 ms |
| Đọc lại thư mục (luồng nền) | ~70 ms |
| Công việc trên luồng giao diện cho mỗi lần cập nhật | 7–8 ms |
| Vùng chọn và con trỏ | vẫn ở đúng tệp đã chọn |

Thời gian khung hình khi cuộn cùng thư mục đó xuống rồi lên trong 7.7 s, vùng chọn (và do đó cả
ngăn xem trước) di chuyển mỗi nửa giây, khoảng 680 tệp bị đổi tên mỗi giây trong nền, trên màn hình
200 Hz:

| | trung vị | p95 | p99 | tệ nhất |
|---|--:|--:|--:|--:|
| Chi phí mỗi khung hình trên luồng giao diện | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| Khoảng cách giữa các khung hình | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

2,182 khung hình trong 7.7 s; chỉ một khoảng trống dài hơn một khung hình 60 Hz. Bạn có thể tự đo bằng
`RUSTYFILES_TRACE_LIVE=1` và `RUST_LOG=warn,rf_app=info`, và ghi log khung hình bằng
`GPUI_FRAME_LOG=frames.tsv`.

#### Thẻ mới trong cửa sổ đang mở

| Thư mục | Thời gian đến khi danh sách ổn định |
|---|--:|
| 1,000 tệp | ~48 ms |
| 10,000 tệp | ~46 ms |
| 100,000 tệp | ~129 ms |

Mỗi thẻ thêm tốn khoảng 3 MB bộ nhớ (1 thẻ: ~32 MB, 25 thẻ: ~103 MB).

#### Tìm theo tên tệp

rustyfiles giữ một chỉ mục tên của các ổ đĩa trong máy và trả lời tìm kiếm từ đó. Tìm "rapor" trong mọi
thư mục con của một thư mục người dùng có 3.6 triệu tệp và thư mục, tính đến khi kết quả
trên màn hình ngừng thay đổi:

| | Thời gian |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| File Explorer | 1.8 s (lần nhanh nhất trong 4 lần chạy; các lần khác mất 11–32 s) |

Chỉ mục chỉ lưu mỗi tên khác nhau một lần: một ổ có 4.8 triệu mục nhưng 490 nghìn
tên khác nhau chiếm 61 MB. Một trình theo dõi thư mục giữ chỉ mục luôn mới khi rustyfiles đang chạy; giữa các lần chạy,
nhật ký thay đổi của NTFS (đọc không cần quyền quản trị) cho biết thư mục nào đã đổi, nên lúc khởi động
chỉ liệt kê lại những thư mục đó: 0.2 s cho ổ C: ở đây, trong khi duyệt toàn bộ mất 30 s. Dữ liệu ứng dụng, bộ nhớ đệm,
`node_modules` và `.git` bị bỏ qua (có thể cho phép từng mục trong Cài đặt › Tìm kiếm › Tìm trong thư mục); tìm kiếm bắt đầu từ bên trong một thư mục như vậy sẽ duyệt ổ đĩa:

| `*.dll` trong `C:\Windows` (342,492 mục, 116,851 thư mục, bộ nhớ đệm đã nóng) | Thời gian |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

Việc tìm kiếm chạy trên sáu luồng ưu tiên nền, nên phần còn lại của máy vẫn phản hồi mượt, và
không đi theo junction, vì vậy kết quả ít hơn 454 mục trùng lặp.

#### Xem trước bằng Space (DirectLook)

| Tệp | Nội dung sẵn sàng, tính từ lúc nhấn phím |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| Mã nguồn, có tô màu cú pháp | 23–44 ms |
| Tệp nén 7z (liệt kê nội dung) | 19–31 ms |
| MP3 (thẻ thông tin, lời bài hát) | 27–32 ms |
| Video H.264, 1080p | khung hình đầu sau 146–185 ms |

#### Tệp nén

Đọc RAR bằng [rarchive](https://github.com/gelenmedya/rarchive), bộ máy của chính chúng tôi, so với
UnRAR chính thức (giải mã và kiểm tra mọi CRC, tệp nén đã nằm trong bộ nhớ đệm):

| Tệp nén | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB, từ điển 32 MB, 195 tệp | 2.79 s | **0.28 s** (10×) |
| 400 MB dạng solid | 0.95 s | **0.21 s** (4.5×) |
| 400 MB, 520 tệp | 1.03 s | **0.063 s** (16×) |

#### Sao chép

<img alt="Sao chép: rustyfiles so với File Explorer, robocopy, FastCopy và TeraCopy" src="copy-speed.png" width="100%">

Từ một SSD NVMe sang ổ khác (C: sang E:), tính đến khi mỗi công cụ báo xong, trung vị của ba lần:

| | rustyfiles | File Explorer / Files (bộ máy của Windows) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10,000 tệp nhỏ (40 MB) | **1.0 s** | 17.0 s | 3.0 s | 5.1 s | 5.3 s |
| 150 ảnh và clip (3.3 GB) | **0.70 s** | 1.32 s | 1.11 s | 0.98 s | 3.02 s |
| Một tệp 4.3 GB | 1.53 s | 1.92 s | 1.73 s | **1.35 s** | 3.41 s |
| 10,000 tệp nhỏ sang SSD không có DRAM (exFAT) | 3.9 s | 44.9 s | **3.6 s** | 32.5 s | 17.4 s |

Trên ổ đĩa quay (kể cả ổ trong hộp USB), rustyfiles sao chép từng tệp một, giống File Explorer.

#### Xóa và giải nén

| | rustyfiles | Bộ máy của Windows (File Explorer) |
|---|--:|--:|
| Đưa 20,000 tệp (2.48 GB) vào Thùng rác | **0.02 s** | 2.3 s |
| Giải nén một tệp ZIP chứa 10,000 tệp | **3.2 s** | 26.2 s |

Cuộc đua đưa vào Thùng rác là [bài đo của chính Arke](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 thư mục, mỗi thư mục 1,000 tệp,
tính từ lúc nhấn phím Delete đến khi thư mục biến mất. Arke 0.12 mất 22 ms với cùng bộ tệp (trung vị của ba lần; rustyfiles 19 ms).

Bộ máy sao chép tự xử lý trùng tên
(thay thế, bỏ qua hoặc giữ cả hai), tạm dừng và tiếp tục được, có thể kiểm tra từng bản sao theo từng byte và giới hạn
được tốc độ. Kịch bản kiểm tra sao chép là `crates/rf-win/examples/copybench.rs`.

Mọi con số: một máy (Ryzen 7 9800X3D, 32 GB, SSD NVMe, Windows 11), tháng 11 và tháng 12 năm 2026.

</details>

## Làm được gì

- **Duyệt tệp.** Thẻ kéo ra thành cửa sổ riêng được, phiên đã lưu, hai ngăn, các chế độ xem Chi tiết, lưới, danh sách,
  cột và Ảnh, gom nhóm, ngăn xem trước, thẻ màu, Ngăn tạm, thư mục chia sẻ mạng, FTP và SFTP.
- **Tệp.** Hoàn tác và làm lại, đổi tên hàng loạt, tính kích cỡ thư mục khi cần, mức sử dụng đĩa dạng treemap, đầy đủ
  menu ngữ cảnh của Explorer, kéo thả với mọi ứng dụng khác.
- **Tệp nén.** ZIP, 7z, RAR, tar và ISO mở như thư mục; ZIP, 7z và tar chỉnh sửa được ngay bên trong.
- **Đám mây.** Với tiện ích hyperdrive, Google Drive, OneDrive, Dropbox và các dịch vụ khác mà rclone
  hỗ trợ mở như những vị trí ở thanh bên và trong thẻ, còn việc sao chép của chúng hiện trong Trung tâm trạng thái.
- **Chuyển đổi.** Nhấp chuột phải › Chuyển đổi để biến ảnh, âm thanh, video, tài liệu, bảng tính và tệp nén sang
  định dạng khác.
- **Tìm kiếm.** Chỉ mục tên cho các ổ đĩa, và tìm nhanh (<kbd>Alt</kbd>+<kbd>Space</kbd>) ứng dụng,
  tệp, dấu trang và cài đặt Windows.
- **Windows.** Có thể đặt làm trình quản lý tệp mặc định, gồm cả <kbd>Win</kbd>+<kbd>E</kbd> và hộp thoại Mở, Lưu
  của ứng dụng khác. Dock, Start và màn hình nền, thậm chí thay hẳn Explorer (cách cuối cùng này, chế độ shell, vẫn còn thử nghiệm).
- **49 ngôn ngữ**, theo ngôn ngữ của hệ thống.

<details>
<summary><b>Chi tiết từng tính năng</b></summary>

**Duyệt tệp.** Thẻ có thể kéo để đổi thứ tự hoặc kéo ra thành cửa sổ mới; có thể ghim thẻ và
đặt tên cho nó. Lưu các thẻ của một cửa sổ,
kể cả các ngăn chia đôi, thành một phiên có tên rồi mở lại sau. Thẻ mới mở Trang chủ hoặc thư mục bạn
đang đứng (Cài đặt › Thẻ và cửa sổ). Hai ngăn. Các chế độ xem Chi tiết, lưới, danh sách và cột (danh sách có thể xếp
đầy từng cột một, như của Explorer), chế độ Ảnh bày ảnh theo đúng tỉ lệ của chúng
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), mục thu gọn như chế độ xem gọn của Explorer, gom nhóm,
ngăn xem trước, tìm kiếm, thẻ màu, Ngăn tạm, thư viện, thư mục chia sẻ mạng, FTP và SFTP (thư mục trên máy chủ
mở trong một thẻ). Chế độ Chi tiết sắp xếp được theo nhiều cột: <kbd>Shift</kbd>+nhấp vào tiêu đề
thứ hai. Hình thu nhỏ được lưu trên đĩa, nên lần thứ hai thư mục mở nhanh hơn (Cài đặt › Hệ thống › Hiệu suất).
Có cột trạng thái Git. Kích cỡ thư mục tính khi cần: bấm "Tính kích cỡ"; kết quả được nhớ qua các lần khởi động lại và có thể
hiện dung lượng chiếm trên đĩa. "Hiện mức sử dụng đĩa" trên một thư mục hoặc ổ đĩa liệt kê những gì đang chiếm chỗ, lớn nhất trước,
kèm một treemap để bấm đi sâu vào, và tìm các tệp có nội dung giống nhau để đưa bản thừa
vào Thùng rác, giữ lại mỗi loại một bản. Các thư mục ảo như Thư viện và Gallery mở ngay trong
rustyfiles, còn những thiết bị mà Windows liệt kê dưới This PC (điện thoại qua USB hoặc Phone Link) xuất hiện trong
mục Thiết bị ở Trang chủ. Các thư mục đám mây mà Windows nhận biết (OneDrive, Proton Drive, Dropbox, MEGA và
những dịch vụ khác) nằm ở thanh bên.

**Tệp.** Hoàn tác và làm lại cho đổi tên, sao chép, di chuyển, xóa vào Thùng rác và làm phẳng
thư mục. Đổi tên hàng loạt. Nhân bản, sao chép hoặc di chuyển sang ngăn kia, và dán văn bản hoặc
ảnh đã sao chép thành tệp mới. So sánh thư mục ở hai ngăn (<kbd>Shift</kbd>+<kbd>F2</kbd>): những gì thư mục
kia thiếu, có bản mới hơn, cũ hơn hoặc khác kích cỡ được đánh dấu, "Chọn những gì khác nhau" chọn ra những gì cần
sao chép, còn "So sánh cả nội dung của các khung" đọc cả những tệp nhìn vẫn giống nhau. Thời gian lệch nhau hai giây
được coi là giống nhau (FAT chỉ lưu chính xác đến hai giây), nhưng ổ FAT hoặc exFAT có thể lưu giờ địa phương:
tệp chép sang đó trước khi đổi giờ mùa hè có thể hiện mới hơn hoặc cũ hơn một giờ. Đầy đủ menu ngữ cảnh của Explorer kèm Send to, kéo thả với Explorer,
màn hình nền, trình duyệt và Outlook, và có thể thả vào thẻ, thư mục đã ghim, thư mục và chương trình. Gửi
tệp sang máy tính khác của bạn bằng [Ferry](#ferry), và tải xuống bằng [HyperDownload](#hyperdownload).

**Tệp nén.** ZIP, 7z, RAR, họ tar và ISO mở như thư mục, kể cả ZIP, 7z
và RAR có mật khẩu. Thêm, xóa và đổi tên bên trong ZIP, 7z và tar. Tạo ZIP, 7z và tar.zst trên mọi
nhân CPU. Việc đọc do [rarchive](https://github.com/gelenmedya/rarchive) đảm nhận, bộ máy thuần Rust
của chính chúng tôi (cũng có [trên crates.io](https://crates.io/crates/rarchive)): nó giải mã một tệp WinRAR 1.3 GB
nhanh hơn UnRAR mười lần.

**Chuyển đổi.** Nhấp chuột phải › Chuyển đổi ghi ảnh (nhận cả JPEG, PNG, WebP, AVIF, GIF, ICO, JPEG XL, SVG
và RAW từ máy ảnh), âm thanh (nhận MP3, AAC, FLAC, WAV, AIFF, OGG, Opus), video (MP4, chỉ lấy âm thanh,
GIF động, một khung hình thành ảnh), tài liệu (Markdown, HTML và văn bản sang PDF và DOCX; DOCX, ODT và EPUB sang PDF, văn bản, Markdown và HTML; nhiều ảnh
gộp thành một PDF, các trang PDF thành ảnh), bảng (CSV, TSV, XLSX, ODS, JSON, HTML, Markdown) và tệp nén
(sang ZIP, 7z hoặc tar.zst) sang định dạng khác, đặt cạnh tệp gốc. Mã là của chúng tôi; riêng AAC và video
thì dùng bộ mã hóa của chính Windows. Nhấp chuột giữa vào một tệp sẽ mở vòng tròn các định dạng nó có thể chuyển sang;
<kbd>Shift</kbd>+nhấp để hỏi tùy chọn của định dạng (chất lượng, bitrate, v.v.) và có thể giữ
làm mặc định. `rustyfiles convert <files> --to <format>` làm việc tương tự từ terminal.

**Windows.** Có thể đặt làm trình quản lý tệp mặc định: thư mục, <kbd>Win</kbd>+<kbd>E</kbd>, This PC
và Thùng rác mở trong rustyfiles. Tùy chọn thêm: hộp thoại Mở, Lưu và Chọn thư mục của ứng dụng khác
cũng mở bằng rustyfiles (Cài đặt › rustyfiles và Windows), và có nút ghim trong đó để giữ thư mục khởi đầu cho từng
ứng dụng. Ảnh và video mở bằng Photos hoặc ứng dụng Store khác được kèm theo thư mục của chúng, nên nút
Trước và Sau hoạt động. Đường dẫn `/select,` và `shell:` của Explorer dùng được. Mica, chế độ tối và
màu nhấn của hệ thống. Khi game hoặc tác vụ render chiếm hết GPU, việc vẽ chuyển sang CPU rồi chuyển lại
mà không nhấp nháy. Cài đặt có mười ba mục, và Thiết lập nhanh ở Trang chủ liệt kê những gì giúp bạn khai thác
rustyfiles tốt nhất, mỗi thứ chỉ cách một cú nhấp. Trình đọc màn hình đọc được danh sách tệp, các thẻ, thanh bên,
thanh công cụ và cửa sổ Mở, Lưu.

**Lệnh trên thanh địa chỉ.** Như trong Explorer: nhấn <kbd>Ctrl</kbd>+<kbd>L</kbd>, gõ `cmd`,
`powershell`, `wt` hoặc `code .` rồi nhấn <kbd>Enter</kbd>. Trước hết, nội dung được hiểu là một vị trí (đường
dẫn, ổ đĩa, `%VAR%`, `shell:`); thư mục hoặc tệp trùng tên trong thư mục đang mở luôn được ưu tiên.
Chỉ khi không có vị trí nào như vậy, từ đầu tiên mới được tra như tên một chương trình, giống cách hộp Run làm,
và chương trình được chạy trong thư mục đang mở. Không có gì được chạy từ gợi ý tự hoàn thành, và không đòi quyền
quản trị. Có công tắc để tắt trong Cài đặt › Giao diện › Thanh công cụ và thanh địa chỉ.

**Sắp xếp.** Quy tắc cho một thư mục: điều kiện theo tên, phần mở rộng, loại, kích cỡ và tuổi tệp, cùng một hành động
(di chuyển, di chuyển vào thư mục dựng từ mẫu, đổi tên, hoặc đưa vào Thùng rác). Khi chạy thủ công,
mọi bước đều hiện trong bản xem trước, không gì bị di chuyển trước khi bạn bấm Apply, và có thể hoàn tác. Không gì bị xóa
vĩnh viễn và không gì bị ghi đè. Quy tắc tự chạy mặc định là tắt.

**Tìm kiếm.** Tìm nhanh (<kbd>Alt</kbd>+<kbd>Space</kbd>) tìm ứng dụng, tệp và thư mục, dấu trang
trình duyệt và các trang cài đặt Windows. Thứ bạn hay mở được xếp trước, và thứ bạn từng chọn khi gõ
đúng những chữ đó sẽ nằm ở dòng đầu.

**Ngôn ngữ.** Có 49 ngôn ngữ, theo ngôn ngữ hiển thị của hệ thống (hoặc chọn trong Cài đặt › Hệ thống). Giao diện được viết bằng tiếng Thổ Nhĩ Kỳ và tiếng Anh; các ngôn ngữ khác khởi đầu từ cách dùng từ của cộng đồng
Files và từ đó trở đi được dịch máy. Tên và văn bản viết từ phải sang trái hiển thị đúng chiều
(cảm ơn @ialhabbal); với tiếng Ả Rập, tiếng Do Thái và tiếng Ba Tư, các cửa sổ cũng được lật gương, trừ các đảo của Dock, và bạn có thể tự chọn phía. Rất hoan nghênh góp ý sửa lỗi:
mỗi ngôn ngữ là một tệp JSON trong `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles đang hiện thư mục hình nền của Windows ở chế độ lưới, một ảnh được chọn và hiện trong ngăn xem trước bên phải, trên nền HyperGlass" src="grid.png" width="100%">

## DirectLook

Chọn một tệp và nhấn <kbd>Space</kbd>: video và âm thanh có trình phát riêng, ảnh, văn bản và
mã, nội dung tệp nén, và thẻ thông tin chi tiết cho mọi loại còn lại. Phím mũi tên di chuyển qua các tệp trong
thư mục khi cửa sổ xem trước vẫn mở; chọn hai tệp rồi nhấn <kbd>Space</kbd> để so sánh. Văn bản có thể
bôi chọn và sao chép. Nó chạy như một chương trình riêng, nên video nặng không bao giờ làm chậm trình quản lý
tệp, và nếu bạn bật, nó dùng được cả trong Explorer lẫn trên màn hình nền (Cài đặt › Xem trước).

## Ferry

Gửi tệp và thư mục sang rustyfiles trên các máy tính khác của bạn trong cùng mạng, giống cách AirDrop
làm: nhấp chuột phải › **Gửi qua Ferry**. Mặc định tắt cho đến khi bạn bật trong Cài đặt › Tiện ích bổ sung › Ferry.

<img alt="Cài đặt › Ferry với hai thiết bị ở gần, một PC Windows đã ghép đôi kèm tốc độ đã đo và một MacBook kèm tốc độ ước tính; thông báo Windows hỏi có nhận tệp từ MacBook không, và thanh trạng thái hiện một lượt truyền đang ở 61 phần trăm" src="ferry.png" width="100%">

<sub>Hình vẽ minh họa Cài đặt › Ferry với các thiết bị giả định, theo đúng câu chữ và bố cục của ứng dụng.</sub>

<details>
<summary><b>Ferry hoạt động thế nào</b></summary>

- Mã hóa đầu cuối (QUIC với TLS 1.3), đi thẳng từ thiết bị này sang thiết bị kia: không máy chủ, không tài khoản,
  không gì rời khỏi mạng của bạn.
- Ghép đôi thiết bị như ghép đôi Bluetooth: cả hai hiện cùng một mã sáu chữ số. Tệp từ thiết bị đã ghép đôi
  có thể đến mà không cần hỏi; mọi thứ khác đều được hỏi trước bằng thông báo.
- Bạn chọn ai thấy được máy mình: không ai, các thiết bị đã ghép đôi (mặc định), hoặc tất cả mọi người trong
  mười phút. Khi đang mở Cài đặt › Ferry thì ai cũng thấy được, để thiết bị mới tìm ra máy.
- Lượt truyền bị đứt sẽ chạy tiếp từ chỗ đã dừng, và mỗi tệp được kiểm tra trước khi mang
  tên chính thức. Tệp nhận được bị đánh dấu là tệp tải về, nên SmartScreen sẽ hỏi trước khi một chương trình trong đó
  chạy.
- Mỗi thiết bị hiện tốc độ ước tính, và **Kiểm tra tốc độ** đo cả hai chiều trong vài giây.
- Ứng dụng macOS dùng cùng giao thức, được mô tả trong [docs/nearby-protocol.md](../nearby-protocol.md).
  Tường lửa Windows có thể hỏi về Ferry: hãy cho phép trên mạng riêng.

</details>

## HyperDownload

Trình quản lý tải xuống riêng của rustyfiles, dạng tiện ích bổ sung: Cài đặt › Tiện ích bổ sung › HyperDownload › **Cài đặt**. Tải một
tệp qua nhiều kết nối cùng lúc, tạm dừng rồi tải tiếp từ chỗ đã dừng, torrent và liên kết magnet,
trang Tải xuống, và video phát được trong DirectLook trước khi tải xong. Đây là một chương trình
riêng ([mã nguồn](https://github.com/gelenmedya/hyperdownload), MIT), chỉ được tải về khi bạn bấm
Cài đặt, được đối chiếu với mã SHA-256 trước, và gỡ được bất cứ lúc nào.

## Tiện ích bổ sung

Trong Cài đặt › Tiện ích bổ sung còn nhiều thứ khác, cài theo cùng cách. Do chúng tôi làm (MIT):

- **hyperdrive**: thư mục đám mây qua rclone, Google Drive, OneDrive, Dropbox và các dịch vụ còn lại
  ([mã nguồn](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: chụp một vùng màn hình, đánh dấu lên rồi mới sao chép (mũi tên, hình khối, chữ, số, làm mờ,
  rọi sáng, cắt), và tạo GIF ngắn ([mã nguồn](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: trình quản lý tác vụ có cửa sổ không bao giờ đơ, Dock có thể mở nó thay cho
  Task Manager của Windows ([mã nguồn](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: bộ chỉnh âm sắc cho toàn bộ Windows, gồm âm trầm, âm cao, độ rộng và đường cong parametric
  ([mã nguồn](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: terminal chạy trên GPU cho Windows, đang thử nghiệm ([mã nguồn](https://github.com/gelenmedya/inalterm)).

Tiện ích của cộng đồng được liệt kê bên cạnh, mỗi cái gắn nhãn Cộng đồng kèm mã nguồn. Trang này
là một cửa hàng: danh sách có các dòng mở ra xem chi tiết, kèm phần Chủ đề để cài một bộ màu và
áp dụng nó.

## Trên Windows: HyperGlass (chỉ GPU), Dock và màn hình nền

Mặc định tắt, mỗi thứ có công tắc riêng. Dock và màn hình nền không còn là thử nghiệm; chế độ shell, ở bên dưới, vẫn còn thử nghiệm. Vui lòng báo lại những gì bạn gặp. Với ba trong bốn cách chạy rustyfiles (Cài đặt › rustyfiles và Windows › Cách rustyfiles chạy), Explorer vẫn chạy bên dưới và không có gì của Windows bị gỡ hay thay thế trên đĩa. Cách
thứ tư, rustyfiles làm shell của Windows (thử nghiệm), không khởi động Explorer khi đăng nhập; một trình canh nhỏ sẽ gọi Explorer
trở lại nếu có sự cố, và gỡ cài đặt sẽ trả mọi thứ về như cũ.

<img alt="Màn hình nền với Dock của rustyfiles ở dưới cùng (ba đảo: Start và tìm kiếm, các ứng dụng đã ghim và đang chạy, khay hệ thống và đồng hồ), bảng Start của Dock mở bên trái với ứng dụng đã ghim và tệp gần đây, HyperSearch ở giữa với các ứng dụng tìm được cho từ adobe, và trung tâm điều khiển bên phải với Wi-Fi, Bluetooth, Ethernet, bài hát đang phát, âm lượng và độ sáng" src="shell.png" width="100%">

<sub>Start, HyperSearch và trung tâm điều khiển, ghép từ ba ảnh chụp cùng một màn hình nền (chúng không mở cùng lúc được).</sub>

<details>
<summary><b>Từng phần làm gì</b></summary>

- **HyperGlass** (Cài đặt › Giao diện › Kính và độ trong suốt) là kiểu nền thứ năm: nền cửa sổ là lớp kính
  bẻ cong và làm mờ sương những gì phía sau. Chỉ dùng GPU: với bộ vẽ CPU, hoặc trên card đồ họa không có
  Direct3D 11, Acrylic được dùng thay.
- **Dock** (Cài đặt › Dock và màn hình nền, một công tắc) đặt ba đảo kính ở cạnh dưới mỗi màn hình (hoặc ở cạnh khác nếu bạn muốn) thay cho thanh tác vụ của Windows: bảng Start và tìm kiếm riêng, ứng dụng đang chạy và đã ghim kèm
  xem trước cửa sổ, biểu tượng khay, trung tâm điều khiển và bảng thông báo. Khi Dock bật, nhấn nhanh
  phím Windows sẽ mở Start của Dock và <kbd>Alt</kbd>+<kbd>Tab</kbd> mở trình chuyển cửa sổ của nó.
  Tắt Dock đi thì của Windows trở lại.
- **Màn hình nền** do rustyfiles vẽ đi cùng Dock: hình nền và biểu tượng của bạn, có tùy chọn
  bo tròn góc.
- **Kiểu Dock** (Cài đặt › Dock và màn hình nền › Diện mạo Dock): các đảo tách rời hoặc một thanh liền, và các ứng dụng có thể nằm sát ngay
  cạnh Start và tìm kiếm.
- **HyperIsland** (Cài đặt › Dock và màn hình nền › Ứng dụng, mặc định tắt): một viên nang nổi lên phía trên đảo giữa để
  hiện điều vừa thay đổi: âm lượng, độ sáng, bài hát vừa phát (có thanh tua), tai
  nghe, bộ sạc, ngôn ngữ bàn phím, ổ USB đã rút an toàn được, và các lượt sao chép,
  di chuyển, tải xuống dài kèm tiến độ.
- **Bảng emoji và lịch sử bảng tạm.** <kbd>Win</kbd>+<kbd>.</kbd> mở bảng emoji,
  kaomoji và ký hiệu của riêng chúng tôi, tìm được bằng ngôn ngữ của bạn, theo chủ đề và chất liệu cửa sổ của bạn. Ở chế độ
  shell, <kbd>Win</kbd>+<kbd>V</kbd> hiện lịch sử bảng tạm, kèm ảnh nhỏ cho mỗi hình
  đã sao chép. Bật chúng trong Cài đặt › Bàn phím và chuột › Phím tắt ở mọi nơi.
- **Khi làm shell.** Không có Explorer, <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd> và
  <kbd>Win</kbd>+<kbd>Space</kbd> vẫn hoạt động, Cài đặt Windows mở được, và chụp một vùng màn hình bằng
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, nút trong trung tâm điều khiển hoặc `rustyfiles --snip`; thông báo
  của nó có thể sao chép chữ trong ảnh, đọc bằng OCR của chính Windows.
- **HyperMouse** (mặc định tắt): con trỏ nhòe theo chuyển động, và phóng to
  khi bạn lắc chuột. Hiệu ứng nhòe chuyển động lấy cảm hứng từ ý tưởng của [zox](https://github.com/Tcpzox).
- **Độ sáng cho mọi màn hình.** Windows chỉ có thanh trượt cho màn hình liền của laptop; trung tâm điều khiển
  của Dock có một thanh cho mỗi màn hình. Màn hình ngoài được chỉnh qua DDC/CI, thứ mà hầu như mọi
  màn hình máy bàn trong mười lăm năm qua đều hỗ trợ qua DisplayPort, HDMI và DVI. Nếu một màn hình không có
  thanh trượt, hãy kiểm tra DDC/CI đã bật trong menu của màn hình; một số dock, bộ chuyển KVM và đầu chuyển đổi không
  truyền tín hiệu này qua.

</details>

## macOS (beta)

Vẫn trình quản lý tệp đó, vẽ theo kiểu gốc bằng AppKit và Liquid Glass trên cùng lõi Rust: thẻ,
hai ngăn, đủ mọi chế độ xem, Quick Look bằng <kbd>Space</kbd>, tệp nén dùng như thư mục, đổi tên hàng loạt, mức sử dụng đĩa,
Ngăn tạm, thẻ màu, trạng thái Git, Connect to Server, Ferry và cùng 49 ngôn ngữ. Dock,
màn hình nền, HyperSearch và DirectLook hiện vẫn chỉ có trên Windows, còn bản HyperDownload cho Mac sẽ ra trong
một bản phát hành riêng. Máy Mac dùng Apple silicon và Intel chạy macOS 26 (Tahoe). Ứng dụng tự cập nhật như bản Windows.

## Linux (beta)

Trình quản lý tệp trên Linux, từ cùng bộ mã: thẻ, hai ngăn, các chế độ xem, tệp nén dùng như thư mục,
DirectLook bằng <kbd>Space</kbd>, tìm kiếm và bộ biểu tượng theo chuẩn Freedesktop, trên Wayland và X11. Mỗi bản phát hành đều có gói cho
x86-64 và ARM: tệp .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE) và
AppImage cho các bản còn lại, trên trang [Releases](https://github.com/gelenmedya/rustyfiles/releases).
Dock, màn hình nền và các phần shell khác chỉ có trên Windows. Lỗi đã biết đến nay: trên một số đồ họa Intel,
chữ hiện thành ô vuông trắng ([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)). Rất mong bạn
báo lỗi trong kênh #linux-beta trên [Discord](https://discord.gg/rustyfiles) hoặc tạo issue.

## Cài đặt

> **Chỉ tải rustyfiles từ Releases của kho mã này, [rustyfiles.com](https://rustyfiles.com), Scoop, Homebrew hoặc [SourceForge](https://sourceforge.net/projects/rustyfiles/).** rustyfiles.org và các trang nhái khác không phải của chúng tôi: rustyfiles.org phát tán một bản sao có giấu trình đào tiền mã hóa ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [Tải rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(khoảng 50 MB) rồi mở nó. Nếu Windows báo "Windows protected your PC", bấm **More info**, rồi
**Run anyway**: bộ cài chưa được ký mã, và mọi bản phát hành đều được quét trên
[VirusTotal](https://www.virustotal.com) (liên kết báo cáo nằm ở cuối ghi chú phát hành).
rustyfiles tự mở và có mặt trong menu Start. Không cần mật khẩu quản trị; bản cập nhật được cài
âm thầm trong nền.

**macOS (beta).** [Tải rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg),
mở nó và kéo rustyfiles vào Applications. Ứng dụng đã được Apple ký và công chứng (notarize), nên mở như mọi
ứng dụng Mac khác.
Hoặc cài bằng [Homebrew](https://brew.sh), từ [tap](https://github.com/gelenmedya/homebrew-rustyfiles) riêng của dự án:

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, bản portable, ARM64, trình quản lý tệp mặc định, gỡ cài đặt</b></summary>

**Bằng [Scoop](https://scoop.sh):**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**Portable hoặc ARM64:** bản zip portable và bộ cài ARM64 (`rustyfiles-win-arm64-Setup.exe`) có
trên trang [Releases](https://github.com/gelenmedya/rustyfiles/releases). Nên dùng Windows 11; rustyfiles
cũng chạy trên Windows 10, nhưng ở đó được thử nghiệm ít hơn và vài hiệu ứng của Windows 11 (như Mica) được thay bằng nền trơn.
Gói Linux (.deb, .rpm và AppImage, cho x86-64 và ARM) nằm cùng trang: xem [Linux (beta)](#linux-beta).

**Mở thư mục và <kbd>Win</kbd>+<kbd>E</kbd> bằng rustyfiles:** bật Cài đặt › rustyfiles và Windows › **Mở thư mục, Win+E và File Explorer trong rustyfiles**. Bạn có thể tắt bất cứ lúc nào.

**Gỡ cài đặt** như mọi ứng dụng, từ Cài đặt Windows › Apps. Mọi thứ rustyfiles đã thay đổi được trả về
cho File Explorer.

**Hộp thoại Mở/Lưu của ứng dụng khác bị lỗi hoặc sập** sau khi tệp của rustyfiles bị xóa mà không
gỡ cài đặt (do trình quét virus, bản cập nhật hỏng)? Khởi động lại rustyfiles là khắc phục được. Nếu nó không còn
khởi động được, lệnh PowerShell sau sẽ trả lại hộp thoại gốc của Windows cho mọi ứng dụng:

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**Không mở được thư mục nào nữa** ("Windows cannot access the specified device, path, or file") sau khi
trình quét virus xóa tệp của rustyfiles? Mục đăng ký chuyển thư mục sang rustyfiles vẫn còn và
đang trỏ tới một chương trình không còn tồn tại. Mở PowerShell (Win+R, `powershell`) và trả thư mục về cho File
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
<summary><b>Biên dịch từ mã nguồn</b></summary>

Bạn cần [Rust](https://rustup.rs) 1.100 trở lên và Visual Studio Build Tools với workload
"Desktop development with C++" (một thư viện phụ thuộc là zstd phải biên dịch mã C).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles` chạy ứng dụng mà không cần cài. Ứng dụng macOS nằm trong `macos/` và
`crates/rf-mac`, ngoài workspace của Windows.

</details>

**Có câu hỏi hay ý tưởng?** Ghé chào trên [Discord](https://discord.gg/rustyfiles), hoặc xem
[rustyfiles.com](https://rustyfiles.com).

## Bên trong

<details>
<summary><b>Bàn phím</b></summary>

| Phím | Tác dụng |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Thẻ mới, đóng thẻ, mở lại thẻ vừa đóng |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> hoặc <kbd>Alt</kbd>+<kbd>D</kbd> | Thanh địa chỉ |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Tìm kiếm (<kbd>Enter</kbd> tìm cả trong thư mục con) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> hoặc <kbd>F1</kbd> | Bảng lệnh |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | Tìm thư mục đã ghé, tìm thẻ |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Chi tiết, lưới, cột, thẻ lớn, danh sách, Ảnh |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | Hai ngăn, chuyển ngăn |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | Sao chép, di chuyển sang ngăn kia |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | So sánh hai ngăn |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | Nhân bản |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | Ngăn xem trước, thanh bên |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | Đổi tên (đổi tên hàng loạt khi chọn nhiều mục) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Hoàn tác, làm lại |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Hiện mục ẩn |

Mọi phím tắt đều đổi được trong Cài đặt › Bàn phím và chuột: bấm vào một lệnh, rồi nhấn phím mới.

</details>

<details>
<summary><b>Cấu trúc dự án</b></summary>

| Crate | Chứa gì |
|---|---|
| `crates/rf-app` | Giao diện Windows và hai chương trình của nó: `rustyfiles` và `directlook` (`src/look/`) |
| `crates/rf-win` | Tích hợp Windows và shell, bộ máy thao tác tệp |
| `crates/rf-core` | Mô hình dùng chung cho cả hai nền tảng: vị trí, lịch sử, mục, định dạng |
| `crates/rf-archive` | Thao tác với tệp nén: duyệt, giải nén, tạo, sửa |
| `crates/rf-nearby` | Ferry, dùng chung với ứng dụng macOS |
| `crates/rf-convert` | Lõi của bộ chuyển đổi: cái gì chuyển thành cái gì, và việc ghi tệp |
| `crates/rf-launcher` | Tệp `rustyfiles.exe` nhỏ mà bộ cài đặt cạnh ứng dụng |
| `crates/rf-linux` | Bản chuyển sang Linux, đang thực hiện |
| `crates/rf-player` | Trình phát video và âm thanh của DirectLook |
| `crates/rustdecoder` | Bộ máy video của chính chúng tôi, đang thực hiện: MP4/MOV và MKV/WebM; H.264, HEVC, VP9 và AV1 giải mã trên card đồ họa qua D3D11 Video, khớp từng bit với ffmpeg / dav1d trong các bài kiểm thử; ProRes và DNxHR trên CPU; âm thanh và đồng bộ A/V ([thiết kế](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | Ứng dụng macOS (AppKit) và cầu nối của nó tới lõi Rust |

Giao diện Windows được xây bằng [GPUI](https://gpui.rs), framework đứng sau trình soạn thảo Zed. rustyfiles dùng nó qua bản fork của chính mình; những gì bản fork thêm vào có trong FORK.md: [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>Biến môi trường</b></summary>

| Biến | Tác dụng |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu` hoặc `auto` | Ép nơi vẽ cửa sổ |
| `RUSTYFILES_CONFIG_DIR` = thư mục | Lưu cài đặt ở thư mục khác (dùng dạng portable) |
| `RUSTYFILES_MULTI_INSTANCE=1` | Cho chạy nhiều bản cùng lúc (để kiểm thử) |
| `GPUI_FRAME_LOG` = tệp | Ghi thời gian khung hình vào tệp đó |
| `RUSTYFILES_LOOK_TRACE=1` | Ghi thời gian xử lý của DirectLook ra stderr |
| `RUSTYFILES_MUTE=1` | DirectLook phát không tiếng (để kiểm thử) |

Cài đặt được lưu trong `%APPDATA%\rustyfiles\settings.toml`, của DirectLook nằm trong `directlook.toml` ngay
bên cạnh.

</details>

<details>
<summary><b>Được làm ra thế nào</b></summary>

rustyfiles được viết với sự hỗ trợ của công cụ lập trình AI, và điều đó không có gì bí mật. Một lập trình viên quyết định
làm gì và nó nên hoạt động ra sao, thử từng thay đổi trên một máy thật (hai màn hình, công việc hằng ngày) và
loại bỏ những gì không đạt. AI viết phần lớn mã; nó không quyết định cái gì được phát hành.

Những điều giữ cho việc này trung thực:

- **Kiểm thử.** Hơn 4,000 bài kiểm thử tự động chạy trước khi mỗi thay đổi được đẩy lên.
- **Đo đạc.** Các con số tốc độ lấy từ bài kiểm tra tích hợp trong ứng dụng (Cài đặt › Hệ thống › Chẩn đoán),
  nên ai cũng có thể kiểm chứng trên máy mình.
- **Báo lỗi.** Lỗi được báo bởi chính người dùng. Mỗi issue đều được trả lời, việc sửa diễn ra công
  khai, và người báo được mời thử trước khi đóng issue.
- **Mã nguồn.** Toàn bộ nằm ở đây theo giấy phép MIT, để bạn đọc và đánh giá.

Vì sao chọn Rust: trình quản lý tệp phải luôn nhanh với 100,000 tệp trong một thư mục và không bao giờ được làm mất
dữ liệu của ai. Rust cho tốc độ mà không cần bộ thu gom rác và loại trừ cả nhiều nhóm lỗi gây sập trước khi
phát hành. rustyfiles là ứng dụng mới viết từ đầu, không phải bản viết lại của Explorer; nó chạy bên cạnh
Explorer và không thay đổi gì của Windows trên đĩa.

</details>

## Tình trạng

rustyfiles còn non trẻ, và tác giả dùng nó hằng ngày thay cho Explorer. Ứng dụng macOS là bản
beta đầu tiên trên cùng lõi, còn bản Linux đang lớn dần trên nhánh main. Rất hoan nghênh báo lỗi và pull request.

## Báo chí viết gì

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, tháng 12 năm 2026
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, tháng 12 năm 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, tháng 12 năm 2026
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, tháng 12 năm 2026

## Có mặt tại

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), như một lựa chọn thay thế File Explorer
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), trong mục Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), trong mục File manager
- [Scoop](https://scoop.sh), từ bucket riêng (xem [Cài đặt](#cài-đặt))
- [Homebrew](https://brew.sh), từ tap riêng (xem [Cài đặt](#cài-đặt))

## Người đóng góp

Hơn một trăm người đã gửi mã cho rustyfiles. Những người đóng góp nhiều nhất đến nay: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

Những người sau đã phát hiện và báo riêng các vấn đề bảo mật, để kịp sửa trước khi người khác biết: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

Mọi người từng mở issue, thử bản beta hay trả lời ai đó trên Discord cũng là một phần của dự án. Danh sách đầy đủ có trên [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## Người ủng hộ

rustyfiles miễn phí và sẽ luôn miễn phí. Những người sau đang ủng hộ dự án qua [GitHub Sponsors](https://github.com/sponsors/gelenmedya) và [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Xin cảm ơn!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## Lời cảm ơn

rustyfiles đứng trên công sức của nhiều người khác, và đã học hỏi nhiều ý tưởng trên đường đi.

[Files](https://github.com/files-community/Files) cho thấy một trình quản lý tệp hiện đại cho Windows có thể
như thế nào. Bộ tính năng của nó là danh sách việc cần làm của chúng tôi, phần cài đặt và bố cục của nó định hình phần của chúng tôi, và cách nó
thay Explorer làm trình quản lý tệp mặc định đã dẫn đường cho chúng tôi. Cảm ơn cộng đồng Files.

[GPUI](https://gpui.rs), framework giao diện của trình soạn thảo [Zed](https://github.com/zed-industries/zed),
vẽ từng điểm ảnh của rustyfiles trên Windows bằng GPU và giúp một cửa sổ nhanh đến vậy trở thành hiện thực. Cảm ơn
đội ngũ Zed đã xây dựng và chia sẻ nó, và cảm ơn [Longbridge](https://github.com/longbridge)
vì các thành phần giao diện chúng tôi dùng ở những phiên bản trước.

DirectLook theo ý tưởng của Quick Look trên macOS, và của [QuickLook](https://github.com/QL-Win/QuickLook)
do Paddy Xu làm ra, ứng dụng đầu tiên đưa ý tưởng này lên Windows. rarchive học định dạng RAR từ mã nguồn UnRAR
của Alexander Roshal.

Được xây dựng với [windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(cài đặt và cập nhật), biểu tượng [Lucide](https://lucide.dev), [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify) và nhiều crate khác. Các hình minh họa dùng
[Bricolage Grotesque](https://github.com/ateliertriay/bricolage) của Atelier Triay,
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans) và
[Doto](https://fonts.google.com/specimen/Doto). Phông giao diện tích hợp Inal Sans là
[Cal Sans UI](https://github.com/calcom/sans-ui) của Mark Davis, được đổi tên và hint (SIL OFL 1.1, trong
`crates/rf-app/assets/fonts`).

## Chính sách ký mã

Dịch vụ ký mã miễn phí do [SignPath.io](https://about.signpath.io) cung cấp, chứng chỉ của [SignPath Foundation](https://signpath.org).

Chỉ những tệp được workflow phát hành trên GitHub Actions biên dịch từ kho mã này mới được ký, và mỗi bản phát hành đều được duyệt thủ công trước khi
ký. Các chương trình của dự án khác đi kèm rustyfiles không do chúng tôi ký.

- Người commit và người review: [gelenmedya](https://github.com/gelenmedya). Pull request của những người đóng góp khác được người này review
  trước khi gộp.
- Người phê duyệt: [gelenmedya](https://github.com/gelenmedya).

Quyền riêng tư: rustyfiles không thu thập dữ liệu từ xa (telemetry). Chương trình này sẽ không chuyển bất kỳ thông tin nào tới hệ thống khác qua mạng trừ khi
người dùng, hoặc người cài đặt hay vận hành nó, yêu cầu cụ thể. Các kết nối nó có thể tạo và cách tắt từng kết nối được liệt kê trong
[chính sách quyền riêng tư](../../PRIVACY.md).

## Giấy phép

MIT, xem [LICENSE](../../LICENSE). Bản fork GPUI giữ giấy phép Apache-2.0 của Zed trong kho mã riêng của nó.
