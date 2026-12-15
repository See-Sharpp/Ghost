use anyhow::{bail, Context, Result};
use std::process::{Command, Stdio};

use super::config::{encode_peers, SETUP_FLAG};

#[cfg(target_os = "macos")]
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn apple_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(super) async fn configure_peers(peers: &[String]) -> Result<()> {
    let executable = std::env::current_exe()?.canonicalize()?;
    let payload = encode_peers(peers)?;
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = tokio::process::Command::new("pkexec");
        command.arg(&executable).arg(SETUP_FLAG).arg(&payload);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let shell = format!(
            "{} {} {}",
            shell_quote(executable.to_str().context("Invalid executable path")?),
            SETUP_FLAG,
            payload
        );
        let script = format!(
            "do shell script {} with administrator privileges",
            apple_string(&shell)
        );
        let mut command = tokio::process::Command::new("/usr/bin/osascript");
        command.args(["-e", &script]);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let executable = executable
            .to_str()
            .context("Invalid executable path")?
            .replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Stop'; $p=Start-Process -FilePath '{executable}' \
             -ArgumentList '{SETUP_FLAG}','{payload}' -Verb RunAs -Wait -PassThru; exit $p.ExitCode"
        );
        let mut command = tokio::process::Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        command
    };
    let output = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .context("Cannot request administrator permission for Yggdrasil peer setup")?;
    if !output.status.success() {
        bail!(
            "Yggdrasil peer setup failed or permission was denied: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

pub(super) fn restart_service() -> Result<()> {
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("/usr/bin/systemctl");
        command.args(["restart", "yggdrasil.service"]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/bin/launchctl");
        command.args(["kickstart", "-k", "system/yggdrasil"]);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference='Stop'; Restart-Service -Name Yggdrasil",
        ]);
        command
    };
    let output = command.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        bail!(
            "Could not restart Yggdrasil: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}
