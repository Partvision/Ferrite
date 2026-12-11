//! Microphone and speaker choices. The engine has no setting for which device sites use, so a small
//! script given to every page picks the chosen device by its Windows name when a site asks for sound.

use std::{fs, path::Path};

use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::Audio::{DEVICE_STATE_ACTIVE, EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender},
    System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ},
};

use crate::settings::Settings;

const FILE: &str = "Media.txt";

/// The chosen devices by name; empty means the Windows default.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Devices {
    pub microphone: String,
    pub speaker: String,
}

impl Devices {
    pub fn load(data: &Path) -> Self {
        let text = fs::read_to_string(data.join(FILE)).unwrap_or_default();
        let mut devices = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "microphone" => devices.microphone = value.trim().to_string(),
                "speaker" => devices.speaker = value.trim().to_string(),
                _ => {}
            }
        }
        devices
    }

    pub fn save(&self, data: &Path) -> std::io::Result<()> {
        // Device names never hold line breaks, but a stray one must not add another setting.
        let clean = |name: &str| name.replace(['\r', '\n'], " ");
        crate::saved::write_text(&data.join(FILE), format!("microphone={}\nspeaker={}\n", clean(&self.microphone), clean(&self.speaker)))
    }
}

fn list(flow: EDataFlow) -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return names };
        let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return names };
        for index in 0..collection.GetCount().unwrap_or(0) {
            let name = collection
                .Item(index)
                .and_then(|device| device.OpenPropertyStore(STGM_READ))
                .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
                .map(|value| value.to_string());
            if let Some(name) = name.ok().filter(|n| !n.is_empty()) {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

/// Microphones and other recording devices that are plugged in and turned on.
pub fn microphones() -> Vec<String> {
    list(eCapture)
}

/// Speakers and headphones that are plugged in and turned on.
pub fn speakers() -> Vec<String> {
    list(eRender)
}

/// The script every page gets, or `None` when everything is left at the defaults.
pub fn page_script(settings: &Settings, devices: &Devices) -> Option<String> {
    let defaults = devices.microphone.is_empty() && devices.speaker.is_empty() && settings.echo_cancel && settings.noise_suppress && settings.auto_gain;
    if defaults {
        return None;
    }
    let config = serde_json::json!({
        "mic": devices.microphone,
        "speaker": devices.speaker,
        "echo": settings.echo_cancel,
        "noise": settings.noise_suppress,
        "gain": settings.auto_gain,
    });
    Some(SCRIPT.replace("CONFIG", &config.to_string()))
}

// Device labels only show once a site has microphone access, so the first request uses the default.
const SCRIPT: &str = r#"(()=>{const C=CONFIG;const md=navigator.mediaDevices;if(!md||!md.getUserMedia)return;
const same=(a,b)=>a&&b&&(a===b||a.includes(b)||b.includes(a));
const pick=async(kind,name)=>{if(!name)return null;try{const d=(await md.enumerateDevices()).find(x=>x.kind===kind&&same(x.label,name));return d?d.deviceId:null}catch(e){return null}};
const real=md.getUserMedia.bind(md);
md.getUserMedia=async function(c){c=Object.assign({},c||{});if(c.audio){const a=c.audio===true?{}:Object.assign({},c.audio);
if(!('echoCancellation' in a))a.echoCancellation=C.echo;if(!('noiseSuppression' in a))a.noiseSuppression=C.noise;if(!('autoGainControl' in a))a.autoGainControl=C.gain;
if(!a.deviceId){const id=await pick('audioinput',C.mic);if(id)a.deviceId={ideal:id}}c.audio=a}return real(c)};
if(C.speaker&&HTMLMediaElement.prototype.setSinkId){document.addEventListener('play',async e=>{const el=e.target;if(!(el instanceof HTMLMediaElement))return;const id=await pick('audiooutput',C.speaker);if(id&&el.sinkId!==id){try{await el.setSinkId(id)}catch(_){}}},true)}})();"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_add_no_script_and_names_are_escaped() {
        assert!(page_script(&Settings::default(), &Devices::default()).is_none());
        let devices = Devices { microphone: "Mic \"Pro\" </script>".into(), speaker: String::new() };
        let script = page_script(&Settings::default(), &devices).unwrap();
        assert!(script.contains(r#""mic":"Mic \"Pro\" </script>""#));
        assert!(!script.contains("CONFIG"));
        let quiet = Settings { echo_cancel: false, ..Settings::default() };
        assert!(page_script(&quiet, &Devices::default()).unwrap().contains(r#""echo":false"#));
    }

    #[test]
    fn device_choices_survive_a_round_trip() {
        let folder = std::env::temp_dir().join(format!("ferrite-media-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let devices = Devices { microphone: "Microphone (USB Audio)".into(), speaker: "Speakers (Realtek)\nmicrophone=evil".into() };
        devices.save(&folder).unwrap();
        let loaded = Devices::load(&folder);
        assert_eq!(loaded.microphone, "Microphone (USB Audio)");
        assert_eq!(loaded.speaker, "Speakers (Realtek) microphone=evil");
        let _ = fs::remove_dir_all(&folder);
    }
}
