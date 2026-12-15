use serde::Deserialize;
use std::error::Error;
use std::process;
use std::process::Stdio;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

use super::{config, peer_list, setup_platform};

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
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const API_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(15);
const USER_AGENT: &str = "ghost-tui";
const DOWNLOAD_PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
const SERVICE_POLL_INTERVAL: Duration = Duration::from_millis(500);
const LINUX_INSTALL_TIMEOUT: Duration = Duration::from_secs(5);
const INTERACTIVE_INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
const SERVICE_RESTART_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
pub enum YggEvent {
    Checking,
    Running,
    NotFound,
    NeedsPeers,
    Configuring,
    Downloading { downloaded: u64, total: Option<u64> },
    Installing,
    Success,
    Failed(String),
}

pub async fn check_yggdrasil(tx: &Sender<YggEvent>) {
    let _ = tx.send(YggEvent::Checking);

    let event = if service_running().await {
        match tokio::task::spawn_blocking(config::needs_setup).await {
            Ok(Ok(false)) => YggEvent::Running,
            Ok(Ok(true)) => YggEvent::NeedsPeers,
            Ok(Err(error)) => YggEvent::Failed(error.to_string()),
            Err(error) => YggEvent::Failed(error.to_string()),
        }
    } else {
        YggEvent::NotFound
    };
    let _ = tx.send(event);
}

pub async fn install_yggdrasil(tx: &Sender<YggEvent>) {
    if service_running().await {
        let event = match configure_peers(tx).await {
            Ok(()) => YggEvent::Running,
            Err(error) => YggEvent::Failed(error.to_string()),
        };
        let _ = tx.send(event);
        return;
    }
    let online = tokio::task::spawn_blocking(super::internet_connection::has_internet)
        .await
        .unwrap_or(false);
    if !online {
        let _ = tx.send(YggEvent::Failed("Internet connection not found!".into()));
        return;
    }

    let _ = tx.send(YggEvent::Downloading {
        downloaded: 0,
        total: None,
    });

    let result = async {
        download_and_install(tx).await?;
        configure_peers(tx).await?;
        Ok::<(), Box<dyn Error>>(())
    }
    .await;
    let event = match result {
        Ok(()) => YggEvent::Success,
        Err(e) => YggEvent::Failed(e.to_string()),
    };
    let _ = tx.send(event);
}

async fn configure_peers(tx: &Sender<YggEvent>) -> Result<(), Box<dyn Error>> {
    if !tokio::task::spawn_blocking(config::needs_setup).await?? {
        return Ok(());
    }
    let _ = tx.send(YggEvent::Configuring);
    let peers = peer_list::get_peer_list().await?;
    setup_platform::configure_peers(&peers).await?;
    if !wait_for_service(SERVICE_RESTART_TIMEOUT).await {
        return Err("Yggdrasil did not become ready after peer setup".into());
    }
    Ok(())
}

async fn get_yggdrasil_url(client: &reqwest::Client) -> Result<String, Box<dyn Error>> {
    let response = client
        .get(YGGDRASIL_URL)
        .timeout(API_TIMEOUT)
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
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()?;

    let url = get_yggdrasil_url(&client).await?;
    let file_name = url.rsplit('/').next().ok_or("Invalid download URL")?;
    let download_path = std::env::temp_dir().join(file_name);

    let mut response = client.get(&url).send().await?.error_for_status()?;

    let total = response.content_length();
    let mut downloaded: u64 = 0;
    let mut last_sent = Instant::now();

    let mut file = tokio::fs::File::create(&download_path).await?;

    loop {
        let chunk = tokio::time::timeout(STALL_TIMEOUT, response.chunk())
            .await
            .map_err(|_| "Download stalled — check your connection")??;

        let Some(chunk) = chunk else { break };

        downloaded += chunk.len() as u64;
        file.write_all(&chunk).await?;
        if last_sent.elapsed().as_millis() > DOWNLOAD_PROGRESS_INTERVAL.as_millis() {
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
        let output = tokio::process::Command::new("pkexec")
            .args(["/usr/bin/ghost-tui-helper", "install-deb", path_str])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await;

        let _ = tokio::fs::remove_file(&download_path).await;

        let output = output?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Helper install failed: {}", stderr).into());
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

    let max_wait = if cfg!(target_os = "linux") {
        LINUX_INSTALL_TIMEOUT
    } else {
        INTERACTIVE_INSTALL_TIMEOUT
    };
    if !wait_for_service(max_wait).await {
        return Err(if cfg!(target_os = "linux") {
            "Install finished but the service didn't start".into()
        } else {
            "Yggdrasil isn't running yet - finish the installer, then retry".into()
        });
    }

    Ok(())
}

async fn wait_for_service(max_wait: Duration) -> bool {
    let deadline = Instant::now() + max_wait;
    loop {
        if service_running().await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(SERVICE_POLL_INTERVAL).await;
    }
}

async fn service_running() -> bool {
    tokio::task::spawn_blocking(is_service_running)
        .await
        .unwrap_or(false)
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
