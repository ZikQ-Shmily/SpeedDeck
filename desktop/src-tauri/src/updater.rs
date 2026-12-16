use serde::Serialize;
use sha2::{Digest, Sha256};
use speeddeck_core::{APP_VERSION, REPO_URL};
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

const PRIMARY_DL_BASE: &str = "https://speeddeck.chaji.de/dl";
const GITHUB_RELEASE_DL_BASE: &str = "https://github.com/ZikQ-Shmily/SpeedDeck/releases/download";
const GITHUB_LATEST_API: &str =
    "https://api.github.com/repos/ZikQ-Shmily/SpeedDeck/releases/latest";

static UPDATE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct UpdateGuard;
impl Drop for UpdateGuard {
    fn drop(&mut self) {
        UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    pub current_version: &'static str,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub can_auto_update: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgressEvent {
    pub stage: &'static str,
    pub pct: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub message: String,
}

pub fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches('v');
    let main = clean.split('-').next()?;
    let mut parts = main.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver_tuple(latest), parse_semver_tuple(current)) {
        (Some(l), Some(c)) => l > c,
        _ => latest.trim().trim_start_matches('v') != current.trim().trim_start_matches('v'),
    }
}

pub fn is_valid_release_tag(tag: &str) -> bool {
    let Some(rest) = tag.strip_prefix('v') else {
        return false;
    };
    parse_semver_tuple(rest).is_some()
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

pub fn expected_platform_asset(version_num: &str) -> Option<String> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    match (os, arch) {
        ("macos", "aarch64") => Some(format!("SpeedDeck_{version_num}_macos_arm64.dmg")),
        ("macos", "x86_64") => Some(format!("SpeedDeck_{version_num}_macos_x64.dmg")),
        ("windows", "x86_64") => {
            if is_windows_installed_mode() {
                Some(format!("SpeedDeck_{version_num}_windows_x64_setup.exe"))
            } else {
                Some(format!("SpeedDeck_{version_num}_windows_x64_portable.exe"))
            }
        }
        _ => None,
    }
}

fn is_windows_installed_mode() -> bool {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("uninstall.exe").exists() {
                    return true;
                }
            }
            let lower = exe.to_string_lossy().to_ascii_lowercase();
            if lower.contains("portable") {
                return false;
            }
            if lower.contains("\\appdata\\local\\") || lower.contains("\\program files") {
                return true;
            }
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let allowed = trimmed.starts_with("https://github.com/ZikQ-Shmily/")
        || trimmed.starts_with("https://speeddeck.chaji.de/");
    if !allowed {
        return Err("仅允许打开 SpeedDeck 官方仓库或发布页面链接".into());
    }

    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(trimmed).spawn();

    #[cfg(target_os = "windows")]
    let status = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let status = Command::new("xdg-open").arg(trimmed).spawn();

    status
        .map(|_| ())
        .map_err(|e| format!("无法调用系统浏览器打开链接: {e}"))
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(12))
        .user_agent(format!("SpeedDeck-Desktop/{APP_VERSION}"))
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {e}"))
}

pub async fn check_update_info() -> Result<UpdateCheckResult, String> {
    let client = build_http_client(12)?;

    let mut latest_tag: Option<String> = None;
    let mut release_url = format!("{REPO_URL}/releases");

    // 1. Try Cloudflare Pages mirror first (fast in mainland China, zero GitHub API quota)
    if let Ok(resp) = client.get(format!("{PRIMARY_DL_BASE}/latest")).send().await {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(tag) = val.get("tag_name").and_then(|v| v.as_str()) {
                    if is_valid_release_tag(tag) {
                        latest_tag = Some(tag.to_string());
                        release_url = format!("{REPO_URL}/releases/tag/{tag}");
                    }
                }
            }
        }
    }

    // 2. Fallback to GitHub Releases REST API
    if latest_tag.is_none() {
        if let Ok(resp) = client.get(GITHUB_LATEST_API).send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(tag) = val.get("tag_name").and_then(|v| v.as_str()) {
                        if is_valid_release_tag(tag) {
                            latest_tag = Some(tag.to_string());
                            release_url = val
                                .get("html_url")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string)
                                .unwrap_or_else(|| format!("{REPO_URL}/releases/tag/{tag}"));
                        }
                    }
                }
            }
        }
    }

    let Some(tag) = latest_tag else {
        return Ok(UpdateCheckResult {
            current_version: APP_VERSION,
            latest_version: None,
            has_update: false,
            release_url,
            asset_name: None,
            can_auto_update: false,
            message: format!("当前版本 v{APP_VERSION}（暂无法连接更新服务器）"),
        });
    };

    let has_update = is_newer_version(&tag, APP_VERSION);
    let ver_num = tag.trim_start_matches('v');
    let asset_name = expected_platform_asset(ver_num);
    let can_auto_update = has_update && asset_name.is_some();
    let message = if has_update {
        format!("发现新版本 {tag}（当前 v{APP_VERSION}）")
    } else {
        format!("当前已是最新版本 ({tag})")
    };

    Ok(UpdateCheckResult {
        current_version: APP_VERSION,
        latest_version: Some(tag),
        has_update,
        release_url,
        asset_name,
        can_auto_update,
        message,
    })
}

fn emit_progress(
    app: &AppHandle,
    stage: &'static str,
    pct: f64,
    downloaded_bytes: u64,
    total_bytes: u64,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "speeddeck-update-progress",
        UpdateProgressEvent {
            stage,
            pct,
            downloaded_bytes,
            total_bytes,
            message: message.into(),
        },
    );
}

fn parse_expected_sha256(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

async fn download_text_with_fallback(
    client: &reqwest::Client,
    tag: &str,
    filename: &str,
) -> Result<String, String> {
    let urls = [
        format!("{PRIMARY_DL_BASE}/{tag}/{filename}"),
        format!("{GITHUB_RELEASE_DL_BASE}/{tag}/{filename}"),
    ];
    let mut last_err = String::new();
    for url in urls {
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(txt) = resp.text().await {
                    return Ok(txt);
                }
            }
            Ok(resp) => {
                last_err = format!("HTTP {} ({url})", resp.status());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    Err(format!("下载 {filename} 失败: {last_err}"))
}

async fn download_asset_with_progress(
    app: &AppHandle,
    client: &reqwest::Client,
    tag: &str,
    asset_name: &str,
    dest_path: &Path,
) -> Result<String, String> {
    let urls = [
        format!("{PRIMARY_DL_BASE}/{tag}/{asset_name}"),
        format!("{GITHUB_RELEASE_DL_BASE}/{tag}/{asset_name}"),
    ];
    let mut last_err = String::new();

    for url in urls {
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = format!("HTTP {}", r.status());
                continue;
            }
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };

        let total = resp.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create(dest_path)
            .await
            .map_err(|e| format!("创建临时下载文件失败: {e}"))?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut last_emit: u64 = 0;
        let mut stream_resp = resp;
        let mut failed = false;

        loop {
            match stream_resp.chunk().await {
                Ok(Some(chunk)) => {
                    if let Err(e) = file.write_all(&chunk).await {
                        last_err = format!("写入临时文件失败: {e}");
                        failed = true;
                        break;
                    }
                    hasher.update(&chunk);
                    downloaded += chunk.len() as u64;
                    if downloaded - last_emit >= 131_072 || (total > 0 && downloaded >= total) {
                        last_emit = downloaded;
                        let pct = if total > 0 {
                            5.0 + (downloaded as f64 / total as f64) * 73.0
                        } else {
                            40.0
                        };
                        let mb_done = downloaded as f64 / 1_048_576.0;
                        let msg = if total > 0 {
                            let mb_tot = total as f64 / 1_048_576.0;
                            format!("正在下载 {tag} ({mb_done:.2} / {mb_tot:.2} MB)...")
                        } else {
                            format!("正在下载 {tag} ({mb_done:.2} MB)...")
                        };
                        emit_progress(app, "downloading", pct, downloaded, total, msg);
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    last_err = format!("下载中断: {e}");
                    failed = true;
                    break;
                }
            }
        }

        if failed {
            let _ = tokio::fs::remove_file(dest_path).await;
            continue;
        }

        file.flush()
            .await
            .map_err(|e| format!("刷新下载文件失败: {e}"))?;
        drop(file);

        if downloaded < 1024 {
            last_err = "下载文件体积异常过小".into();
            let _ = tokio::fs::remove_file(dest_path).await;
            continue;
        }

        let digest = hex::encode(hasher.finalize());
        return Ok(digest);
    }

    Err(format!("下载安装包 {asset_name} 失败: {last_err}"))
}

#[cfg(target_os = "macos")]
fn find_current_macos_app_bundle() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前应用路径: {e}"))?;
    for anc in exe.ancestors() {
        if anc.extension().and_then(|e| e.to_str()) == Some("app") {
            let s = anc.to_string_lossy();
            if s.starts_with("/Volumes/") {
                return Err(
                    "当前应用正在只读磁盘镜像中运行，请先将 SpeedDeck.app 拖入「应用程序」后再使用应用内更新"
                        .into(),
                );
            }
            return Ok(anc.to_path_buf());
        }
    }
    Err("当前以开发模式运行（非 .app 应用包），无法执行原地替换更新".into())
}

pub async fn install_update_and_restart(
    app: AppHandle,
    target_tag: Option<String>,
) -> Result<(), String> {
    if UPDATE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("正在执行更新，请勿重复点击".into());
    }
    let _guard = UpdateGuard;

    let tag = match target_tag {
        Some(t) if is_valid_release_tag(&t) => t,
        _ => {
            let info = check_update_info().await?;
            if !info.has_update {
                return Err(format!("当前已是最新版本 (v{APP_VERSION})"));
            }
            info.latest_version
                .ok_or_else(|| "未能解析最新版本号".to_string())?
        }
    };

    if !is_newer_version(&tag, APP_VERSION) {
        return Err(format!("当前版本 v{APP_VERSION} 无需更新到 {tag}"));
    }

    let ver_num = tag.trim_start_matches('v');
    let asset_name = expected_platform_asset(ver_num).ok_or_else(|| {
        "当前平台暂不支持应用内自动更新，请前往 GitHub Releases 手动下载".to_string()
    })?;

    // Platform pre-flight check before downloading
    #[cfg(target_os = "macos")]
    let target_app = find_current_macos_app_bundle()?;

    #[cfg(target_os = "windows")]
    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;

    emit_progress(
        &app,
        "preparing",
        2.0,
        0,
        0,
        format!("正在获取 {tag} 校验清单..."),
    );

    let client = build_http_client(180)?;
    let sums_text = download_text_with_fallback(&client, &tag, "SHA256SUMS.txt").await?;
    let expected_sha = parse_expected_sha256(&sums_text, &asset_name)
        .ok_or_else(|| format!("SHA256SUMS.txt 中未找到 {asset_name} 的校验值，已拒绝安装"))?;

    let tmp_root = std::env::temp_dir().join(format!(
        "speeddeck-update-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    tokio::fs::create_dir_all(&tmp_root)
        .await
        .map_err(|e| format!("创建临时更新目录失败: {e}"))?;

    let asset_path = tmp_root.join(&asset_name);
    let actual_sha =
        match download_asset_with_progress(&app, &client, &tag, &asset_name, &asset_path).await {
            Ok(sha) => sha,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&tmp_root).await;
                return Err(e);
            }
        };

    emit_progress(
        &app,
        "verifying",
        80.0,
        0,
        0,
        "正在校验安装包 SHA256 完整性...",
    );
    if actual_sha != expected_sha {
        let _ = tokio::fs::remove_dir_all(&tmp_root).await;
        return Err(format!(
            "安装包 SHA256 校验失败（预期 {}...，实际 {}...），已中止更新",
            &expected_sha[..12],
            &actual_sha[..12]
        ));
    }

    #[cfg(target_os = "macos")]
    {
        emit_progress(
            &app,
            "installing",
            85.0,
            0,
            0,
            "校验通过，正在解包新版 SpeedDeck.app...",
        );
        let mnt_dir = tmp_root.join("mnt");
        let staged_app = tmp_root.join("SpeedDeck.app");
        tokio::fs::create_dir_all(&mnt_dir)
            .await
            .map_err(|e| format!("创建挂载目录失败: {e}"))?;

        let dmg_clone = asset_path.clone();
        let mnt_clone = mnt_dir.clone();
        let staged_clone = staged_app.clone();
        let unpack_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let attach = Command::new("hdiutil")
                .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
                .arg(&mnt_clone)
                .arg(&dmg_clone)
                .output()
                .map_err(|e| format!("挂载 DMG 失败: {e}"))?;
            if !attach.status.success() {
                return Err(format!(
                    "挂载 DMG 失败: {}",
                    String::from_utf8_lossy(&attach.stderr).trim()
                ));
            }

            let src_app = mnt_clone.join("SpeedDeck.app");
            let copy_result = (|| -> Result<(), String> {
                if !src_app.is_dir() {
                    return Err("DMG 镜像中未找到 SpeedDeck.app".into());
                }
                let verify = Command::new("codesign")
                    .args(["--verify", "--deep", "--strict"])
                    .arg(&src_app)
                    .output()
                    .map_err(|e| format!("执行签名完整性校验失败: {e}"))?;
                if !verify.status.success() {
                    return Err("新版 SpeedDeck.app 包签名完整性校验未通过".into());
                }
                let ditto = Command::new("ditto")
                    .arg(&src_app)
                    .arg(&staged_clone)
                    .output()
                    .map_err(|e| format!("解包新版应用失败: {e}"))?;
                if !ditto.status.success() {
                    return Err(format!(
                        "复制新版应用失败: {}",
                        String::from_utf8_lossy(&ditto.stderr).trim()
                    ));
                }
                let _ = Command::new("xattr")
                    .args(["-dr", "com.apple.quarantine"])
                    .arg(&staged_clone)
                    .output();
                Ok(())
            })();

            let _ = Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(&mnt_clone)
                .output();
            copy_result
        })
        .await
        .map_err(|e| format!("解包任务异常: {e}"))?;

        if let Err(e) = unpack_res {
            let _ = tokio::fs::remove_dir_all(&tmp_root).await;
            return Err(e);
        }

        emit_progress(
            &app,
            "restarting",
            96.0,
            0,
            0,
            "正在替换应用并准备自动重启...",
        );
        let script_path = tmp_root.join("apply_update.sh");
        let helper_script = r#"#!/bin/sh
PID="$1"
TARGET="$2"
STAGED="$3"
TMP_ROOT="$4"
BACKUP="${TARGET}.old.$$"

i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 80 ]; do
  sleep 0.2
  i=$((i + 1))
done

if mv "$TARGET" "$BACKUP" 2>/dev/null; then
  if mv "$STAGED" "$TARGET" 2>/dev/null; then
    rm -rf "$BACKUP"
  else
    mv "$BACKUP" "$TARGET" 2>/dev/null || true
  fi
fi

rm -rf "$TMP_ROOT"
open -n "$TARGET"
"#;
        tokio::fs::write(&script_path, helper_script)
            .await
            .map_err(|e| format!("写入更新脚本失败: {e}"))?;

        Command::new("/bin/sh")
            .arg(&script_path)
            .arg(std::process::id().to_string())
            .arg(&target_app)
            .arg(&staged_app)
            .arg(&tmp_root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动更新重启进程失败: {e}"))?;

        emit_progress(
            &app,
            "restarting",
            100.0,
            0,
            0,
            format!("已更新至 {tag}，正在自动重启 SpeedDeck..."),
        );
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(450)).await;
            app_clone.exit(0);
        });
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        emit_progress(
            &app,
            "restarting",
            95.0,
            0,
            0,
            "校验通过，正在安装更新并准备自动重启...",
        );
        let is_nsis = asset_name.ends_with("_setup.exe");
        let script_path = tmp_root.join("apply_update.ps1");
        let helper_ps = if is_nsis {
            r#"param([int]$AppPid, [string]$ExePath, [string]$SetupPath, [string]$TmpRoot)
try { Wait-Process -Id $AppPid -Timeout 25 -ErrorAction SilentlyContinue } catch {}
Start-Sleep -Milliseconds 400
Start-Process -FilePath $SetupPath -ArgumentList '/S' -Wait
Start-Sleep -Milliseconds 500
if (Test-Path $ExePath) {
  Start-Process -FilePath $ExePath
}
try { Remove-Item -Recurse -Force $TmpRoot -ErrorAction SilentlyContinue } catch {}
"#
        } else {
            r#"param([int]$AppPid, [string]$ExePath, [string]$NewExePath, [string]$TmpRoot)
try { Wait-Process -Id $AppPid -Timeout 25 -ErrorAction SilentlyContinue } catch {}
Start-Sleep -Milliseconds 400
$Backup = "$ExePath.old"
try {
  if (Test-Path $Backup) { Remove-Item -Force $Backup -ErrorAction SilentlyContinue }
  Move-Item -Path $ExePath -Destination $Backup -Force
  Move-Item -Path $NewExePath -Destination $ExePath -Force
  Remove-Item -Force $Backup -ErrorAction SilentlyContinue
} catch {
  if ((Test-Path $Backup) -and (-not (Test-Path $ExePath))) {
    Move-Item -Path $Backup -Destination $ExePath -Force
  }
}
if (Test-Path $ExePath) {
  Start-Process -FilePath $ExePath
}
try { Remove-Item -Recurse -Force $TmpRoot -ErrorAction SilentlyContinue } catch {}
"#
        };
        tokio::fs::write(&script_path, helper_ps)
            .await
            .map_err(|e| format!("写入更新脚本失败: {e}"))?;

        Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script_path)
            .arg(std::process::id().to_string())
            .arg(&current_exe)
            .arg(&asset_path)
            .arg(&tmp_root)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动更新重启进程失败: {e}"))?;

        emit_progress(
            &app,
            "restarting",
            100.0,
            0,
            0,
            format!("已更新至 {tag}，正在自动重启 SpeedDeck..."),
        );
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(450)).await;
            app_clone.exit(0);
        });
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = tokio::fs::remove_dir_all(&tmp_root).await;
        Err("当前平台暂不支持应用内自动更新".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v1.0.2", "1.0.1"));
        assert!(is_newer_version("v1.1.0", "1.0.9"));
        assert!(is_newer_version("v2.0.0", "1.9.9"));
        assert!(!is_newer_version("v1.0.1", "1.0.1"));
        assert!(!is_newer_version("v1.0.0", "1.0.1"));
    }

    #[test]
    fn tag_and_sha_parsing_are_strict() {
        assert!(is_valid_release_tag("v1.0.2"));
        assert!(!is_valid_release_tag("1.0.2"));
        assert!(!is_valid_release_tag("v1.0.2; rm -rf /"));

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  SpeedDeck_1.0.2_macos_arm64.dmg\n";
        assert_eq!(
            parse_expected_sha256(sums, "SpeedDeck_1.0.2_macos_arm64.dmg").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(parse_expected_sha256(sums, "other.dmg").is_none());
    }
}
