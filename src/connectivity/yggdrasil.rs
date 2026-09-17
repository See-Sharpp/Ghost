use reqwest;
use serde::Deserialize;
use std::error::Error;
use std::process;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

const APPLICATION_NAME: &str = "yggdrasil";
const YGGDRASIL_URL: &str =
    "https://api.github.com/repos/yggdrasil-network/yggdrasil-go/releases/latest";

#[derive(Debug, Clone)]
pub enum YggEvent {
    Checking,
    Running,
    NotFound,
    Downloading { downloaded: u64, total: Option<u64> },
    Installing,
    Success,
    Failed(String),
}

pub async fn check_yggdrasil(tx: &Sender<YggEvent>) {
    let _ = tx.send(YggEvent::Checking);
 
    if is_service_running() {
        let _ = tx.send(YggEvent::Running);
        return;
    }
 
    let _ = tx.send(YggEvent::NotFound);
 
    let result = tokio::time::timeout(Duration::from_secs(20), download_and_install(tx)).await;
 
    match result {
        Ok(Ok(())) => {
            let _ = tx.send(YggEvent::Success);
        }
        Ok(Err(e)) => {
            let _ = tx.send(YggEvent::Failed(e.to_string()));
        }
        Err(_) => {
            let _ = tx.send(YggEvent::Failed(
                "Download timed out — check your connection".into(),
            ));
        }
    }
}

async fn get_yggdrasil_url() -> Result<String, Box<dyn Error>> {
    let response = reqwest::Client::new()
        .get(YGGDRASIL_URL)
        .header("User-Agent", "ghost-tui")
        .send()
        .await?
        .error_for_status()?;
 
    let release: Release = response.json().await?;
 
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
 
    let asset = release.assets.iter().find(|asset| match (os, arch) {
        ("macos", "aarch64") => asset.name.contains("macos-arm64"),
        ("macos", "x86_64") => asset.name.contains("macos-amd64"),
 
        ("windows", "x86_64") => asset.name.contains("x64.msi"),
        ("windows", "x86") => asset.name.contains("x86.msi"),
        ("windows", "aarch64") => asset.name.contains("arm64.msi"),
 
        ("linux", "x86_64") => asset.name.contains("amd64.deb"),
        ("linux", "aarch64") => asset.name.contains("arm64.deb"),
 
        _ => false,
    });
 
    match asset {
        Some(asset) => Ok(asset.browser_download_url.clone()),
        None => Err(format!("No downloadable assets found for {} {}", os, arch).into()),
    }
}

async fn download_and_install(tx: &Sender<YggEvent>) -> Result<(), Box<dyn Error>> {
    let url = get_yggdrasil_url().await?;
    let file_name = url.split('/').last().ok_or("Invalid download URL")?;
    let download_path = std::env::temp_dir().join(file_name);
 
    let client = reqwest::Client::new();
    let mut response = client
        .get(&url)
        .header("User-Agent", "ghost-tui")
        .send()
        .await?
        .error_for_status()?;
 
    let total = response.content_length();
    let mut downloaded: u64 = 0;
    let mut last_sent = Instant::now();
 
    let mut file = tokio::fs::File::create(&download_path).await?;
 
    while let Some(chunk) = response.chunk().await? {
        downloaded += chunk.len() as u64;
        file.write_all(&chunk).await?;
        if last_sent.elapsed().as_millis() > 200 {
            let _ = tx.send(YggEvent::Downloading { downloaded, total });
            last_sent = Instant::now();
        }
    }
    file.flush().await?;
    let _ = tx.send(YggEvent::Downloading { downloaded, total });
 
    #[cfg(target_os = "linux")]
    {
        let _ = tx.send(YggEvent::Installing);
        let path_str = download_path.to_str().ok_or("invalid path")?;
 
        let output = process::Command::new("pkexec")
            .args(["/usr/bin/ghost-tui-helper", "install-deb", path_str])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;
 
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Helper install failed: {}", stderr).into());
        }
 
        if !is_service_running() {
            return Err("Install finished but the service didn't start".into());
        }
    }
 
    #[cfg(target_os = "macos")]
    {
        process::Command::new("open")
            .arg(&download_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
 
        let _ = tx.send(YggEvent::Installing);
    }
 
    #[cfg(target_os = "windows")]
    {
        process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "",
                download_path.to_str().ok_or("invalid path")?,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
 
        let _ = tx.send(YggEvent::Installing);
    }
 
    Ok(())
}

pub fn is_service_running() -> bool {
    if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
        process::Command::new("pgrep")
            .args(["-x", APPLICATION_NAME])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    } else {
        process::Command::new("sc")
            .args(["query", APPLICATION_NAME])
            .output()
            .map(|output| {
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("RUNNING")
            })
            .unwrap_or(false)
    }
}
