use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::{sleep, timeout, Instant};

pub const STAGES: [(&str, &str); 3] = [
    ("bootloader", "tiboot3.bin"),
    ("tispl.bin", "tispl.bin"),
    ("u-boot.img", "u-boot.img"),
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DfuBootStatus {
    pub active: bool,
    pub stage: usize,
    #[serde(default)]
    pub stage_name: String,
    pub message: String,
    pub failed: bool,
    #[serde(default)]
    pub image_directory: Option<String>,
    #[serde(default)]
    pub uart_port: Option<String>,
    #[serde(default)]
    pub prompt_verified: bool,
    #[serde(default)]
    pub elapsed_ms: Option<u64>,
    #[serde(default)]
    pub reset_mode: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DfuTargetInfo {
    pub id: String,
    pub device: String,
    pub config: String,
    pub interface: String,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Target<'a> {
    id: &'a str,
    device: &'a str,
    config: &'a str,
    interface: &'a str,
    path: &'a str,
    name: &'a str,
}

impl<'a> Target<'a> {
    fn to_info(&self) -> DfuTargetInfo {
        DfuTargetInfo {
            id: self.id.to_owned(),
            device: self.device.to_owned(),
            config: self.config.to_owned(),
            interface: self.interface.to_owned(),
            path: self.path.to_owned(),
            name: self.name.to_owned(),
        }
    }
}

pub fn stage_name_for(stage_1based: usize) -> &'static str {
    match stage_1based {
        1 => STAGES[0].1,
        2 => STAGES[1].1,
        3 => STAGES[2].1,
        _ => "",
    }
}

fn targets(listing: &str) -> impl Iterator<Item = Target<'_>> {
    fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
        let value = line.split_once(key)?.1;
        if let Some(quoted) = value.strip_prefix('"') {
            return quoted.split_once('"').map(|(value, _)| value);
        }
        value.split_once(',').map(|(value, _)| value)
    }
    listing.lines().filter_map(|line| {
        let (id, _) = line.strip_prefix("Found DFU: [")?.split_once(']')?;
        let target = Target {
            id,
            device: field(line, "devnum=")?,
            config: field(line, "cfg=")?,
            interface: field(line, "intf=")?,
            path: field(line, "path=")?,
            name: field(line, "name=")?,
        };
        (target.id.starts_with("0451:")
            && !target.path.is_empty()
            && target
                .path
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'-' | b'.')))
        .then_some(target)
    })
}

pub fn tool() -> Result<PathBuf> {
    let relative = Path::new("texas-instruments/tools/dfu-util/dfu-util.exe");
    let mut candidates = Vec::new();
    if let Ok(env_path) = std::env::var("AI_HIL_DFU_UTIL") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("dfu-util.exe"));
            candidates.push(dir.join("dfu-util/dfu-util.exe"));
            candidates.push(dir.join(relative));
        }
    }
    candidates.push(relative.to_path_buf());
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(relative),
    );
    for candidate in candidates {
        if candidate.is_file() {
            return candidate.canonicalize().context("Resolve bundled dfu-util");
        }
    }
    // Also allow a system installation when Studio is launched outside the source tree.
    Ok(PathBuf::from("dfu-util.exe"))
}

fn rom_handoff(stdout: &str, stderr: &str) -> bool {
    stdout.contains("Download done.")
        && stderr.contains("unable to read DFU status after completion (LIBUSB_ERROR_PIPE)")
}

async fn dfu(exe: &Path, args: &[&str], duration: Duration, rom_download: bool) -> Result<String> {
    let mut command = Command::new(exe);
    command.args(args).kill_on_drop(true);
    let output = timeout(duration, command.output())
        .await
        .context("dfu-util timed out")?
        .context("Could not run dfu-util. Install dfu-util or use the bundled Windows tool")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The ROM can switch to SPL before WinUSB reads the final status.
    // The next named DFU target still has to appear before we send anything else.
    if !(output.status.success() || rom_download && rom_handoff(&stdout, &stderr)) {
        let detail = stderr.trim();
        bail!(
            "dfu-util failed ({}): {}",
            output.status,
            if detail.is_empty() {
                stdout.trim()
            } else {
                detail
            }
        );
    }
    Ok(stdout.into_owned())
}

pub async fn probe_targets() -> Result<Vec<DfuTargetInfo>> {
    if !cfg!(windows) {
        bail!("USB DFU target probing requires Windows");
    }
    let exe = tool()?;
    let listing = dfu(&exe, &["-l"], Duration::from_secs(4), false).await?;
    Ok(targets(&listing).map(|t| t.to_info()).collect())
}

pub fn validate_image_directory(directory: &Path) -> Result<Vec<PathBuf>> {
    let directory = directory
        .canonicalize()
        .context("Open the selected firmware folder")?;
    let mut images = Vec::new();
    for (_, filename) in STAGES {
        let image = directory.join(filename);
        let metadata = image
            .metadata()
            .with_context(|| format!("Find {filename} in the firmware folder"))?;
        if !metadata.is_file() || metadata.len() == 0 {
            bail!("{filename} must be a nonempty firmware file");
        }
        images.push(image);
    }
    Ok(images)
}

pub async fn boot(directory: &Path, progress: impl Fn(usize, String)) -> Result<()> {
    if !cfg!(windows) {
        bail!("This USB DFU action requires Windows");
    }
    let exe = tool()?;
    let images = validate_image_directory(directory)?;

    let mut usb_path = String::new();
    let mut previous_ubo = None;
    for (index, (alt, filename)) in STAGES.into_iter().enumerate() {
        progress(index, format!("Waiting for USB DFU target {alt}"));
        let end = Instant::now() + Duration::from_secs(25);
        loop {
            let listing = dfu(&exe, &["-l"], Duration::from_secs(4), false).await?;
            let entries: Vec<_> = targets(&listing).collect();
            let mut matches = entries.iter().filter(|target| {
                if index == 0 {
                    target.id == "0451:6165"
                        && target.name == alt
                        && entries.iter().any(|other| {
                            other.path == target.path
                                && other.id == target.id
                                && other.name == "SocId"
                        })
                } else {
                    target.path == usb_path && target.name == alt
                }
            });
            let candidate = matches.next();
            if matches.next().is_some() {
                bail!("Multiple targets match {alt}. Disconnect extra TI DFU devices and retry");
            }
            if index == 2 && candidate.is_none() {
                previous_ubo = None;
            }
            if let Some(target) =
                candidate.filter(|target| previous_ubo.as_deref() != Some(target.device))
            {
                if index == 0 {
                    usb_path = target.path.to_owned();
                }
                if index == 1 {
                    previous_ubo = entries
                        .iter()
                        .find(|entry| entry.path == usb_path && entry.name == STAGES[2].0)
                        .map(|entry| entry.device.to_owned());
                }
                progress(index, format!("Sending {filename} to USB port {usb_path}"));
                let image = images[index]
                    .to_str()
                    .context("Firmware path must be valid Unicode")?;
                let mut args = vec![
                    "-d",
                    target.id,
                    "-p",
                    target.path,
                    "-c",
                    target.config,
                    "-i",
                    target.interface,
                    "-a",
                    alt,
                    "-D",
                    image,
                ];
                if index != 0 {
                    args.push("-R");
                }
                dfu(&exe, &args, Duration::from_secs(45), index == 0)
                    .await
                    .with_context(|| {
                        format!("Stage {} ({filename}), USB port {usb_path}", index + 1)
                    })?;
                break;
            }
            if Instant::now() >= end {
                if index == 0 {
                    bail!("ROM USB DFU (0451:6165, bootloader + SocId) did not appear. Check the USB data cable, WinUSB driver and board boot mode, then reset the board and retry");
                }
                bail!("USB DFU target {alt} did not re-enumerate on port {usb_path} after {}. Check the preceding SPL output in the main UART and use the matching DFU-enabled AM62x-LP GP image set", STAGES[index - 1].1);
            }
            sleep(Duration::from_millis(125)).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{rom_handoff, stage_name_for, targets, validate_image_directory};

    #[test]
    fn accepts_pipe_error_only_after_completed_rom_download() {
        let status = "unable to read DFU status after completion (LIBUSB_ERROR_PIPE)";
        assert!(rom_handoff("Download done.", status));
        assert!(!rom_handoff("Download in progress", status));
        assert!(!rom_handoff("Download done.", "Error during download"));
    }

    #[test]
    fn parses_only_ti_dfu_with_a_physical_port() {
        let listing = concat!(
            "Found DFU: [0451:6165] ver=0200, devnum=62, cfg=1, intf=0, path=\"1-2.3\", alt=0, name=\"bootloader\", serial=\"01.00.00.00\"\n",
            "Found DFU: [0451:6165] ver=0200, devnum=62, cfg=1, intf=0, path=\"1-2.3\", alt=1, name=\"SocId\", serial=\"01.00.00.00\"\n",
            "Found Runtime: [0451:6165] ver=0200, devnum=62, cfg=1, intf=0, path=\"1-2.3\", alt=0, name=\"bootloader\", serial=\"other\"\n",
            "Found DFU: [ffff:6165] ver=0200, devnum=62, cfg=1, intf=0, path=\"1-2.3\", alt=0, name=\"bootloader\", serial=\"other\"\n",
            "Found DFU: [0451:6165] ver=0200, devnum=62, cfg=1, intf=0, path=\"UNKNOWN\", alt=0, name=\"bootloader\", serial=\"other\"\n",
        );
        let entries: Vec<_> = targets(listing).collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "1-2.3");
        assert_eq!(entries[0].name, "bootloader");
        assert_eq!(entries[1].name, "SocId");
    }

    #[test]
    fn maps_stage_names() {
        assert_eq!(stage_name_for(0), "");
        assert_eq!(stage_name_for(1), "tiboot3.bin");
        assert_eq!(stage_name_for(2), "tispl.bin");
        assert_eq!(stage_name_for(3), "u-boot.img");
        assert_eq!(stage_name_for(4), "");
    }

    #[test]
    fn validate_image_directory_checks_all_three_files() {
        let dir = std::env::temp_dir().join(format!("ai-hil-dfu-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(validate_image_directory(&dir).is_err());

        std::fs::write(dir.join("tiboot3.bin"), b"1").unwrap();
        std::fs::write(dir.join("tispl.bin"), b"2").unwrap();
        std::fs::write(dir.join("u-boot.img"), b"").unwrap();
        assert!(validate_image_directory(&dir).is_err());

        std::fs::write(dir.join("u-boot.img"), b"3").unwrap();
        let images = validate_image_directory(&dir).unwrap();
        assert_eq!(images.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
