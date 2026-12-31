<p align="center">
  <b>한국어</b> ·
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
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.nl.md">Nederlands</a> ·
  <a href="README.uz.md">Oʻzbekcha</a>
</p>

<p align="center"><sub>이 문서는 번역본입니다. 정확한 내용은 영어 <a href="../../README.md">README</a>를 참고하세요.</sub></p>

<img alt="rustyfiles: 절대 멈추지 않는 Windows 및 macOS용 파일 관리자. Rust로 작성. 파일 100,000개가 든 폴더를 105 ms 만에 연 rustyfiles 창 그림" src="cover.png" width="100%">

<p align="center">
  <b>디스크를 기다리지 않는 파일 관리자.</b><br>
  탭, 두 개의 창, 폴더처럼 열리는 압축 파일, <kbd>Space</kbd>로 보는 미리 보기.<br>
  Rust로 처음부터 새로 만들었으며, Windows용에 이어 이제 macOS용도 있습니다.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>0.1 s</h3>파일 100,000개가 든 폴더 열기<br><sub>파일 탐색기: 1.15초</sub></td>
    <td align="center" width="25%"><h3>17×</h3>작은 파일 10,000개를 더 빠르게 복사<br><sub>1.0초, 파일 탐색기: 17초</sub></td>
    <td align="center" width="25%"><h3>0.02 s</h3>파일 20,000개를 휴지통으로 보내기<br><sub>Windows 자체 엔진: 2.3초</sub></td>
    <td align="center" width="25%"><h3>10×</h3>공식 UnRAR보다 빠른 RAR<br><sub>자체 엔진 rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="최신 버전" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="다운로드 수" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11, x64 및 ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="Apple silicon 및 Intel용 macOS 26, 베타" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <img alt="Linux, x86-64 및 ARM, 베타" src="https://img.shields.io/badge/Linux-x86--64_%7C_ARM_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="모든 릴리스는 VirusTotal로 검사합니다. 검사 결과 링크는 릴리스 노트 끝에 있습니다" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="../../LICENSE"><img alt="MIT 라이선스" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="Windows용 다운로드" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="macOS용 다운로드(베타)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="#linux-beta"><img alt="Linux(베타)" src="https://img.shields.io/badge/Linux_(beta)-232326?style=for-the-badge&logo=linux&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="SourceForge에서 다운로드" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="웹사이트" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="Discord 참여하기" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://www.youtube.com/@rustyfilesapp"><img alt="Videos on YouTube" src="https://img.shields.io/badge/YouTube-FF0000?style=flat-square&logo=youtube&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="GitHub에서 후원하기" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="커피 한 잔 사 주기" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>한 사람이 만들고 있습니다. rustyfiles를 매일 쓰는 파일 관리자로 삼게 되셨다면 후원을 고려해 주세요.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" width="33%"><a href="https://youtu.be/u8-pM4Z0uuM"><img alt="Watch on YouTube: rustyfiles: a file manager that never freezes" src="https://i.ytimg.com/vi/u8-pM4Z0uuM/hq720.jpg" width="100%"></a><br><sub>▶ rustyfiles: a file manager that never freezes</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/s_hrGTgY_U8"><img alt="Watch on YouTube: hyperglass: real glass refraction on Windows 11" src="https://i.ytimg.com/vi/s_hrGTgY_U8/hq720.jpg" width="100%"></a><br><sub>▶ hyperglass: real glass refraction on Windows 11</sub></td>
    <td align="center" width="33%"><a href="https://youtu.be/p0FouRZhftk"><img alt="Watch on YouTube: the dock, ferry, hypertask and more: the rustyfiles tools" src="https://i.ytimg.com/vi/p0FouRZhftk/hq720.jpg" width="100%"></a><br><sub>▶ the dock, ferry, hypertask and more: the rustyfiles tools</sub></td>
  </tr>
</table>

> [!WARNING]
> **Microsoft Defender와 일부 백신 프로그램이 다운로드 파일을 트로이 목마로 표시할 수 있습니다(예: "Trojan:Win32/Wacatac.B!ml").
> 이는 오탐입니다.** 설치 프로그램(Velopack)이 앱 옆에 두는 작은 실행 파일을 머신 러닝이 추측으로 판정한 것입니다.
> 1.1.6부터 이 실행 파일은 설치 프로그램, 포터블 zip, 업데이트된 모든 사본에서 이 저장소로 직접 빌드한 것
> (`crates/rf-launcher`)을 씁니다. 모든 릴리스에 서명하기 위한 SignPath Foundation의 코드 서명 인증서는 아직 기다리는 중입니다.
> 해당 파일은 Microsoft에 신고했습니다. 자세한 내용과 진행 상황은 [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200)에 있습니다. Defender나 브라우저가 다운로드 파일을 삭제한다면 [SourceForge 미러](https://sourceforge.net/projects/rustyfiles/)를 사용해 보세요. 같은 릴리스가 그곳에서는 경고 없이 받아진다는 사람이 여럿 있습니다.

> [!IMPORTANT]
> **rustyfiles는 이 저장소의 [Releases](https://github.com/gelenmedya/rustyfiles/releases),
> [rustyfiles.com](https://rustyfiles.com)(이곳으로 연결됩니다), [Scoop 버킷](https://github.com/gelenmedya/scoop-rustyfiles), [SourceForge 미러](https://sourceforge.net/projects/rustyfiles/)에서만 받으세요.**
> 설치한 사본은 Releases에서 스스로 업데이트합니다. rustyfiles.org 같은 사이트나 다른 계정에 있는 이 저장소의 복사본은
> 제 것이 아니며, rustyfiles.org가 제공한 다운로드 파일은 우리 파일이 아니었습니다. rustyfiles 관계자는 설치나 문제 해결을 위해
> PowerShell이나 실행 창에 명령을 붙여 넣으라고 요청하지 않습니다. 그런 요청을 하는 댓글이나 메시지는 악성코드입니다. GitHub는 각 릴리스 파일 옆에
> SHA-256을 표시하며, 모든 릴리스 노트 끝에는 VirusTotal 검사 결과가 있습니다.
> rustyfiles는 Telegram 그룹이나 채널을 운영하지 않습니다. 그곳에서 "베타"를 준다는 그룹은 우리가 아닙니다. GitHub 밖에서는 [Discord](https://discord.gg/rustyfiles), [X](https://x.com/rustyfilesapp), [Reddit](https://www.reddit.com/r/rustyfilesapp/), [YouTube](https://www.youtube.com/@rustyfilesapp)에서 만날 수 있습니다.

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="Trendshift의 rustyfiles: 오늘의 저장소" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="Trendshift의 rustyfiles: 오늘의 Rust 저장소" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>디스크를 기다리지 않습니다</b><br>
      목록 표시, 아이콘, 미리 보기 이미지, 바로 가기 메뉴, 모든 복사는 창 스레드 밖에서 처리됩니다.
      느린 네트워크 공유나 파일 100,000개짜리 폴더도 창을 멈추게 하지 못합니다.
    </td>
    <td width="33%" valign="top">
      <b>탐색기가 하는 일을 더 빠르게</b><br>
      탭, 두 개의 창, 폴더처럼 열리는 압축 파일, 즉시 검색을 위한 이름 색인, 이름 일괄 바꾸기, 실행 취소,
      그리고 자체 복사 엔진. 작은 파일에서는 파일 탐색기보다 17배 빠릅니다.
    </td>
    <td width="33%" valign="top">
      <b>무료이고, 당신의 것</b><br>
      계정도, 광고도 없고, 어디로도 아무것도 보내지 않습니다. MIT 라이선스이며 모든 코드를 여기서 읽을 수 있습니다.
      업데이트는 백그라운드에서 조용히 설치됩니다.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="projects-dark.png">
  <img alt="rustyfiles가 Projects 폴더를 자세히 보기로 보여 주는 모습. 탭, 경로 표시줄, 사이드바의 고정 폴더가 있으며 창은 바탕 화면 배경 위의 유리처럼 보임" src="projects-light.png" width="100%">
</picture>

<sub>HyperGlass 배경을 적용한 Windows 화면(GPU 전용, 설정 › 모양 › 유리 효과 및 투명도). 기본값은 탐색기와 같은 Mica입니다.</sub>

## 얼마나 빠른가

<img alt="폴더 열기: rustyfiles와 파일 탐색기, Files, Arke, Sigma 비교" src="compare-speed.png" width="100%">

파일 100,000개가 든 폴더는 rustyfiles가 백그라운드에서 실행 중일 때(설정 › rustyfiles 및 Windows) 101 ms, 앱을 처음부터 시작할 때 237 ms 만에
열립니다. 파일 탐색기는 1.15초가 걸립니다. rustyfiles는 Arke를 포함해 측정한 모든 파일 관리자 중에서 모든 폴더에서,
처음부터 시작할 때와 백그라운드 실행 중일 때 모두 가장 빨랐습니다. 이 수치는 앱에 내장된 속도 테스트
(설정 › 시스템 › 진단)에서 나온 것이므로 자신의 PC에서 직접 확인할 수 있습니다.

<details>
<summary><b>모든 측정 결과와 측정 방법</b></summary>

#### 폴더 열기

앱을 시작한 순간부터 새 창의 폴더 목록이 더 이상 움직이지 않을 때까지의 시간입니다. 한 번 예열한 뒤 세 번 측정한 중앙값이며, 모든 앱에서
폴더와 프로그램은 이미 Windows 파일 캐시에 있는 상태입니다. "백그라운드": rustyfiles, Arke, Files가 기본으로 그러듯
앱 프로세스가 이미 실행 중이었습니다(rustyfiles: 설정 › rustyfiles 및 Windows › 창을 닫아도 백그라운드에서 계속 실행). "처음부터":
앱 프로세스가 전혀 실행 중이지 않았습니다.

| 폴더 | rustyfiles, 백그라운드 | rustyfiles, 처음부터 | 파일 탐색기 | [Files](https://files.community)(백그라운드) | [Arke](https://github.com/Koimsurai/Arke), 백그라운드 | Arke, 처음부터 | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| 빈 폴더 | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 파일 1,000개 | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 파일 10,000개 | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 파일 100,000개 | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 사진 2,000장 | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| 파일 100,000개를 표시할 때의 메모리 | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

[Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager)는 시작에 346 ms가 걸립니다. 열 폴더를 지정할 수 없어서
표에는 따로 행이 없습니다. 측정 환경은 PC 한 대(Ryzen 7 9800X3D, 32 GB, NVMe SSD, Windows 11)입니다. rustyfiles 1.1.5, Files 4.3,
Arke 0.12는 2026-12-08에, 파일 탐색기(빈 폴더 제외), Explorer++, Double Commander는 2026-12-02에 측정했습니다. 메모리는 창을 가진
프로세스의 개인 작업 집합(작업 관리자에 표시되는 값)이며, 여러 프로세스를 쓰는 앱도 그 하나만 계산했습니다.

#### 계속 바뀌는 100,000개 파일 폴더

폴더를 열고 파일 하나를 선택한 다음, 백그라운드에서 5초 동안 초당 약 1,000개의 파일 이름을
바꿨습니다.

| | |
|---|--:|
| 실행부터 폴더 목록 표시까지(파일 100,001개) | 315 ms |
| 목록이 변경 사항을 반영하는 주기 | 약 750 ms마다 |
| 폴더 다시 읽기(백그라운드 스레드) | 약 70 ms |
| 업데이트 한 번당 UI 스레드 작업 | 7–8 ms |
| 선택 항목과 커서 | 선택한 파일에 그대로 유지 |

같은 폴더를 7.7초 동안 아래로 스크롤했다가 다시 올리고, 선택 항목(따라서 미리 보기 창도)을
0.5초마다 옮기면서, 백그라운드에서 초당 약 680개의 파일 이름을 바꿀 때의 프레임 시간입니다.
200 Hz 디스플레이 기준:

| | 중앙값 | p95 | p99 | 최악 |
|---|--:|--:|--:|--:|
| UI 스레드의 프레임 비용 | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| 프레임 간격 | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

7.7초 동안 2,182프레임이었고, 60 Hz 한 프레임보다 긴 간격은 한 번이었습니다. 직접 측정하려면
`RUSTYFILES_TRACE_LIVE=1`과 `RUST_LOG=warn,rf_app=info`를 설정하고,
`GPUI_FRAME_LOG=frames.tsv`로 프레임을 기록하세요.

#### 열린 창에서 새 탭

| 폴더 | 목록이 안정될 때까지의 시간 |
|---|--:|
| 파일 1,000개 | 약 48 ms |
| 파일 10,000개 | 약 46 ms |
| 파일 100,000개 | 약 129 ms |

탭을 하나 더 열 때마다 메모리가 약 3 MB 늘어납니다(탭 1개: 약 32 MB, 25개: 약 103 MB).

#### 파일 이름 검색

rustyfiles는 로컬 드라이브의 이름 색인을 유지하고 이 색인으로 검색에 답합니다. 파일과 폴더가 360만 개인 사용자 폴더의
모든 하위 폴더에서 "rapor"를 검색하고, 화면의 결과가 더 이상 바뀌지 않을 때까지 시간을 쟀습니다.

| | 시간 |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| 파일 탐색기 | 1.8 s(4번 중 가장 빠른 기록이며, 나머지는 11–32 s) |

색인은 서로 다른 이름을 한 번씩만 저장합니다. 항목이 480만 개이고 서로 다른 이름이 49만 개인 드라이브는
61 MB를 차지합니다. rustyfiles가 실행 중일 때는 폴더 감시기가 색인을 최신 상태로 유지하고, 실행하지 않는 동안의 변경은
NTFS 변경 저널(관리자 권한 없이 읽습니다)이 어느 폴더가 바뀌었는지 알려 주므로, 시작할 때 그 폴더만
다시 읽습니다. 여기서 C:는 0.2초가 걸렸고, 전체를 훑으면 30초가 걸립니다. 앱 데이터, 캐시,
`node_modules`, `.git`은 색인에서 제외되며(설정 › 검색 › 폴더에서 검색에서 각각 포함할 수 있음), 이런 폴더 안에서 시작한 검색은 디스크를 직접 훑습니다.

| `C:\Windows`에서 `*.dll` 검색(항목 342,492개, 폴더 116,851개, 캐시 예열 상태) | 시간 |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

검색은 백그라운드 우선순위의 스레드 6개에서 실행되므로 PC의 나머지 작업은 계속 원활합니다. 또한 정션을
따라가지 않아서 중복 항목이 454개 적게 나옵니다.

#### Space 미리 보기(DirectLook)

| 파일 | 키를 누른 뒤 내용이 준비되기까지 |
|---|--:|
| JPEG, 3840 × 2160 | 24–86 ms |
| 소스 코드, 구문 강조 | 23–44 ms |
| 7z 압축 파일(내용 목록) | 19–31 ms |
| MP3(태그, 가사) | 27–32 ms |
| H.264 동영상, 1080p | 첫 프레임까지 146–185 ms |

#### 압축 파일

자체 엔진 [rarchive](https://github.com/gelenmedya/rarchive)로 RAR을 읽는 속도를 공식 UnRAR와
비교했습니다(압축을 풀고 모든 CRC를 확인하며, 압축 파일은 파일 캐시에 있음).

| 압축 파일 | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB, 사전 32 MB, 파일 195개 | 2.79 s | **0.28 s**(10×) |
| 400 MB 솔리드 | 0.95 s | **0.21 s**(4.5×) |
| 400 MB, 파일 520개 | 1.03 s | **0.063 s**(16×) |

#### 복사

<img alt="복사: rustyfiles와 파일 탐색기, robocopy, FastCopy, TeraCopy 비교" src="copy-speed.png" width="100%">

한 NVMe SSD에서 다른 NVMe SSD로(C:에서 E:로) 복사하며, 각 도구가 완료되었다고 알릴 때까지 잰 시간의 세 번 중앙값입니다.

| | rustyfiles | 파일 탐색기 / Files(Windows 엔진) | robocopy | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 작은 파일 10,000개(40 MB) | **1.0 s** | 17.0 s | 3.0 s | 5.1 s | 5.3 s |
| 사진과 영상 150개(3.3 GB) | **0.70 s** | 1.32 s | 1.11 s | 0.98 s | 3.02 s |
| 4.3 GB 파일 1개 | 1.53 s | 1.92 s | 1.73 s | **1.35 s** | 3.41 s |
| 작은 파일 10,000개를 DRAM 없는 SSD(exFAT)로 | 3.9 s | 44.9 s | **3.6 s** | 32.5 s | 17.4 s |

회전식 디스크(USB 케이스에 든 것 포함)에서는 rustyfiles도 파일 탐색기처럼 한 번에 파일 하나씩 복사합니다.

#### 삭제와 압축 풀기

| | rustyfiles | Windows 엔진(파일 탐색기) |
|---|--:|--:|
| 파일 20,000개(2.48 GB)를 휴지통으로 | **0.02 s** | 2.3 s |
| 파일 10,000개가 든 ZIP 압축 풀기 | **3.2 s** | 26.2 s |

휴지통 비교는 [Arke의 자체 벤치마크](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md) 방식입니다. 파일 1,000개짜리 폴더 20개를 대상으로
Delete 키를 누른 순간부터 폴더가 사라질 때까지 잽니다. Arke 0.12는 같은 파일에서 22 ms가 걸렸습니다(세 번 중앙값, rustyfiles는 19 ms).

복사 엔진은 이름 충돌을 직접 처리하고(바꾸기, 건너뛰기, 둘 다 유지), 일시 중지와 다시 시작을 지원하며,
모든 사본을 바이트 단위로 검증할 수 있고 속도를 제한할 수도 있습니다. 복사 테스트 스크립트는 `crates/rf-win/examples/copybench.rs`입니다.

모든 수치: PC 한 대(Ryzen 7 9800X3D, 32 GB, NVMe SSD, Windows 11), 2026년 11월과 12월.

</details>

## 하는 일

- **탐색.** 끌어내면 새 창이 되는 탭, 저장한 세션, 두 개의 창, 자세히·그리드·목록·
  열·사진 보기, 그룹화, 미리 보기 창, 색상 태그, 선반, 네트워크 공유, FTP와 SFTP.
- **파일.** 실행 취소와 다시 실행, 이름 일괄 바꾸기, 필요할 때 폴더 크기 계산, 트리맵으로 보는 디스크 사용량,
  탐색기의 전체 바로 가기 메뉴, 다른 모든 앱과의 끌어서 놓기.
- **압축 파일.** ZIP, 7z, RAR, tar, ISO가 폴더처럼 열리며, ZIP, 7z, tar는 안에서 편집할 수 있습니다.
- **클라우드.** hyperdrive 추가 기능을 사용하면 Google Drive, OneDrive, Dropbox를 비롯해 rclone이
  지원하는 서비스가 사이드바와 탭에서 위치로 열리고, 복사 진행 상황은 상태 센터에 표시됩니다.
- **변환.** 마우스 오른쪽 버튼 클릭 › 변환으로 사진, 소리, 동영상, 문서, 표, 압축 파일을
  다른 형식으로 바꿉니다.
- **검색.** 드라이브의 이름 색인, 그리고 앱, 파일, 즐겨찾기, Windows 설정을 찾는 빠른 검색
  (<kbd>Alt</kbd>+<kbd>Space</kbd>).
- **Windows.** 원하면 기본 파일 관리자로 쓸 수 있으며, <kbd>Win</kbd>+<kbd>E</kbd>와 다른 앱의
  열기·저장 대화 상자도 포함됩니다. Dock, 시작 메뉴, 바탕 화면을 쓸 수 있고 탐색기를 대신할 수도 있습니다(이 마지막 방식인 셸 모드는 아직 실험 기능입니다).
- **49개 언어.** 시스템 언어를 따릅니다.

<details>
<summary><b>모든 기능 자세히 보기</b></summary>

**탐색.** 탭은 끌어서 순서를 바꾸거나 새 창으로 빼낼 수 있으며, 탭을 고정하고
이름을 붙일 수 있습니다. 창의 탭을 분할 창까지 포함해
이름 붙인 세션으로 저장했다가 나중에 다시 열 수 있습니다. 새 탭은 홈이나 현재 폴더에서
열립니다(설정 › 탭 및 창). 두 개의 창. 자세히, 그리드, 목록, 열 보기(목록은 탐색기처럼 열 단위로
채울 수 있습니다), 사진을 각자의 비율대로 배치하는 사진 보기
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>), 탐색기의 간단히 보기 같은 좁은 항목 간격, 그룹화,
미리 보기 창, 검색, 색상 태그, 선반, 라이브러리, 네트워크 공유, FTP와 SFTP(서버의
폴더가 탭에서 열립니다). 자세히 보기는 여러 열로 정렬할 수 있습니다. 두 번째 머리글을 <kbd>Shift</kbd>+클릭하세요.
미리 보기 이미지는 디스크에 저장되므로 폴더를 두 번째로 열 때는 더 빠릅니다(설정 › 시스템 › 성능).
Git 상태 열. 폴더 크기는 필요할 때 계산합니다. "크기 계산"을 클릭하면 되고, 결과는 다시 시작해도 기억되며
디스크 할당 크기도 볼 수 있습니다. 폴더나 드라이브에서 "디스크 사용량 표시"를 누르면 공간을 차지하는 항목이 큰 순서대로
클릭해서 탐색할 수 있는 트리맵 옆에 나열되고, 내용이 같은 파일을 찾아 하나씩만 남기고
나머지 사본을 휴지통으로 보낼 수 있습니다. 라이브러리와 갤러리 같은 가상 폴더는
rustyfiles에서 열리며, Windows가 내 PC에 표시하는 장치(USB나 휴대폰과 연결로 연결한 휴대폰)는 홈 페이지의
장치에 나타납니다. Windows가 아는 클라우드 폴더(OneDrive, Proton Drive, Dropbox, MEGA 등)는
사이드바에 있습니다.

**파일.** 이름 바꾸기, 복사, 이동, 휴지통으로 삭제, 폴더 평탄화를 실행 취소하고 다시 실행할 수
있습니다. 이름 일괄 바꾸기. 복제, 다른 창으로 복사 또는 이동, 복사한 텍스트나
사진을 새 파일로 붙여넣기. 두 창의 폴더 비교(<kbd>Shift</kbd>+<kbd>F2</kbd>): 다른 폴더에
없거나, 더 새롭거나, 더 오래되었거나, 크기가 다른 항목이 표시되고, "다른 항목 선택"으로 복사할 항목을
선택하며, "창의 내용도 비교"는 여전히 같아 보이는 파일의 내용을 읽어 확인합니다. 시간 차이가 2초 이내면
같은 것으로 봅니다(FAT는 2초 단위로 기록합니다). 다만 FAT나 exFAT 드라이브는 현지 시간을 저장할 수 있어서,
일광 절약 시간 전환 전에 그곳에 복사한 파일은 한 시간 더 새롭거나 오래된 것으로 보일 수 있습니다. "보내기"가 포함된 탐색기의 전체 바로 가기 메뉴,
탐색기, 바탕 화면, 브라우저, Outlook과의 끌어서 놓기, 그리고 탭, 고정 폴더, 폴더, 프로그램 위에 놓기.
[Ferry](#ferry)로 다른 컴퓨터에 파일을 보내고, [HyperDownload](#hyperdownload)로 다운로드하세요.

**압축 파일.** ZIP, 7z, RAR, tar 계열, ISO가 폴더처럼 열리며, 암호가 걸린 ZIP, 7z,
RAR도 포함됩니다. ZIP, 7z, tar 안에서 추가, 삭제, 이름 바꾸기를 할 수 있습니다. ZIP, 7z, tar.zst는 모든 코어를
사용해 만듭니다. 읽기는 순수 Rust로 만든 자체 엔진 [rarchive](https://github.com/gelenmedya/rarchive)가
맡습니다([crates.io에도](https://crates.io/crates/rarchive) 있습니다). 1.3 GB WinRAR 압축 파일을
UnRAR보다 10배 빠르게 풉니다.

**변환.** 마우스 오른쪽 버튼 클릭 › 변환은 사진(JPEG, PNG, WebP, AVIF, GIF, ICO, JPEG XL, 입력은 SVG와
카메라 RAW도), 소리(MP3, AAC, FLAC, WAV, AIFF, OGG, 입력은 Opus도), 동영상(MP4, 소리만,
애니메이션 GIF, 한 프레임을 사진으로), 문서(Markdown, HTML, 텍스트를 PDF와 DOCX로, DOCX, ODT, EPUB을 PDF, 텍스트, Markdown, HTML로, 사진을
하나의 PDF로, PDF 페이지를 사진으로), 표(CSV, TSV, XLSX, ODS, JSON, HTML, Markdown), 압축 파일
(ZIP, 7z, tar.zst로)을 다른 형식으로 만들어 원본 옆에 저장합니다. 코드는 자체 제작이며, AAC와 동영상에는
Windows 자체 인코더를 사용합니다. 파일을 마우스 가운데 버튼으로 클릭하면 바꿀 수 있는 형식이 원형으로 열립니다.
<kbd>Shift</kbd>+클릭하면 형식의 옵션(품질, 비트 전송률 등)을 묻고 이를 기본값으로
저장할 수 있습니다. 터미널에서는 `rustyfiles convert <files> --to <format>`으로 같은 작업을 할 수 있습니다.

**Windows.** 원하면 기본 파일 관리자로 쓸 수 있습니다. 폴더, <kbd>Win</kbd>+<kbd>E</kbd>, 내 PC,
휴지통이 rustyfiles에서 열립니다. 원하면 다른 앱의 열기, 저장, 폴더 선택 대화 상자도
rustyfiles로 열 수 있으며(설정 › rustyfiles 및 Windows), 그 안의 고정 버튼으로 앱마다 시작 폴더를
지정할 수 있습니다. 사진 앱이나 다른 Store 앱에서 연 사진과 동영상은 폴더와 함께 전달되므로
이전, 다음 기능이 동작합니다. 탐색기의 `/select,`와 `shell:` 경로도 지원합니다. Mica, 다크 모드,
시스템 강조 색. 게임이나 렌더링이 GPU를 가득 쓰면 화면 그리기를 CPU로 옮겼다가 깜박임 없이
다시 돌아옵니다. 설정은 12개 범주로 나뉘며, 홈의 빠른 설정은 rustyfiles를 최대한 활용하기 위한 항목을
모두 한 번의 클릭으로 켤 수 있게 보여 줍니다. 화면 읽기 프로그램은 파일 목록, 탭, 사이드바,
도구 모음, 열기·저장 창을 읽습니다.

**주소 표시줄의 명령.** 탐색기처럼 <kbd>Ctrl</kbd>+<kbd>L</kbd>을 누르고 `cmd`,
`powershell`, `wt`, `code .` 등을 입력한 뒤 <kbd>Enter</kbd>를 누르세요. 입력한 텍스트는 먼저 위치(경로,
드라이브, `%VAR%`, `shell:`)로 해석되며, 열려 있는 폴더에 같은 이름의 폴더나 파일이 있으면 항상 그것이 우선합니다.
그런 위치가 없을 때만 실행 창처럼 첫 단어를 프로그램으로 찾아 열려 있는 폴더에서
시작합니다. 자동 완성에서는 아무것도 실행되지 않으며 관리자 권한을 요청하지
않습니다. 설정 › 모양 › 도구 모음 및 주소 표시줄의 스위치로 끌 수 있습니다.

**정리.** 폴더 규칙: 이름, 확장자, 종류, 크기, 기간 조건과 하나의 동작
(이동, 템플릿으로 만든 폴더로 이동, 이름 바꾸기, 휴지통). 직접 실행하면
미리 보기에 모든 단계가 표시되고 적용을 누르기 전에는 아무것도 옮기지 않으며, 실행 결과는 취소할 수 있습니다.
완전히 삭제하거나 덮어쓰는 일은 없습니다. 스스로 실행되는 규칙은 기본적으로 꺼져 있습니다.

**검색.** 빠른 검색(<kbd>Alt</kbd>+<kbd>Space</kbd>)은 앱, 파일과 폴더, 브라우저 즐겨찾기,
Windows 설정 페이지를 찾습니다. 자주 여는 항목이 먼저 나오고, 같은 글자를 입력해 전에 골랐던
항목이 첫 줄에 옵니다.

**언어.** 49개 언어를 지원하며 시스템 표시 언어를 따릅니다(설정 › 시스템에서 고를 수도
있습니다). 인터페이스는 터키어와 영어로 작성되며, 다른 언어는 Files 커뮤니티의 표현에서
출발했고 그 이후는 기계 번역입니다. 오른쪽에서 왼쪽으로 쓰는 이름과 텍스트는 오른쪽에서
왼쪽으로 읽힙니다(@ialhabbal 덕분입니다). 아랍어, 히브리어, 페르시아어에서는 Dock의 섬을 제외한 창도 좌우 반전되며, 방향은 직접 고를 수 있습니다. 수정 제안을 환영합니다.
각 언어는 `crates/rf-app/locales/`의 JSON 파일 하나입니다.

</details>

<img alt="rustyfiles가 Windows 배경 화면 폴더를 그리드 보기로 보여 주는 모습. 하나가 선택되어 오른쪽 미리 보기 창에 표시되며 배경은 HyperGlass" src="grid.png" width="100%">

## DirectLook

파일을 선택하고 <kbd>Space</kbd>를 누르세요. 동영상과 오디오는 자체 플레이어로, 이미지, 텍스트와
코드, 압축 파일의 내용, 그 밖의 모든 것은 세부 정보 카드로 보여 줍니다. 열어 둔 채로 화살표 키로
폴더를 이동할 수 있고, 파일 두 개를 선택하고 <kbd>Space</kbd>를 누르면 비교합니다. 텍스트는
선택해서 복사할 수 있습니다. 별도의 프로그램으로 실행되므로 무거운 동영상이 파일 관리자에
부담을 주지 않으며, 켜 두면 탐색기와 바탕 화면에서도 동작합니다(설정 › 미리 보기).

## Ferry

같은 네트워크에 있는 다른 컴퓨터의 rustyfiles로 파일과 폴더를 AirDrop처럼
보냅니다. 마우스 오른쪽 버튼 클릭 › **Ferry로 보내기**. 설정 › 추가 기능 › Ferry에서 켜기 전까지는 꺼져 있습니다.

<img alt="설정 › Ferry에 근처 장치 두 대가 있음. 속도를 측정한 페어링된 Windows PC와 예상 속도가 표시된 MacBook. Windows 알림이 MacBook의 파일을 받을지 묻고, 상태 표시줄에는 61퍼센트 진행 중인 전송이 표시됨" src="ferry.png" width="100%">

<sub>가상의 장치로 앱의 문구와 배치를 그대로 살려 그린 설정 › Ferry 화면입니다.</sub>

<details>
<summary><b>Ferry의 작동 방식</b></summary>

- 종단 간 암호화(QUIC, TLS 1.3)로 장치에서 장치로 곧바로 전송합니다. 서버도 계정도 없으며,
  네트워크 밖으로는 아무것도 나가지 않습니다.
- Bluetooth를 페어링하듯 장치를 페어링합니다. 두 장치에 같은 6자리 코드가 표시됩니다. 페어링된 장치의
  파일은 묻지 않고 받을 수 있으며, 그 밖의 것은 먼저 알림으로 묻습니다.
- 누가 내 컴퓨터를 볼 수 있는지 선택합니다. 아무도 못 보게, 페어링한 장치만(기본값), 또는 10분 동안
  모두에게. 설정 › Ferry를 열어 둔 동안에는 새 장치가 찾을 수 있도록 모두에게 보입니다.
- 끊어진 전송은 멈춘 지점부터 이어서 진행되며, 모든 파일은 이름을 확정하기 전에
  검사합니다. 받은 파일은 다운로드한 파일로 표시되므로, 그중 프로그램을 실행하기 전에
  SmartScreen이 확인합니다.
- 각 장치에는 예상 속도가 표시되며, **속도 테스트**로 몇 초 만에 양방향 속도를 잴 수 있습니다.
- macOS 앱도 같은 프로토콜을 사용하며, 프로토콜은 [docs/nearby-protocol.md](../nearby-protocol.md)에 정리되어 있습니다.
  Windows 방화벽이 Ferry에 대해 물으면 개인 네트워크에서 허용하세요.

</details>

## HyperDownload

rustyfiles 자체 다운로드 관리자로, 추가 기능입니다. 설정 › 추가 기능 › HyperDownload › **설치**. 파일 하나를
여러 연결로 동시에 받고, 일시 중지했다가 멈춘 지점부터 이어 받으며, 토렌트와 마그넷 링크,
다운로드 페이지를 지원하고, 다 받기 전에도 동영상을 DirectLook에서 재생합니다. 별도의
프로그램([소스](https://github.com/gelenmedya/hyperdownload), MIT)으로, 설치를 클릭할 때만
다운로드되고, 먼저 SHA-256으로 확인한 뒤 설치되며, 언제든 제거할 수 있습니다.

## 추가 기능

설정 › 추가 기능에는 같은 방식으로 설치하는 항목이 더 있습니다. 우리가 만든 것(MIT):

- **hyperdrive**: rclone을 통한 클라우드 폴더. Google Drive, OneDrive, Dropbox 등
  ([소스](https://github.com/gelenmedya/hyperdrive)).
- **hypersnip**: 화면을 캡처해 복사하기 전에 표시를 더하고(화살표, 도형, 텍스트, 번호, 흐림,
  스포트라이트, 자르기) 짧은 GIF도 만듭니다([소스](https://github.com/gelenmedya/hypersnip)).
- **HyperTask**: 창이 절대 멈추지 않는 작업 관리자. Dock에서 Windows 작업 관리자 대신
  열 수 있습니다([소스](https://github.com/gelenmedya/hypertask)).
- **RustyEQ**: Windows 전체에 적용되는 음색 조절. 저음, 고음, 폭, 파라메트릭 곡선
  ([소스](https://github.com/gelenmedya/rustyeq)).
- **inalterm**: Windows용 GPU 터미널, 실험 단계([소스](https://github.com/gelenmedya/inalterm)).

커뮤니티가 만든 추가 기능도 나란히 표시되며, 각각 커뮤니티 표시와 소스가 붙어 있습니다. 이 페이지는
스토어처럼 구성되어 있습니다. 목록의 행을 열면 세부 정보를 볼 수 있고, 테마 영역에서는 색 테마를 설치해
바로 적용합니다.

## Windows: HyperGlass(GPU 전용), Dock 및 바탕 화면

기본적으로 꺼져 있으며, 각각 따로 켜는 스위치가 있습니다. Dock과 바탕 화면은 더 이상 실험 기능이 아니지만, 아래에 설명하는 셸 모드는 아직 실험 기능입니다. 발견한 문제를 알려 주세요. rustyfiles를 실행하는 네 가지 방식(설정 › rustyfiles 및 Windows › rustyfiles 실행 방식) 중 세 가지에서는
탐색기가 뒤에서 계속 실행되며, 디스크에 있는 Windows의 어떤 것도 제거하거나 바꾸지 않습니다. 네 번째
방식인 rustyfiles를 Windows 셸로 쓰기(실험 기능)는 로그인할 때 탐색기를 시작하지 않습니다. 문제가 생기면 작은 감시 프로그램이
탐색기를 되돌려 주며, 제거하면 모든 것이 원래대로 돌아옵니다.

<img alt="아래에 rustyfiles Dock(시작과 검색, 고정 및 실행 중인 앱, 트레이와 시계의 세 섬)이 있는 바탕 화면. 왼쪽에는 고정한 앱과 최근 파일이 있는 Dock의 시작 패널, 가운데에는 adobe로 찾은 앱을 보여 주는 HyperSearch, 오른쪽에는 Wi-Fi, Bluetooth, 이더넷, 재생 중인 노래, 음량, 밝기가 있는 제어 센터" src="shell.png" width="100%">

<sub>시작 패널, HyperSearch, 제어 센터는 같은 바탕 화면의 스크린샷 세 장을 합친 것입니다(한꺼번에 열리지는 않습니다).</sub>

<details>
<summary><b>각 부분이 하는 일</b></summary>

- **HyperGlass**(설정 › 모양 › 유리 효과 및 투명도)는 다섯 번째 배경 재질입니다. 창 배경이 뒤에 있는 것을
  굴절시키고 흐리게 하는 유리가 됩니다. GPU 전용이며, CPU 렌더러를 쓰거나 Direct3D 11을 지원하지 않는
  그래픽 카드에서는 대신 Acrylic이 사용됩니다.
- **Dock**(설정 › Dock 및 바탕 화면, 스위치 하나)은 Windows 작업 표시줄 대신 모니터마다 아래(원하면 다른 가장자리)에 유리 섬 세 개를
  놓습니다. 자체 시작 패널과 검색, 실행 중이거나 고정한 앱과
  창 미리 보기, 트레이 아이콘, 제어 센터, 알림 패널입니다. 켜져 있는 동안에는 Windows 키를
  누르면 Dock의 시작 패널이 열리고, <kbd>Alt</kbd>+<kbd>Tab</kbd>은 Dock의 전환기를 엽니다.
  Dock을 끄면 Windows의 것이 되돌아옵니다.
- rustyfiles가 그리는 **바탕 화면**은 Dock과 함께 제공됩니다. 배경 화면과 아이콘이 있고,
  모서리를 둥글게 하는 옵션도 있습니다.
- **Dock 스타일**(설정 › Dock 및 바탕 화면 › Dock 모양): 분리된 섬 또는 하나의 막대를 고를 수 있고, 앱을 시작과
  검색 바로 옆에 둘 수도 있습니다.
- **HyperIsland**(설정 › Dock 및 바탕 화면 › 앱, 기본적으로 꺼짐): 가운데 섬 위에 캡슐이 나타나
  방금 바뀐 것을 보여 줍니다. 음량, 밝기, 새로 시작한 노래(탐색 막대 포함),
  헤드셋, 충전기, 키보드 언어, 안전하게 제거할 수 있는 USB 드라이브, 그리고 오래 걸리는 복사,
  이동, 다운로드의 진행 상황입니다.
- **이모지 패널과 클립보드 기록.** <kbd>Win</kbd>+<kbd>.</kbd>은 이모지,
  카오모지, 기호를 담은 자체 패널을 열며, 사용 언어로 검색할 수 있고 테마와 창 재질을 따릅니다. 셸
  모드에서는 <kbd>Win</kbd>+<kbd>V</kbd>가 클립보드 기록을 보여 주며, 복사한 이미지마다 작은 그림이 표시됩니다.
  설정 › 키보드 및 마우스 › 전역 바로 가기 키에서 켭니다.
- **셸로 사용.** 탐색기 없이도 <kbd>Win</kbd>+<kbd>R</kbd>, <kbd>Win</kbd>+<kbd>I</kbd>,
  <kbd>Win</kbd>+<kbd>Space</kbd>가 동작하고, Windows 설정이 열리며, 화면 캡처는
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, 제어 센터의 버튼 또는 `rustyfiles --snip`으로 합니다. 캡처
  알림에서는 Windows 자체 OCR로 읽은 그림 속 텍스트를 복사할 수 있습니다.
- **HyperMouse**(기본적으로 꺼짐): 포인터가 움직일 때 잔상(모션 블러)이 생기고,
  마우스를 흔들면 포인터가 커집니다. 모션 블러는 [zox](https://github.com/Tcpzox) 님의 아이디어에서 영감을 받았습니다.
- **모든 모니터의 밝기 조절.** Windows는 노트북 자체 화면에만 슬라이더를 제공하지만, Dock의
  제어 센터에는 모니터마다 슬라이더가 있습니다. 외부 모니터는 DDC/CI로 조절하는데, 최근 15년 사이의
  거의 모든 데스크톱 모니터가 DisplayPort, HDMI, DVI를 통해 이를 지원합니다. 모니터에
  슬라이더가 없으면 모니터 자체 메뉴에서 DDC/CI가 켜져 있는지 확인하세요. 일부 도크, KVM 스위치, 어댑터는
  이 신호를 전달하지 않습니다.

</details>

## macOS(베타)

같은 파일 관리자를 동일한 Rust 코어 위에서 AppKit과 Liquid Glass로 네이티브하게 그렸습니다. 탭,
두 개의 창, 모든 보기, <kbd>Space</kbd>의 Quick Look, 폴더처럼 열리는 압축 파일, 이름 일괄 바꾸기, 디스크 사용량,
선반, 색상 태그, Git 상태, 서버에 연결, Ferry, 그리고 같은 49개 언어를 제공합니다. Dock,
바탕 화면, HyperSearch, DirectLook은 아직 Windows에만 있고, HyperDownload의 Mac 빌드는
별도 릴리스로 뒤이어 나옵니다. macOS 26(Tahoe)을 실행하는 Apple silicon 및 Intel Mac을 지원합니다. Windows 앱처럼 스스로 업데이트합니다.

<a id="linux-beta"></a>

## Linux(베타)

같은 코드로 만든 Linux용 파일 관리자입니다. 탭, 두 개의 창, 여러 보기, 폴더처럼 열리는 압축 파일,
<kbd>Space</kbd>의 DirectLook, 검색, Freedesktop 아이콘 테마를 Wayland와 X11에서 사용할 수 있습니다. x86-64와 ARM용
패키지가 모든 릴리스에 포함됩니다. [Releases](https://github.com/gelenmedya/rustyfiles/releases) 페이지에서
.deb(Debian, Ubuntu), .rpm(Fedora, openSUSE), 그 밖의 배포판용 AppImage를 받을 수 있습니다.
Dock, 바탕 화면 등 셸 관련 부분은 Windows 전용입니다. 현재까지 알려진 문제: 일부 Intel 그래픽에서
텍스트가 흰 사각형으로 표시됩니다([#4156](https://github.com/gelenmedya/rustyfiles/issues/4156)). 문제 제보는
[Discord](https://discord.gg/rustyfiles)의 #linux-beta 채널이나 이슈로 보내 주세요.

<a id="install"></a>

## 설치

> **rustyfiles는 이 저장소의 Releases, [rustyfiles.com](https://rustyfiles.com), Scoop, Homebrew, [SourceForge](https://sourceforge.net/projects/rustyfiles/)에서만 다운로드하세요.** rustyfiles.org를 비롯한 비슷한 이름의 사이트는 우리 것이 아닙니다. rustyfiles.org는 암호화폐 채굴기를 숨긴 사본을 배포합니다([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [rustyfiles-win-Setup.exe를 다운로드](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)해서
(약 50 MB) 실행하세요. "Windows의 PC 보호" 화면이 나타나면 **추가 정보**를 클릭한 다음
**실행**을 누르세요. 설치 프로그램은 아직 코드 서명이 되어 있지 않으며, 모든 릴리스는
[VirusTotal](https://www.virustotal.com)로 검사합니다(검사 결과 링크는 릴리스 노트 끝에 있습니다).
rustyfiles는 자동으로 열리고 시작 메뉴에도 추가됩니다. 관리자 암호는 필요 없으며, 업데이트는
백그라운드에서 조용히 설치됩니다.

**macOS(베타).** [rustyfiles-mac.dmg를 다운로드](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg)해서
연 다음 rustyfiles를 응용 프로그램 폴더로 끌어다 놓으세요. Apple의 서명과 공증을 받았으므로 다른
Mac 앱처럼 열립니다.
또는 전용 [tap](https://github.com/gelenmedya/homebrew-rustyfiles)에서 [Homebrew](https://brew.sh)로 설치하세요.

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary><b>Scoop, 포터블, ARM64, 기본 파일 관리자, 제거</b></summary>

**[Scoop](https://scoop.sh)으로 설치:**

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

**포터블 또는 ARM64:** 포터블 zip과 ARM64 설치 프로그램(`rustyfiles-win-arm64-Setup.exe`)은
[Releases](https://github.com/gelenmedya/rustyfiles/releases) 페이지에 있습니다. Windows 11을 권장합니다. rustyfiles는
Windows 10에서도 실행되지만 시험이 덜 이루어졌고, Mica 같은 Windows 11의 일부 모양은 단순한 모양으로 대체됩니다.
Linux 패키지(x86-64 및 ARM용 .deb, .rpm, AppImage)도 같은 페이지에 있습니다. [Linux(베타)](#linux-beta)를 참고하세요.

**폴더와 <kbd>Win</kbd>+<kbd>E</kbd>를 rustyfiles로:** 설정 › rustyfiles 및 Windows › **폴더, Win+E 및 파일 탐색기를 rustyfiles에서 열기**를
켜세요. 언제든지 끌 수 있습니다.

**제거**는 다른 앱처럼 Windows 설정 › 앱에서 하세요. rustyfiles가 바꾼 모든 것이 파일 탐색기로
되돌아갑니다.

**제거 절차 없이 rustyfiles 파일이 삭제된 뒤(백신 검사, 업데이트 실패 등) 다른 앱의 열기·저장
대화 상자가 실패하거나 충돌하나요?** rustyfiles를 다시 시작하면 해결됩니다. 더 이상 시작되지
않는다면, 다음 PowerShell 명령이 모든 앱에 Windows 자체 대화 상자를 되돌려 줍니다.

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

**백신이 rustyfiles 파일을 삭제한 뒤 폴더가 더 이상 열리지 않나요**("지정한 장치, 경로 또는 파일에 액세스할 수
없습니다")? 폴더를 rustyfiles로 보내는 항목이 남아 있는데, 가리키는 프로그램이 없어진
상태입니다. PowerShell을 열고(Win+R, `powershell`) 폴더 열기를 파일 탐색기에
되돌려 주세요.

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
if ((Get-ItemProperty "HKCU:\Software\Classes\Directory\shell\open\command" -ErrorAction SilentlyContinue)."(default)" -like "*rustyfiles*") {
    Remove-Item -Recurse "HKCU:\Software\Classes\Directory\shell\open"
    reg delete "HKCU\Software\Classes\Directory\shell" /ve /f
}
```

</details>

<details>
<summary><b>소스에서 빌드하기</b></summary>

[Rust](https://rustup.rs) 1.100 이상과 "C++를 사용한 데스크톱 개발" 워크로드를 포함한
Visual Studio Build Tools가 필요합니다(의존성 중 하나인 zstd가 C 코드를 컴파일합니다).

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # builds, then installs for your user
.\scripts\install.ps1 -Default   # also makes it the default file manager
.\scripts\install.ps1 -Uninstall
```

`cargo run --release -p rf-app --bin rustyfiles`는 설치 없이 실행합니다. macOS 앱은 Windows 워크스페이스 밖의
`macos/`와 `crates/rf-mac`에 있습니다.

</details>

**질문이나 아이디어가 있나요?** [Discord](https://discord.gg/rustyfiles)에 들러 인사하거나
[rustyfiles.com](https://rustyfiles.com)을 방문하세요.

## 내부 구조

<details>
<summary><b>키보드</b></summary>

| 키 | 동작 |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | 새 탭, 탭 닫기, 닫은 탭 다시 열기 |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> 또는 <kbd>Alt</kbd>+<kbd>D</kbd> | 주소 표시줄 |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | 검색(<kbd>Enter</kbd>를 누르면 하위 폴더도 검색) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> 또는 <kbd>F1</kbd> | 명령 팔레트 |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | 방문한 폴더 찾기, 탭 찾기 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | 자세히, 그리드, 열, 카드, 목록, 사진 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>, <kbd>F6</kbd> | 두 개의 창, 창 전환 |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | 다른 창으로 복사, 이동 |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | 두 창 비교 |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | 복제 |
| <kbd>Alt</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>B</kbd> | 미리 보기 창, 사이드바 |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | 이름 바꾸기(여러 항목을 선택하면 일괄 바꾸기) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | 실행 취소, 다시 실행 |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | 숨김 항목 표시 |

모든 바로 가기 키는 설정 › 키보드 및 마우스에서 바꿀 수 있습니다. 명령을 클릭한 다음 새 키를 누르세요.

</details>

<details>
<summary><b>프로젝트 구성</b></summary>

| 크레이트 | 담긴 내용 |
|---|---|
| `crates/rf-app` | Windows 인터페이스와 두 프로그램 `rustyfiles`, `directlook`(`src/look/`) |
| `crates/rf-win` | Windows 및 셸 통합, 파일 작업 엔진 |
| `crates/rf-core` | 두 플랫폼이 공유하는 모델: 위치, 기록, 항목, 형식 |
| `crates/rf-archive` | 압축 파일 작업: 탐색, 풀기, 만들기, 편집 |
| `crates/rf-nearby` | Ferry, macOS 앱과 공유 |
| `crates/rf-convert` | 변환기의 핵심: 무엇을 무엇으로 바꾸는지, 그리고 쓰기 |
| `crates/rf-launcher` | 설치 프로그램이 앱 옆에 두는 작은 `rustyfiles.exe` |
| `crates/rf-linux` | Linux 이식판, 작업 중 |
| `crates/rf-player` | DirectLook의 동영상 및 오디오 플레이어 |
| `crates/rustdecoder` | 작업 중인 자체 동영상 엔진: MP4/MOV와 MKV/WebM. H.264, HEVC, VP9, AV1은 그래픽 카드에서 D3D11 Video로 디코딩하며 테스트에서 ffmpeg / dav1d와 비트 단위로 일치. ProRes와 DNxHR은 CPU에서 처리. 오디오와 A/V 동기화([설계](../design/rustdecoder.md)) |
| `macos/`, `crates/rf-mac` | macOS 앱(AppKit)과 Rust 코어를 잇는 브리지 |

Windows 인터페이스는 Zed 편집기의 바탕이 되는 프레임워크 [GPUI](https://gpui.rs)로 만들었습니다. 직접 만든 포크를 통해 사용하며, 포크가 추가한 내용은 FORK.md에 있습니다. [gelenmedya/rf-gpui](https://github.com/gelenmedya/rf-gpui).

</details>

<details>
<summary><b>환경 변수</b></summary>

| 변수 | 효과 |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu`, `cpu` 또는 `auto` | 창을 그릴 위치를 강제 지정 |
| `RUSTYFILES_CONFIG_DIR` = 폴더 | 설정을 다른 폴더에 저장(포터블 사용) |
| `RUSTYFILES_MULTI_INSTANCE=1` | 여러 개를 동시에 실행 허용(테스트용) |
| `GPUI_FRAME_LOG` = 파일 | 그 파일에 프레임 시간 기록 |
| `RUSTYFILES_LOOK_TRACE=1` | DirectLook의 시간 측정값을 stderr에 기록 |
| `RUSTYFILES_MUTE=1` | DirectLook을 소리 없이 재생(테스트용) |

설정은 `%APPDATA%\rustyfiles\settings.toml`에 저장되며, DirectLook의 설정은 그 옆의 `directlook.toml`에
저장됩니다.

</details>

<details>
<summary><b>만들어지는 방식</b></summary>

rustyfiles는 AI 코딩 도구로 작성되며, 이는 비밀이 아닙니다. 개발자 한 명이 무엇을 만들고 어떻게
동작해야 하는지 결정하고, 모든 변경을 실제 PC(모니터 두 대, 일상 작업)에서 시험하며,
기준에 못 미치는 것은 돌려보냅니다. 코드의 상당 부분은 AI가 작성하지만, 무엇을 배포할지는 AI가 정하지 않습니다.

이를 정직하게 유지하는 장치:

- **테스트.** 모든 변경은 푸시하기 전에 4,000개가 넘는 자동 테스트를 거칩니다.
- **측정.** 속도 수치는 앱에 내장된 테스트(설정 › 시스템 › 진단)에서 나오므로
  누구나 자신의 PC에서 확인할 수 있습니다.
- **제보.** 버그는 실제 사용자에게서 옵니다. 모든 이슈에 답변하고, 수정은 공개적으로
  진행하며, 닫기 전에 제보한 사람에게 시험해 달라고 요청합니다.
- **코드.** 모든 코드가 MIT 라이선스로 여기에 있으니 읽고 판단할 수 있습니다.

왜 Rust인가: 파일 관리자는 폴더에 파일이 100,000개 있어도 빨라야 하고, 누구의 데이터도
잃어서는 안 됩니다. Rust는 가비지 컬렉터 없이 속도를 내고, 여러 종류의 충돌을 배포 전에
원천적으로 막아 줍니다. rustyfiles는 탐색기를 다시 작성한 것이 아니라 처음부터 새로 만든 앱입니다.
탐색기와 나란히 실행되며 디스크에 있는 Windows의 어떤 것도 바꾸지 않습니다.

</details>

## 현재 상태

rustyfiles는 아직 젊은 프로젝트이며, 만든 사람은 매일 탐색기 대신 사용합니다. macOS 앱은 같은 코어 위의
첫 베타이고, Linux 이식판은 main 브랜치에서 자라고 있습니다. 버그 제보와 풀 리퀘스트를 환영합니다.

## 언론 보도

- [Windows File Explorer can't keep up with this snappy, open-source file manager, and it even replaces the taskbar](https://www.xda-developers.com/this-snappy-open-source-file-manager-even-fixes-the-windows-taskbar/), XDA Developers, 2026년 12월
- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/), How-To Geek, 2026년 12월
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/), WindowsForum, 2026년 12월
- [Explorateur de Windows : 3 alternatives open source à découvrir](https://www.it-connect.fr/3-alternatives-explorateur-fichiers-windows/), IT-Connect, 2026년 12월

## 등록된 곳

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/), 파일 탐색기의 대안으로
- [TechSpot Downloads](https://www.techspot.com/downloads/7958-rustyfiles.html)
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity), 생산성 섹션
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager), 파일 관리자 섹션
- [Scoop](https://scoop.sh), 전용 버킷에서([설치](#install) 참고)
- [Homebrew](https://brew.sh), 전용 tap에서([설치](#install) 참고)

## 기여자

100명이 넘는 사람이 rustyfiles에 코드를 보냈습니다. 지금까지 가장 많이 기여한 분들: [oakawol](https://github.com/oakawol), [denfry](https://github.com/denfry), [ElectroUndead](https://github.com/ElectroUndead), [pham-noah](https://github.com/pham-noah), [MSedgeMC](https://github.com/MSedgeMC), [NKrN2](https://github.com/NKrN2), [jokwa135](https://github.com/jokwa135), [ericplane](https://github.com/ericplane), [EgeKayseri](https://github.com/EgeKayseri), [RightFS](https://github.com/RightFS), [Ruchir317](https://github.com/Ruchir317), [JosueMeserom](https://github.com/JosueMeserom).

다음 분들은 보안 문제를 발견해 비공개로 알려 주어, 다른 사람이 알기 전에 고칠 수 있었습니다: [Ruchir317](https://github.com/Ruchir317), [ericplane](https://github.com/ericplane), [nqt-mnm](https://github.com/nqt-mnm), [Liam-G](https://github.com/Liam-G), [AlvistCruise](https://github.com/AlvistCruise), [pmrochen](https://github.com/pmrochen).

이슈를 열고, 베타를 시험하고, Discord에서 누군가에게 답해 준 모든 분도 이 프로젝트의 일부입니다. 전체 목록은 [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors)에 있습니다.

## 후원자

rustyfiles는 무료이며 앞으로도 무료입니다. 다음 분들이 [GitHub Sponsors](https://github.com/sponsors/gelenmedya)와 [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel)를 통해 작업을 후원하고 있습니다. 감사합니다!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)
- Rayzurbock

## 감사의 말

rustyfiles는 다른 사람들의 작업 위에 서 있으며, 만드는 과정에서 많은 아이디어를 빌려 왔습니다.

[Files](https://github.com/files-community/Files)는 Windows용 현대적인 파일 관리자가 어떤 모습일 수 있는지
보여 주었습니다. Files의 기능 목록은 우리의 점검표였고, 설정과 레이아웃은 우리 것의 바탕이 되었으며,
탐색기를 대신해 기본 파일 관리자가 되는 방식도 길잡이가 되었습니다. Files 커뮤니티에 감사드립니다.

[Zed](https://github.com/zed-industries/zed) 편집기의 UI 프레임워크인 [GPUI](https://gpui.rs)는
Windows에서 rustyfiles의 모든 픽셀을 GPU로 그리며, 이렇게 빠른 창을 가능하게 합니다. 이를 만들고
공유해 준 Zed 팀, 그리고 이전 버전에서 사용한 컴포넌트를 제공한 [Longbridge](https://github.com/longbridge)에
감사드립니다.

DirectLook은 macOS Quick Look의 아이디어와, 이를 Windows에 처음 가져온 Paddy Xu의
[QuickLook](https://github.com/QL-Win/QuickLook)을 따릅니다. rarchive는 Alexander Roshal의 UnRAR 소스에서
RAR 형식을 배웠습니다.

[windows-rs](https://github.com/microsoft/windows-rs), [Velopack](https://velopack.io)
(설치 및 업데이트), [Lucide](https://lucide.dev) 아이콘, [zip](https://github.com/zip-rs/zip2),
[sevenz-rust2](https://github.com/hasenbanck/sevenz-rust), [tar](https://github.com/alexcrichton/tar-rs),
[notify](https://github.com/notify-rs/notify)를 비롯한 많은 크레이트로 만들었습니다. 그림에는
Atelier Triay의 [Bricolage Grotesque](https://github.com/ateliertriay/bricolage),
[Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans),
[Doto](https://fonts.google.com/specimen/Doto)를 사용했습니다. 내장 인터페이스 글꼴 Inal Sans는
Mark Davis의 [Cal Sans UI](https://github.com/calcom/sans-ui)를 이름을 바꾸고 힌팅한 것입니다(SIL OFL 1.1,
`crates/rf-app/assets/fonts`).

## 코드 서명 정책

무료 코드 서명은 [SignPath.io](https://about.signpath.io)가, 인증서는 [SignPath Foundation](https://signpath.org)이 제공합니다.

이 저장소에서 GitHub Actions 릴리스 워크플로로 빌드한 파일만 서명하며, 모든 릴리스는 서명하기 전에 사람이
직접 승인합니다. 다른 프로젝트에서 가져와 rustyfiles와 함께 배포하는 프로그램에는 우리가 서명하지 않습니다.

- 커미터 및 검토자: [gelenmedya](https://github.com/gelenmedya). 다른 기여자의 풀 리퀘스트는 병합하기 전에
  이 사람이 검토합니다.
- 승인자: [gelenmedya](https://github.com/gelenmedya).

개인정보 보호: rustyfiles에는 원격 분석이 없습니다. 이 프로그램은 사용자 또는 프로그램을 설치하거나 운영하는 사람이
명시적으로 요청하지 않는 한 어떤 정보도 다른 네트워크 시스템으로 전송하지 않습니다. 프로그램이 만들 수 있는 연결과
각각을 끄는 방법은 [개인정보 처리방침](../../PRIVACY.md)에 정리되어 있습니다.

## 라이선스

MIT, [LICENSE](../../LICENSE)를 참고하세요. GPUI 포크는 자체 저장소에서 Zed의 Apache-2.0 라이선스를 유지합니다.
