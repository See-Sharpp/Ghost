use std::{process};
use std::error::Error;
use reqwest;
use serde::{Deserialize};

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
pub fn check_yggdrasil(status: &mut String){

    // for Mac and Linux
    if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
        let process_status = process::Command::new("which")
            .arg(APPLICATION_NAME)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if process_status {
            *status = String::from("Running yggdrasil");
        }
        else {
            download_yggdrasil(status);
        }
    }
    else {
        let process_status = process::Command::new("where")
            .arg(APPLICATION_NAME)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if process_status {
            *status = String::from("Running yggdrasil");
        }
        else {
            download_yggdrasil(status);
        }
    }

}

pub fn download_yggdrasil(status: &mut String){

    let result = reqwest::blocking::Client::new()
        .get(YGGDRASIL_URL)
        .header("User-Agent", "ghost-tui")
        .send();

    let response = match result {
        Ok(response) => response,
        Err(error)=>{
            println!("Failed to connect {}",error);
            return;
        }
    };

    let release: Release = match response.json() {
        Ok(release) => release,
        Err(error)=>{
            *status = format!("{}", error.description());
            return;
        }
    };

    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;


    let asset = release.assets.iter().find(|asset| {
        match (os, arch) {

            ("macos","aarch64") => asset.name.contains("macos-arm64"),
            ("macos","x86_64") => asset.name.contains("macos-amd64"),

            ("windows", "x86_64") => asset.name.contains("amd64.msi"),
            ("windows", "aarch64") => asset.name.contains("arm64.msi"),

            ("linux", "x86_64") => asset.name.contains("amd64.deb"),
            ("linux", "aarch64") => asset.name.contains("arm64.deb"),

            _ => false
        }
    });

    match asset {
        Some(asset)=>{
            *status = "Downloading Yggdrasil ".to_string() + &asset.name;
        }
        None=>{
            *status = "Downloading Yggdrasil failed.".to_string();
        }
    }
}

pub fn install_yggdrasil(){

}