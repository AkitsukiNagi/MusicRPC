use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use mpris::{PlaybackStatus, PlayerFinder};
use serde::Deserialize;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

#[derive(Deserialize)]
struct SpotifyOEmbed {
    thumbnail_url: String,
}

fn get_spotify_art<'a>(cache: &'a mut HashMap<String, String>, url: String) -> Option<&'a String> {
    match cache.entry(url) {
        Entry::Occupied(entry) => Some(entry.into_mut()),
        Entry::Vacant(entry) => {
            let encoded_url = urlencoding::encode(entry.key());
            let api_url = format!("https://open.spotify.com/oembed?url={}", encoded_url);

            let resp = reqwest::blocking::get(api_url).ok()?;
            let json = resp.json::<SpotifyOEmbed>().ok()?;
            Some(entry.insert(json.thumbnail_url))
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    // You can set this in environment variables
    let app_id =
        std::env::var("DISCORD_APP_ID").unwrap_or_else(|_| "1487332292085940335".to_string());
    let mut client = DiscordIpcClient::new(app_id);
    let finder = PlayerFinder::new()?;
    let mut connected = false;
    let mut current_playing = String::new();
    let mut paused = false;
    let mut spotify_thumbnails: HashMap<String, String> = HashMap::new();
    let mut idle = 0;
    let mut last_status: PlaybackStatus = PlaybackStatus::Stopped;

    loop {
        if !connected {
            if client.connect().is_ok() {
                connected = true;
                println!("Connected to Discord!");
            } else {
                thread::sleep(Duration::from_secs(5));
                println!("Attempt reconnection after 5 seconds.");
                continue;
            }
        }

        if connected {
            let players = finder.find_all()?;
            let player = players
                .iter()
                .find(|p| {
                    let id = p.bus_name().to_lowercase();
                    id.contains("plasma-browser-integration")
                })
                .or_else(|| {
                    println!(
                        "Recommended to install Plasma Browser Integration for better experience."
                    );
                    players.first()
                });
            // let player = players.first();

            if let Some(player) = player {
                let metadata = player.get_metadata()?;
                let status = player
                    .get_playback_status()
                    .unwrap_or(mpris::PlaybackStatus::Stopped);

                let title = metadata.title().unwrap_or("Unknown Media");
                let artist = metadata
                    .artists()
                    .map(|a| a.join(", "))
                    .unwrap_or_else(|| "Unknown Artist".to_string());
                let url = metadata.url().unwrap_or("").to_string();

                let mut art_url = metadata.art_url().unwrap_or("").to_string();
                let mut cleaned_url = url.clone();
                if art_url.starts_with("file://") {
                    if url.clone().contains("youtube.com") {
                        let parsed_url = Url::parse(&url)?;
                        if let Some(video_id) = parsed_url
                            .query_pairs()
                            .find(|(key, _)| key == "v")
                            .map(|(_, value)| value)
                        {
                            art_url =
                                format!("https://img.youtube.com/vi/{}/mqdefault.jpg", &video_id);
                            cleaned_url = format!("https://youtube.com/watch?v={}", &video_id);
                        }
                    } else if url.clone().contains("spotify.com") {
                        art_url = match get_spotify_art(&mut spotify_thumbnails, url.clone()) {
                            Some(u) => u.to_string(),
                            None => String::new(),
                        };

                        let mut parsed_url = Url::parse(&url)?;
                        parsed_url.set_query(None);
                        parsed_url.set_fragment(None);
                        cleaned_url = parsed_url.to_string();
                    }
                }

                let mut assets = activity::Assets::new();

                if art_url.starts_with("http") {
                    assets = assets
                        .large_image(&art_url)
                        .large_text(&artist)
                        .large_url(&cleaned_url);
                }

                let details = format!("{}", title);
                match status {
                    PlaybackStatus::Playing => {
                        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
                        let position = player
                            .get_position()
                            .unwrap_or(Duration::from_secs(0))
                            .as_secs() as i64;
                        let length = metadata.length().map(|d| d.as_secs() as i64).unwrap_or(0);
                        let mut timestamps = activity::Timestamps::new();
                        if length > 0 {
                            let start_time = now - position;
                            let end_time = start_time + length;
                            timestamps = timestamps.start(start_time).end(end_time);
                        }

                        if let Err(e) = client.set_activity(
                            activity::Activity::new()
                                .activity_type(activity::ActivityType::Listening)
                                .details(&details)
                                .assets(assets)
                                .timestamps(timestamps),
                        ) {
                            eprintln!("Error updating activity (playing): {}", e);
                            connected = false;
                        }
                        if paused {
                            println!("Resumed: {}", title);
                            paused = false;
                        }
                    }
                    PlaybackStatus::Paused => {
                        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
                        let position = player
                            .get_position()
                            .unwrap_or(Duration::from_secs(0))
                            .as_secs() as i64;
                        let length = metadata.length().map(|d| d.as_secs() as i64).unwrap_or(0);
                        if position == length {
                            let _ = client.clear_activity();
                            thread::sleep(Duration::from_millis(100));
                            continue;
                        }

                        let mut timestamps = activity::Timestamps::new();
                        if length > 0 {
                            let start_time = now - position;
                            let end_time = start_time + length;
                            timestamps = timestamps.start(start_time).end(end_time);
                        }
                        let payload = activity::Activity::new()
                            .activity_type(activity::ActivityType::Listening)
                            .details(format!("{} (Paused)", details))
                            .timestamps(timestamps)
                            .assets(assets);

                        if idle >= 6_000 {
                            let _ = client.clear_activity();
                        } else {
                            if let Err(e) = client.set_activity(payload) {
                                eprintln!("Error updating activity (paused): {}", e);
                                connected = false;
                            }
                        }

                        if !paused {
                            println!("Paused: {}", title);
                            paused = true;
                        }
                    }
                    _ => {
                        let _ = client.clear_activity();
                        current_playing = String::new();
                        println!("Nothing is playing.");
                        paused = false;
                    }
                };

                if current_playing != title {
                    if !title.is_empty() {
                        println!("Now playing: {} at {}", title, player.bus_name());
                    }
                    current_playing = title.to_string();
                }

                if last_status != status {
                    last_status = status;
                } else if last_status == PlaybackStatus::Playing {
                    idle = 0;
                } else {
                    idle += 1;
                }
            } else {
                let _ = client.clear_activity();
            }
        }

        thread::sleep(Duration::from_millis(500));
    }
}
