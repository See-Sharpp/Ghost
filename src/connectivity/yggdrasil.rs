use serde::Deserialize;
use std::error::Error;
use std::process;
use std::process::Stdio;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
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
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const API_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(15);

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

    let event = if service_running().await {
        YggEvent::Running
    } else {
        YggEvent::NotFound
    };
    let _ = tx.send(event);
}

pub async fn install_yggdrasil(tx: &Sender<YggEvent>) {
    if service_running().await {
        let _ = tx.send(YggEvent::Running);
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

    let event = match download_and_install(tx).await {
        Ok(()) => YggEvent::Success,
        Err(e) => YggEvent::Failed(e.to_string()),
    };
    let _ = tx.send(event);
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
        .user_agent("ghost-tui")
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
        Duration::from_secs(5)
    } else {
        Duration::from_secs(300)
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
        tokio::time::sleep(Duration::from_millis(500)).await;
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

pub fn check_yggdrasil_conf() -> Option<Vec<serde_hjson::Value>>{
    #[cfg(target_os = "macos")]
    let path = "/etc/yggdrasil.conf";

    #[cfg(target_os = "windows")]
    let path = r"C:\ProgramData\Yggdrasil\yggdrasil.conf";

    #[cfg(target_os = "linux")]
    let path = "/etc/yggdrasil/yggdrasil.conf";

    std::fs::read_to_string(path)
        .ok()
        .and_then(|contents| serde_hjson::de::from_str::<serde_hjson::Value>(&contents).ok())
        .and_then(|config| config.find("Peers").cloned())
        .and_then(|peers| peers.as_array().cloned())
        .filter(|peers_vec| !peers_vec.is_empty())
}
pub fn add_yggdrasil_peers(){

}
