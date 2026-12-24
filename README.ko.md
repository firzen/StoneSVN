# StoneSVN

[공식 웹사이트](https://stonesvn.github.io)

[English](README.md) | [简体中文](README.cn.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | 한국어

StoneSVN은 Tauri, Rust, Vue 3로 만든 크로스 플랫폼 SVN 데스크톱 클라이언트입니다. SVN의 중앙 집중식 버전 관리 모델을 유지하면서 Git 클라이언트처럼 명확한 작업 사본 경험을 제공합니다.

StoneSVN은 [OrcaSVN](https://github.com/wustites/OrcaSVN)의 포크이며, 이를 기반으로 개발과 개선을 이어가고 있습니다. 프로젝트의 기반을 제공한 OrcaSVN의 원저자와 기여자 여러분께 감사드립니다. 원본 MIT 라이선스와 저작권 고지는 [LICENSE](LICENSE)에 보존되어 있습니다.

![StoneSVN 애플리케이션 화면](docs/images/screenshots/ko-workspace-light.png)

현재 소스의 개발 화면으로, 2026-10-18에 가상의 프로젝트, 경로 및 Diff 데이터로 촬영했습니다. 실제 저장소나 개인 정보는 포함하지 않습니다. [다크 테마](docs/images/screenshots/ko-workspace-dark.png).

현재 정식 버전은 **1.11.0**입니다. [릴리스 노트](docs/releases/v1.11.0.md)를 확인하세요.

Git 작업 공간, 선택 파일 커밋과 업로드, 업데이트 보호, 충돌 복구 및 필요 시 Git 런타임을 지원합니다. [Git 지원 및 제한](docs/git-support.md)을 참고하세요.

속성 트리에 무시된 파일과 디렉터리를 표시하며 커밋 변경 목록에는 포함하지 않습니다.

## 주요 기능

- 프로젝트 사이드바에서 작업 사본 전환, 드래그 정렬 및 너비 조절을 지원하며 상단 도구 모음에서 주요 작업에 접근
- `*`, `?`, `**` 와일드카드 파일 필터를 설정하고 추가 및 커밋 시 대상 범위 확인
- 텍스트 Diff와 이미지를 미리 보고 바이너리 파일 및 디렉터리를 외부 앱으로 열기
- 프로젝트 트리에서 파일과 디렉터리 속성을 탐색하고 일반 SVN 속성과 사용자 정의 텍스트 속성을 편집. 적용 후 별도 커밋 필요
- 로컬 변경 사항, 버전 관리되지 않은 파일, 충돌 및 누락된 파일을 `git status`와 유사한 그룹으로 표시
- 체크아웃, 업데이트, 파일 또는 디렉터리를 선택하여 커밋, 버전 관리에 추가, 변경 되돌리기 및 작업 사본 정리
- 파일이나 텍스트 변경 블록을 로컬 스태시에 저장하고 원래 작업 사본에 복원
- 커밋 타임라인과 페이지별 파일 기록을 확인하고 과거 Diff 및 인접 리비전 탐색
- 중국어 간체, 중국어 번체, 영어, 일본어 및 한국어 지원
- Windows, macOS, Linux와 라이트 및 다크 테마 지원

Switch와 범용 Merge는 다른 SVN 클라이언트나 명령줄에서 수행합니다. 충돌은 읽기 전용 미리보기와 나란히 비교하는 화면에서 텍스트 구간 선택, 결과 편집 및 속성 값 검토를 지원합니다. 파일의 편집／삭제 트리 충돌은 유지 또는 삭제를 선택할 수 있으며, 그 밖의 트리 충돌이나 읽을 수 없는 내용은 수동으로 처리합니다. 속성 페이지에서는 이력을 유지하는 이름 변경／이동, 영향 범위를 확인하는 재귀 되돌리기, 변경 없는 파일이나 디렉터리의 지정 리비전 복원, 로컬 파일을 보존하는 일반 추가 취소를 지원합니다. 관련 변경은 별도 커밋이 필요합니다. 저장소 주소 이전은 동일 저장소의 주소 변경에만 사용합니다.

## 설치

[GitHub Releases](https://github.com/firzen/StoneSVN/releases)에서 Windows, macOS 및 Linux용 설치 파일을 다운로드하세요.

macOS에서는 Intel Mac용 `x64` DMG 또는 Apple Silicon용 `aarch64` DMG를 선택하세요. 이 Mac에 관하여에서 칩 종류를 확인할 수 있습니다.

macOS 버전은 무료 Ad-hoc 서명을 사용하며 Apple 공증을 받지 않았습니다. StoneSVN을 응용 프로그램 폴더로 옮긴 후 첫 실행이 차단되면 시스템 설정 → 개인정보 보호 및 보안 → 그래도 열기에서 허용하세요. 회사에서 관리하는 Mac은 IT 관리자의 승인이 필요할 수 있습니다. [macOS 빌드 및 배포 안내(중국어)](docs/macos-distribution.zh-CN.md)를 참고하세요.

공식 설치 파일에는 SVN이 포함됩니다. 사용자 지정 경로가 있으면 해당 실행 파일을 사용합니다. 비워 두면 내장 SVN을 먼저 실행하고 실패 시 시스템 SVN을 시도합니다. 설정에서 사용 중인 SVN을 확인할 수 있습니다.

## 빠른 시작

1. StoneSVN을 열고 프로젝트 목록 하단에서 로컬 복사본 추가로 기존 작업 사본을 열거나 원격 복사본 추가로 저장소를 체크아웃합니다.
2. 작업 공간에서 변경됨, 버전 관리 안 됨, 충돌 또는 누락 상태로 파일을 필터링합니다.
3. 파일을 선택하여 Diff를 확인한 다음 Commit 페이지에서 변경 사항을 검토하고 커밋합니다.
4. 커밋 전에 Update를 실행하고 충돌이 있다면 먼저 해결합니다.

자세한 사용 방법은 [QUICKSTART.md](QUICKSTART.md)를 참고하세요.

## 속성, 내보내기 및 파일 기록

속성 페이지는 프로젝트 트리, 재귀 파일 검색 및 SVN 속성 편집을 제공합니다. 관리 대상 파일이나 디렉터리를 새 디렉터리로 내보내면 로컬 변경 사항을 유지하고 `.svn` 메타데이터를 제외합니다. 삭제 예약 또는 로컬 변경이 없는 관리 대상 파일의 지정 리비전 복원 후에는 변경 사항을 검토하고 별도로 커밋합니다. 파일 기록에서 항목을 두 번 클릭하면 Diff를 볼 수 있습니다.

![가상 데이터를 사용한 속성 화면](docs/images/screenshots/ko-properties.png)

[다크 테마](docs/images/screenshots/ko-properties-dark.png).

## 로컬 개발

요구 사항:

- Node.js 18 이상
- 최신 안정 버전 Rust 도구 체인
- SVN CLI 1.10 이상
- 플랫폼에 필요한 Tauri 2 빌드 종속성

```bash
npm ci
npm run tauri dev
```

변경 사항을 제출하기 전에 다음 명령을 실행하세요.

```bash
npm run check
```

환경 설정과 문제 해결은 [SETUP.md](SETUP.md), 기여 지침은 [CONTRIBUTING.md](CONTRIBUTING.md)를 참고하세요.

## 프로젝트 구조

```text
src/                    Vue 3 프런트엔드
  api/                  Tauri 명령 래퍼
  composables/          재사용 가능한 작업 공간 로직
  i18n/                 현지화 리소스
  stores/               Pinia 상태
  views/                애플리케이션 화면
src-tauri/src/
  main.rs               Tauri 명령 경계
  svn/executor.rs       SVN 프로세스 실행 및 시간 초과
  svn/operations.rs     SVN 인수 구성
  svn/parser.rs         XML 및 텍스트 결과 파싱
.github/workflows/      릴리스 워크플로
```

## 설계 원칙

- **예측 가능성:** UI 작업은 가능한 한 명확한 SVN 명령에 대응합니다.
- **변경 전 검토:** 커밋하거나 되돌리기 전에 상태와 Diff를 먼저 표시합니다.
- **안전한 인수 경계:** `--`를 사용하여 파일 대상과 명령 옵션을 구분합니다.
- **명확한 피드백:** 오류에 원래 SVN 컨텍스트를 유지하여 진단하기 쉽게 합니다.

## 라이선스

[MIT](LICENSE)
