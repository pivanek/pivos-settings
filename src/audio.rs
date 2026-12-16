//! Sound through PipeWire's PulseAudio interface: `pactl -f json` to read,
//! pactl commands to change. Device names are passed as single arguments.

use serde_json::Value;

use crate::command;

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    pub description: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub description: String,
    pub volume: u32, // percent, loudest channel
    pub mute: bool,
    pub ports: Vec<Port>,
    pub active_port: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub index: u32,
    pub app: String,
    pub media: String,
    pub volume: u32,
    pub mute: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub description: String,
    pub profiles: Vec<Profile>,
    pub active: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    pub sinks: Vec<Device>,
    pub sources: Vec<Device>,
    pub streams: Vec<Stream>,
    pub cards: Vec<Card>,
    pub default_sink: String,
    pub default_source: String,
}

fn json(what: &str) -> Result<Vec<Value>, String> {
    let out = command::run("pactl", &["-f", "json", "list", what])?;
    serde_json::from_str(&out).map_err(|e| format!("cannot parse pactl output: {e}"))
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn prop(v: &Value, key: &str) -> String {
    v.get("properties").map(|p| s(p, key)).unwrap_or_default()
}

/// Loudest channel in percent ("value_percent": "65%").
fn volume(v: &Value) -> u32 {
    v.get("volume")
        .and_then(Value::as_object)
        .map(|chans| {
            chans
                .values()
                .filter_map(|c| c.get("value_percent")?.as_str()?.trim_end_matches('%').parse().ok())
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

fn device(v: &Value) -> Device {
    let ports = v
        .get("ports")
        .and_then(Value::as_array)
        .map(|ps| {
            ps.iter()
                .map(|p| Port {
                    name: s(p, "name"),
                    description: s(p, "description"),
                    available: s(p, "availability") != "not available",
                })
                .collect()
        })
        .unwrap_or_default();
    Device {
        name: s(v, "name"),
        description: s(v, "description"),
        volume: volume(v),
        mute: v.get("mute").and_then(Value::as_bool).unwrap_or(false),
        ports,
        active_port: s(v, "active_port"),
    }
}

pub fn query() -> Result<Audio, String> {
    let sinks = json("sinks")?.iter().map(device).collect();
    let sources = json("sources")?
        .iter()
        .filter(|v| prop(v, "device.class") != "monitor" && !s(v, "name").ends_with(".monitor"))
        .map(device)
        .collect();
    let streams = json("sink-inputs")?
        .iter()
        .map(|v| Stream {
            index: v.get("index").and_then(Value::as_u64).unwrap_or(0) as u32,
            app: {
                let a = prop(v, "application.name");
                if a.is_empty() { prop(v, "node.name") } else { a }
            },
            media: prop(v, "media.name"),
            volume: volume(v),
            mute: v.get("mute").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect();
    let cards = json("cards")?
        .iter()
        .map(|v| {
            let mut profiles: Vec<Profile> = v
                .get("profiles")
                .and_then(Value::as_object)
                .map(|ps| {
                    ps.iter()
                        .map(|(name, p)| Profile {
                            name: name.clone(),
                            description: s(p, "description"),
                            available: p.get("available").and_then(Value::as_bool).unwrap_or(true),
                        })
                        .collect()
                })
                .unwrap_or_default();
            profiles.sort_by_key(|p| p.name != "off"); // "Off" first
            let desc = prop(v, "device.description");
            Card {
                name: s(v, "name"),
                description: if desc.is_empty() { s(v, "name") } else { desc },
                profiles,
                active: s(v, "active_profile"),
            }
        })
        .collect();
    Ok(Audio {
        sinks,
        sources,
        streams,
        cards,
        default_sink: command::output("pactl", &["get-default-sink"]).unwrap_or_default(),
        default_source: command::output("pactl", &["get-default-source"]).unwrap_or_default(),
    })
}

/// Fire-and-forget changes: pactl takes a few ms, run them off the GUI thread.
pub fn run(args: Vec<String>) {
    std::thread::spawn(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(e) = command::run("pactl", &args) {
            eprintln!("pactl {}: {e}", args.join(" "));
        }
    });
}

pub fn set_volume(kind: &str, target: &str, percent: u32) {
    run(vec![format!("set-{kind}-volume"), target.into(), format!("{percent}%")]);
}

pub fn set_mute(kind: &str, target: &str, mute: bool) {
    run(vec![format!("set-{kind}-mute"), target.into(), if mute { "1" } else { "0" }.into()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_device() {
        let v: Value = serde_json::from_str(
            r#"{"name":"alsa_output.x","description":"Headset","mute":false,
            "volume":{"front-left":{"value_percent":"65%"},"front-right":{"value_percent":"70%"}},
            "ports":[{"name":"analog-output","description":"Analog Output","availability":"availability unknown"},
                     {"name":"hdmi","description":"HDMI","availability":"not available"}],
            "active_port":"analog-output"}"#,
        )
        .unwrap();
        let d = device(&v);
        assert_eq!(d.volume, 70);
        assert_eq!(d.ports.len(), 2);
        assert!(d.ports[0].available && !d.ports[1].available);
    }
}
