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

if [[ "$ACTION" == "uninstall" ]]; then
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

download_and_verify() {
  detect_platform
  resolve_version
  local ver_num="${RELEASE_TAG#v}"
  local asset="speeddeck_${ver_num}_${OS_NAME}_${ARCH_NAME}.tar.gz"
  local tmp_dir
  tmp_dir="$(mktemp -d)"
  trap 'rm -rf "$tmp_dir"' EXIT

  if [[ -n "$BASE_URL" ]]; then
    log "检测到平台: ${OS_NAME}/${ARCH_NAME}，准备从 ${BASE_URL} 下载 ${RELEASE_TAG} (${asset})"
  else
    log "检测到平台: ${OS_NAME}/${ARCH_NAME}，准备下载 ${RELEASE_TAG} (${asset})"
  fi

  download_asset "$asset" "${tmp_dir}/${asset}"
  download_asset "SHA256SUMS.txt" "${tmp_dir}/SHA256SUMS.txt"

  local expected actual
  expected="$(grep -E "[[:space:]]\*?${asset}\$" "${tmp_dir}/SHA256SUMS.txt" | awk '{print $1}' | head -n 1)"
  if [[ -z "$expected" ]]; then
    die "SHA256SUMS.txt 中未找到 ${asset} 的校验和，拒绝执行"
  fi

  actual="$(sha256_file "${tmp_dir}/${asset}")"
  if [[ "$actual" != "$expected" ]]; then
    die "SHA256 校验失败！预期: ${expected}，实际: ${actual}"
  fi
  log "SHA256 完整性校验通过 (${actual:0:16}...)"

  mkdir -p "$INSTALL_DIR"
  tar -xzf "${tmp_dir}/${asset}" -C "$tmp_dir"
  if [[ ! -f "${tmp_dir}/speeddeck" ]]; then
    die "压缩包中未找到 speeddeck 可执行文件"
  fi
  chmod +x "${tmp_dir}/speeddeck"
  mv -f "${tmp_dir}/speeddeck" "$BIN_PATH"
  printf '%s\n' "$RELEASE_TAG" > "$VERSION_FILE"
  log "已缓存至: $BIN_PATH"
}

NEED_DOWNLOAD=0
if [[ ! -x "$BIN_PATH" || "$ACTION" == "update" || "$ACTION" == "install" ]]; then
  NEED_DOWNLOAD=1
fi

if [[ "$NEED_DOWNLOAD" -eq 1 ]]; then
  download_and_verify
fi

if [[ "$ACTION" == "install" || "$ACTION" == "update" ]]; then
  log "完成！可将 ${INSTALL_DIR} 加入 PATH 后直接执行 speeddeck"
  exit 0
fi

exec "$BIN_PATH" "${PASS_ARGS[@]}"
