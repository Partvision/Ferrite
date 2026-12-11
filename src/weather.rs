//! The weather widget on the start page. Forecasts come from Open-Meteo, which needs no account;
//! only the chosen place's coordinates are sent, and only while the widget is on.

use std::{fs, path::Path, time::Duration};

use serde_json::Value;

const PLACE_FILE: &str = "Weather.txt";
const CACHE_FILE: &str = "WeatherNow.json";
pub const REFRESH_EVERY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn load_place(data: &Path) -> Option<Place> {
    let text = fs::read_to_string(data.join(PLACE_FILE)).ok()?;
    let mut parts = text.trim().splitn(3, '|');
    let (lat, lon, name) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.to_string());
    valid(lat, lon).then_some(Place { name, lat, lon })
}

pub fn save_place(data: &Path, place: Option<&Place>) -> std::io::Result<()> {
    let _ = fs::remove_file(data.join(CACHE_FILE));
    match place {
        Some(p) => crate::saved::write_text(&data.join(PLACE_FILE), format!("{}|{}|{}", p.lat, p.lon, p.name.replace(['\r', '\n', '|'], " "))),
        None => fs::remove_file(data.join(PLACE_FILE)).or(Ok(())),
    }
}

fn valid(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn get_json(url: &str, scratch: &Path) -> Result<Value, String> {
    fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let file = scratch.join(format!("weather-{}.json", std::process::id()));
    crate::passwords::fetch(url, &file)?;
    let text = fs::read_to_string(&file).map_err(|e| e.to_string());
    let _ = fs::remove_file(&file);
    serde_json::from_str(&text?).map_err(|_| "the weather service sent something unexpected".to_string())
}

/// Looks a town or city up by name.
pub fn find(city: &str, scratch: &Path) -> Result<Place, String> {
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&name={}", encode(city.trim()));
    parse_place(&get_json(&url, scratch)?).ok_or_else(|| format!("no place called {} was found", city.trim()))
}

fn parse_place(found: &Value) -> Option<Place> {
    let first = found.get("results")?.get(0)?;
    let (lat, lon) = (first.get("latitude")?.as_f64()?, first.get("longitude")?.as_f64()?);
    let mut name = first.get("name")?.as_str()?.to_string();
    if let Some(region) = first.get("admin1").and_then(Value::as_str).filter(|r| *r != name) {
        name = format!("{name}, {region}");
    }
    valid(lat, lon).then_some(Place { name, lat, lon })
}

/// Fetches the current weather and keeps it for the start page.
pub fn refresh(data: &Path, place: &Place, fahrenheit: bool) -> Result<(), String> {
    let units = if fahrenheit { "&temperature_unit=fahrenheit&wind_speed_unit=mph" } else { "" };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto{units}",
        place.lat, place.lon
    );
    let mut forecast = get_json(&url, &data.join("ImportTemp"))?;
    forecast["ferrite_unit"] = Value::from(if fahrenheit { "f" } else { "c" });
    crate::saved::write_text(&data.join(CACHE_FILE), forecast.to_string()).map_err(|e| e.to_string())
}

/// Whether the saved weather is missing, old, or in the other unit.
pub fn stale(data: &Path, fahrenheit: bool) -> bool {
    let path = data.join(CACHE_FILE);
    let old = fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|age| age > REFRESH_EVERY);
    let unit = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["ferrite_unit"].as_str().map(|u| u == "f"));
    old || unit != Some(fahrenheit)
}

fn describe(code: i64) -> (&'static str, &'static str) {
    match code {
        0 => ("\u{2600}\u{fe0f}", "Clear"),
        1 | 2 => ("\u{1f324}\u{fe0f}", "Partly cloudy"),
        3 => ("\u{2601}\u{fe0f}", "Cloudy"),
        45 | 48 => ("\u{1f32b}\u{fe0f}", "Fog"),
        51..=57 => ("\u{1f326}\u{fe0f}", "Drizzle"),
        61..=67 | 80..=82 => ("\u{1f327}\u{fe0f}", "Rain"),
        71..=77 | 85 | 86 => ("\u{1f328}\u{fe0f}", "Snow"),
        95..=99 => ("\u{26c8}\u{fe0f}", "Thunderstorm"),
        _ => ("\u{1f321}\u{fe0f}", "Weather"),
    }
}

/// The widget's HTML, from the saved forecast; asks for a place when none is chosen yet.
pub fn widget(data: &Path) -> String {
    let Some(place) = load_place(data) else {
        return "<div class=\"weather\"><div class=\"wmeta\">Choose your city with Customize, at the bottom right.</div></div>".into();
    };
    let saved = fs::read_to_string(data.join(CACHE_FILE)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    match saved.as_ref().and_then(|v| render(v, &place.name)) {
        Some(html) => html,
        None => format!("<div class=\"weather\"><div class=\"wmeta\">Getting the weather for {}...</div></div>", crate::escape(&place.name)),
    }
}

fn render(forecast: &Value, place: &str) -> Option<String> {
    let now = forecast.get("current")?;
    let temperature = now.get("temperature_2m")?.as_f64()?;
    let (icon, text) = describe(now.get("weather_code").and_then(Value::as_i64).unwrap_or(-1));
    let day = |key: &str| forecast.get("daily")?.get(key)?.get(0)?.as_f64();
    let range = match (day("temperature_2m_max"), day("temperature_2m_min")) {
        (Some(high), Some(low)) => format!(" &middot; H {high:.0}&deg; L {low:.0}&deg;"),
        _ => String::new(),
    };
    Some(format!(
        "<div class=\"weather\" role=\"group\" aria-label=\"Weather\"><span class=\"wicon\" aria-hidden=\"true\">{icon}</span><span class=\"wtemp\">{temperature:.0}&deg;</span><div class=\"wmeta\">{text}{range}<br>{}</div></div>",
        crate::escape(place)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_forecasts_are_read_safely() {
        let found: Value = serde_json::from_str(r#"{"results":[{"name":"Paris","latitude":48.85,"longitude":2.35,"admin1":"Île-de-France"}]}"#).unwrap();
        assert_eq!(parse_place(&found), Some(Place { name: "Paris, Île-de-France".into(), lat: 48.85, lon: 2.35 }));
        assert_eq!(parse_place(&serde_json::from_str(r#"{"generationtime_ms":1}"#).unwrap()), None);
        let forecast: Value = serde_json::from_str(r#"{"current":{"temperature_2m":21.6,"weather_code":3},"daily":{"temperature_2m_max":[24.2],"temperature_2m_min":[12.9]}}"#).unwrap();
        let html = render(&forecast, "<b>Town</b>").unwrap();
        assert!(html.contains("22&deg;") && html.contains("Cloudy") && html.contains("H 24&deg; L 13&deg;"));
        assert!(html.contains("&lt;b&gt;Town") && !html.contains("<b>"));
        assert_eq!(encode("São Paulo"), "S%C3%A3o%20Paulo");
    }

    #[test]
    #[ignore = "needs the network: cargo test -- --ignored"]
    fn the_live_service_answers() {
        let folder = std::env::temp_dir().join(format!("ferrite-weather-live-{}", std::process::id()));
        let place = find("London", &folder).unwrap();
        assert!(place.name.starts_with("London"));
        refresh(&folder, &place, true).unwrap();
        assert!(!stale(&folder, true) && stale(&folder, false));
        save_place(&folder, Some(&place)).unwrap();
        assert!(widget(&folder).contains("Getting the weather"), "a new place drops the old forecast");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_place_survives_a_round_trip() {
        let folder = std::env::temp_dir().join(format!("ferrite-weather-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let place = Place { name: "Austin, Texas".into(), lat: 30.27, lon: -97.74 };
        save_place(&folder, Some(&place)).unwrap();
        assert_eq!(load_place(&folder), Some(place));
        save_place(&folder, None).unwrap();
        assert_eq!(load_place(&folder), None);
        let _ = fs::remove_dir_all(&folder);
    }
}
