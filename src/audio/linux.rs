use super::{Endpoint, Level, Mixer, Result};
use serde::Deserialize;
use std::{collections::HashMap, io::ErrorKind, process::Command};

const NORMAL_VOLUME: f32 = 65_536.0;

#[derive(Deserialize)]
struct DeviceLevel {
    name: String,
    mute: bool,
    volume: HashMap<String, ChannelVolume>,
}

#[derive(Deserialize)]
struct ChannelVolume {
    value: u32,
}

pub fn mixer(change: Option<(Endpoint, Level, Level)>) -> Mixer {
    [Endpoint::Output, Endpoint::Input].map(|kind| {
        let change = change.filter(|(target, _, _)| *target == kind);
        endpoint(
            kind,
            change.map(|(_, previous, desired)| (previous, desired)),
        )
    })
}

fn endpoint(kind: Endpoint, change: Option<(Level, Level)>) -> Result<Level> {
    let (default, list, set_volume, set_mute) = match kind {
        Endpoint::Output => (
            "get-default-sink",
            "sinks",
            "set-sink-volume",
            "set-sink-mute",
        ),
        Endpoint::Input => (
            "get-default-source",
            "sources",
            "set-source-volume",
            "set-source-mute",
        ),
    };
    let name = pactl(&[default])?;
    let name = name.trim();
    if name.is_empty() {
        return Err("未设置默认音频设备".into());
    }

    if let Some((previous, desired)) = change {
        if desired.volume != previous.volume {
            let volume = (desired.volume.clamp(0.0, 1.0) * NORMAL_VOLUME).round() as u32;
            pactl(&[set_volume, name, &volume.to_string()])?;
        }
        if desired.muted != previous.muted {
            pactl(&[set_mute, name, if desired.muted { "1" } else { "0" }])?;
        }
    }

    let devices = pactl(&["-f", "json", "list", list])?;
    let devices: Vec<DeviceLevel> = serde_json::from_str(&devices)
        .map_err(|error| format!("无法读取音频状态（{error}）"))?;
    let device = devices
        .into_iter()
        .find(|device| device.name == name)
        .ok_or("默认音频设备不可用")?;
    let volume = device
        .volume
        .values()
        .map(|channel| channel.value)
        .max()
        .ok_or("音频设备未报告音量")?;
    Ok(Level {
        volume: (volume as f32 / NORMAL_VOLUME).min(1.0),
        muted: device.mute,
    })
}

fn pactl(args: &[&str]) -> Result<String> {
    let output = Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => "请安装 pactl 以控制系统声音".into(),
            _ => format!("无法运行 pactl（{error}）"),
        })?;
    if !output.status.success() {
        return Err(format!(
            "音频设备不可用（{}）",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}
