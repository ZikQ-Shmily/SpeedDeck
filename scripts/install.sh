#!/usr/bin/env bash
set -euo pipefail

# SpeedDeck CLI one-key runner / installer for Linux and macOS.
# Downloads the official binary from Cloudflare Pages mirror or GitHub Releases,
# verifies SHA256 before execution, caches in user-local directory (no sudo required),
# and forwards all arguments.

REPO="ZikQ-Shmily/SpeedDeck"
DEFAULT_BASE_URL="__SPEEDDECK_ORIGIN__"
BASE_URL="${SPEEDDECK_BASE_URL:-}"
INSTALL_DIR="${SPEEDDECK_INSTALL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/speeddeck/bin}"
BIN_PATH="$INSTALL_DIR/speeddeck"
VERSION_FILE="$INSTALL_DIR/.version"

ACTION="run"
TARGET_VERSION="${SPEEDDECK_VERSION:-latest}"
PASS_ARGS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --install-only)
      ACTION="install"
      shift
      ;;
    --update)
      ACTION="update"
      shift
      ;;
    --uninstall)
      ACTION="uninstall"
      shift
      ;;
    --install-version)
      TARGET_VERSION="${2:?missing version}"
      shift 2
      ;;
    --mirror)
      BASE_URL="${2:?missing mirror base url}"
      shift 2
      ;;
    *)
      PASS_ARGS+=("$1")
      shift
      ;;
  esac
done

if [[ -z "$BASE_URL" && "$DEFAULT_BASE_URL" == http* ]]; then
  BASE_URL="$DEFAULT_BASE_URL"
fi
BASE_URL="${BASE_URL%/}"

log() {
  printf '[SpeedDeck] %s\n' "$*" >&2
}

die() {
  printf '[SpeedDeck][ERROR] %s\n' "$*" >&2
  exit 1
}

LINK_PATHS=(
  "/usr/local/bin/speeddeck"
  "$HOME/.local/bin/speeddeck"
)

if [[ "$ACTION" == "uninstall" ]]; then
  for lp in "${LINK_PATHS[@]}"; do
    if [[ -L "$lp" ]]; then
      target="$(readlink "$lp" 2>/dev/null || true)"
      if [[ "$target" == "$BIN_PATH" ]]; then
        rm -f "$lp" 2>/dev/null || true
      fi
    fi
  done
  rm -f "$BIN_PATH" "$VERSION_FILE"
  if [[ -d "$INSTALL_DIR" ]]; then
    rmdir "$INSTALL_DIR" 2>/dev/null || true
  fi
  log "已卸载 SpeedDeck CLI ($BIN_PATH)"
  exit 0
fi

detect_platform() {
  local os arch
  os="$(uname -s | tr '[:upper:]' '[:lower:]')"
  arch="$(uname -m)"

  case "$os" in
    linux) OS_NAME="linux" ;;
    darwin) OS_NAME="darwin" ;;
    *) die "不支持的操作系统: $os" ;;
  esac

  case "$arch" in
    x86_64|amd64) ARCH_NAME="amd64" ;;
    aarch64|arm64) ARCH_NAME="arm64" ;;
    *) die "不支持的 CPU 架构: $arch" ;;
  esac
}

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$file" | awk '{print $NF}'
  else
    die "缺少 SHA256 校验工具 (sha256sum / shasum / openssl)"
  fi
}

curl_fetch() {
  local attempt rc=1
  for attempt in 1 2 3; do
    if [[ "$attempt" -le 2 ]]; then
      if curl -4 -fsSL --connect-timeout 10 --speed-limit 1024 --speed-time 15 --max-time 60 "$@"; then
        return 0
      else
        rc=$?
      fi
    else
      if curl -fsSL --connect-timeout 10 --speed-limit 1024 --speed-time 15 --max-time 60 "$@"; then
        return 0
      else
        rc=$?
      fi
    fi
    sleep 1
  done
  return "$rc"
}

resolve_version() {
  if [[ "$TARGET_VERSION" != "latest" ]]; then
    RELEASE_TAG="${TARGET_VERSION#v}"
    RELEASE_TAG="v${RELEASE_TAG}"
    return
  fi

  local tag=""
  if [[ -n "$BASE_URL" ]]; then
    tag="$(curl_fetch "${BASE_URL}/dl/latest" 2>/dev/null | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 || true)"
  fi

  if [[ -z "$tag" ]]; then
    tag="$(curl -fsSI --connect-timeout 12 "https://github.com/${REPO}/releases/latest" 2>/dev/null | tr -d '\r' | sed -n 's|^[Ll]ocation:.*\/releases\/tag\/\(v[^[:space:]]*\).*|\1|p' | head -n 1 || true)"
  fi

  if [[ -z "$tag" ]]; then
    tag="$(curl_fetch "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 || true)"
  fi

  if [[ -z "$tag" ]]; then
    die "无法获取最新版本号，请检查网络或指定 --install-version v1.0.0"
  fi
  RELEASE_TAG="$tag"
}

download_asset() {
  local filename="$1"
  local dest="$2"
  local gh_url="https://github.com/${REPO}/releases/download/${RELEASE_TAG}/${filename}"

  if [[ -n "$BASE_URL" ]]; then
    local mirror_url="${BASE_URL}/dl/${RELEASE_TAG}/${filename}"
    if curl_fetch "$mirror_url" -o "$dest" 2>/dev/null; then
      return 0
    fi
    log "通过分发站点下载 ${filename} 失败，自动回退至 GitHub Releases..."
  fi

  curl_fetch "$gh_url" -o "$dest" || die "下载失败: ${gh_url}"
}

TMP_DIR=""
cleanup_tmp() {
  if [[ -n "${TMP_DIR:-}" && -d "$TMP_DIR" ]]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup_tmp EXIT

download_and_verify() {
  detect_platform
  resolve_version
  local ver_num="${RELEASE_TAG#v}"
  local asset="speeddeck_${ver_num}_${OS_NAME}_${ARCH_NAME}.tar.gz"
  TMP_DIR="$(mktemp -d)"

  if [[ -n "$BASE_URL" ]]; then
    log "检测到平台: ${OS_NAME}/${ARCH_NAME}，准备从 ${BASE_URL} 下载 ${RELEASE_TAG} (${asset})"
  else
    log "检测到平台: ${OS_NAME}/${ARCH_NAME}，准备下载 ${RELEASE_TAG} (${asset})"
  fi

  download_asset "$asset" "${TMP_DIR}/${asset}"
  download_asset "SHA256SUMS.txt" "${TMP_DIR}/SHA256SUMS.txt"

  local expected actual
  expected="$(grep -E "[[:space:]]\*?${asset}\$" "${TMP_DIR}/SHA256SUMS.txt" | awk '{print $1}' | head -n 1)"
  if [[ -z "$expected" ]]; then
    die "SHA256SUMS.txt 中未找到 ${asset} 的校验和，拒绝执行"
  fi

  actual="$(sha256_file "${TMP_DIR}/${asset}")"
  if [[ "$actual" != "$expected" ]]; then
    die "SHA256 校验失败！预期: ${expected}，实际: ${actual}"
  fi
  log "SHA256 完整性校验通过 (${actual:0:16}...)"

  mkdir -p "$INSTALL_DIR"
  tar -xzf "${TMP_DIR}/${asset}" -C "$TMP_DIR"
  if [[ ! -f "${TMP_DIR}/speeddeck" ]]; then
    die "压缩包中未找到 speeddeck 可执行文件"
  fi
  chmod +x "${TMP_DIR}/speeddeck"
  mv -f "${TMP_DIR}/speeddeck" "$BIN_PATH"
  printf '%s\n' "$RELEASE_TAG" > "$VERSION_FILE"
  log "已缓存至: $BIN_PATH"
  cleanup_tmp
  TMP_DIR=""
}

ensure_in_path() {
  if [[ "${SPEEDDECK_NO_PATH:-0}" == "1" ]]; then
    return 0
  fi

  # 1. If $INSTALL_DIR is already in PATH, nothing extra needed
  case ":${PATH:-}:" in
    *":${INSTALL_DIR}:"*)
      log "命令 speeddeck 已就绪，现在可直接执行 speeddeck"
      return 0
      ;;
  esac

  # 2. Prefer creating a symlink in a writable directory already in PATH (takes effect immediately, no reload!)
  local candidate_dir
  for candidate_dir in "/usr/local/bin" "$HOME/.local/bin"; do
    case ":${PATH:-}:" in
      *":${candidate_dir}:"*)
        if [[ -d "$candidate_dir" && -w "$candidate_dir" ]]; then
          if ln -sf "$BIN_PATH" "${candidate_dir}/speeddeck" 2>/dev/null; then
            log "已自动链接至 ${candidate_dir}/speeddeck，现在可直接执行 speeddeck"
            return 0
          fi
        fi
        ;;
    esac
  done

  # For root on minimal Linux where /usr/local/bin might not exist yet
  if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    if mkdir -p /usr/local/bin 2>/dev/null && ln -sf "$BIN_PATH" /usr/local/bin/speeddeck 2>/dev/null; then
      log "已自动链接至 /usr/local/bin/speeddeck，现在可直接执行 speeddeck"
      return 0
    fi
  fi

  # 3. Fallback: idempotently append INSTALL_DIR to user shell profile(s)
  local shell_name rc_files=() rc updated=""
  shell_name="$(basename "${SHELL:-}")"
  case "$shell_name" in
    zsh) rc_files=("$HOME/.zshrc") ;;
    bash) rc_files=("$HOME/.bashrc" "$HOME/.profile") ;;
    *) rc_files=("$HOME/.profile" "$HOME/.bashrc") ;;
  esac

  local path_line="export PATH=\"${INSTALL_DIR}:\$PATH\""
  for rc in "${rc_files[@]}"; do
    if [[ -f "$rc" ]] && grep -Fq "$INSTALL_DIR" "$rc" 2>/dev/null; then
      updated="$rc"
      break
    fi
    if [[ -w "$rc" || ( ! -e "$rc" && -w "$(dirname "$rc")" ) ]]; then
      {
        printf '\n# SpeedDeck CLI\n'
        printf '%s\n' "$path_line"
      } >> "$rc"
      updated="$rc"
      break
    fi
  done

  if [[ -n "$updated" ]]; then
    log "已自动将 ${INSTALL_DIR} 写入 ${updated}；请执行: source ${updated}（或重开终端）后直接运行 speeddeck"
  else
    log "完成！可将 ${INSTALL_DIR} 加入 PATH 后直接执行 speeddeck"
  fi
}

NEED_DOWNLOAD=0
if [[ ! -x "$BIN_PATH" || "$ACTION" == "update" || "$ACTION" == "install" ]]; then
  NEED_DOWNLOAD=1
fi

if [[ "$NEED_DOWNLOAD" -eq 1 ]]; then
  download_and_verify
  ensure_in_path
elif ! command -v speeddeck >/dev/null 2>&1; then
  ensure_in_path
fi

if [[ "$ACTION" == "install" || "$ACTION" == "update" ]]; then
  exit 0
fi

exec "$BIN_PATH" "${PASS_ARGS[@]}"
