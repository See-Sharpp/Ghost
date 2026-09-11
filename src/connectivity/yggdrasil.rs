use std::{process};
use std::error::Error;
use reqwest;
use serde::{Deserialize};
use tokio::io::AsyncWriteExt;
use std::process::Stdio;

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
const YGGDRASIL_URL: &str = "https://api.github.com/repos/yggdrasil-network/yggdrasil-go/releases/latest";
pub async fn check_yggdrasil(tx: &std::sync::mpsc::Sender<String>){

    let _ = tx.send(String::from("Checking Yggdrasil service..."));
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    if is_service_running(){
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        let _ = tx.send(String::from("Yggdrasil is running"));
    }
    else{
        match download_yggdrasil(tx).await{
            Ok(()) => {
                let _ = tx.send(String::from("Yggdrasil downloaded"));
            },
            Err(e) => {
                let _ = tx.send(e.to_string());
            }
        }
    }
}

pub async fn get_yggdrasil_url()-> Result<String, Box<dyn Error>> {

    let response = reqwest::Client::new()
        .get(YGGDRASIL_URL)
        .header("User-Agent", "ghost-tui")
        .send()
        .await?
        .error_for_status()?;


    let release: Release = response.json().await?;

    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;


    let asset = release.assets.iter().find(|asset| {
        match (os, arch) {

            ("macos","aarch64") => asset.name.contains("macos-arm64"),
            ("macos","x86_64") => asset.name.contains("macos-amd64"),

            ("windows", "x86_64") => asset.name.contains("x64.msi"),
            ("windows", "x86") => asset.name.contains("x86.msi"),
            ("windows", "aarch64") => asset.name.contains("arm64.msi"),

            ("linux", "x86_64") => asset.name.contains("amd64.deb"),
            ("linux", "aarch64") => asset.name.contains("arm64.deb"),

            _ => false
        }
    });

    match asset {
        Some(asset)=>{
            Ok(asset.browser_download_url.clone())
        }
        None=>{
            Err(format!("No downloadable assets found for {}", os).into())
        }
    }
}

pub async fn download_yggdrasil(tx: &std::sync::mpsc::Sender<String>)-> Result<(), Box<dyn Error>>{

    let _ = tx.send(String::from("Downloading Yggdrasil"));
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    let url = get_yggdrasil_url().await?;

    let file_name = url.split('/').last().ok_or("Invalid download URL")?;

    let download_path = std::env::temp_dir().join(file_name);

    let client = reqwest::Client::new();

    let mut response = client.get(url)
        .header("User-Agent", "ghost-tui")
        .send()
        .await?
        .error_for_status()?;

    if !response.status().is_success(){
        return Err(
            format!("Download failed {}",response.status()).into()
        );
    }

    let mut file = tokio::fs::File::create(&download_path).await?;

    while let Some(chunk) = response.chunk().await? {
        file.write_all(&chunk).await?;
    }

    file.flush().await?;

    #[cfg(target_os = "linux")]
    {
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
    }

    #[cfg(target_os = "macos")]
    {
        process::Command::new("open")
            .arg(&download_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }

    #[cfg(target_os = "windows")]
    {
        process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "",
                download_path.to_str().ok_or("invalid path")?
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    Ok(())
}

pub fn is_service_running() -> bool{

    if cfg!(target_os = "macos") || cfg!(target_os = "linux") {

        let process_status = process::Command::new("pgrep")
            .args(["-x",APPLICATION_NAME])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);

        process_status
    } else{

        let process_status = process::Command::new("sc")
            .args(["query", APPLICATION_NAME])
            .output()
            .map(|output| {
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("RUNNING")
            })
            .unwrap_or(false);
        process_status
    }
}
