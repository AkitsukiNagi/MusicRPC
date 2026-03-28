use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use mpris::{PlaybackStatus, PlayerFinder};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // You can replace this with your own application ID.
    let mut client = DiscordIpcClient::new("1487332292085940335");
    let finder = PlayerFinder::new()?;
    let mut connected = false;
    let mut current_playing = String::new();
    let mut paused = false;

    loop {
        if !connected && client.connect().is_ok() {
            connected = true;
            println!("Connected to Discord!");
        }

        if connected {
            let players = finder.find_all()?;
            let player = players
                .iter()
                .find(|p| {
                    let id = p.bus_name().to_lowercase();
                    id.contains("plasma-browser-integration")
                })
                .or_else(|| players.first());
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
                let url = metadata.url().unwrap_or("");

                let mut art_url = metadata.art_url().unwrap_or("").to_string();
                if art_url.starts_with("file://") && url.contains("youtube.com") {
                    if let Some(video_id) = url.split("v=").nth(1).and_then(|s| s.split('&').next())
                    {
                        art_url = format!("https://img.youtube.com/vi/{}/mqdefault.jpg", video_id);
                    }
                }

                let mut assets = activity::Assets::new();

                if art_url.starts_with("http") {
                    assets = assets.large_image(&art_url);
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
                                .state(&artist)
                                .assets(assets)
                                .timestamps(timestamps),
                        ) {
                            eprintln!("Error updating activity (playing): {}", e);
                        }
                        if paused {
                            println!("Resumed: {}", title);
                            paused = false;
                        }
                    }
                    PlaybackStatus::Paused => {
                        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
                        let timestamps = activity::Timestamps::new().start(now).end(now);

                        let payload = activity::Activity::new()
                            .activity_type(activity::ActivityType::Listening)
                            .details(format!("{} (Paused)", details))
                            .state(&artist)
                            .timestamps(timestamps)
                            .assets(assets);

                        if let Err(e) = client.set_activity(payload) {
                            eprintln!("Error updating activity (paused): {}", e);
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
            } else {
                let _ = client.clear_activity();
            }
        }

        thread::sleep(Duration::from_millis(100));
    }
}
