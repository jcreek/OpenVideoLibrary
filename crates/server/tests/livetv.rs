//! Live TV: tuners from local M3U and XMLTV fixtures, viewer access, the guide
//! window and live playback sessions.
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use ovl_server::{App, Config};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tempfile::TempDir;
use tower::ServiceExt;

fn config(root: &Path) -> Config {
    Config {
        data: root.join("data"),
        listen: "127.0.0.1:0".into(),
        web: root.join("web"),
        secure_cookies: false,
        max_streams: 1,
        transcode_bytes: 64 << 20,
        min_free_bytes: 1 << 20,
        scan_interval: Duration::from_secs(3600),
        stream_idle: Duration::from_secs(5),
        watch: None,
        recordings: None,
        max_recordings: 2,
        recording_keep: None,
    }
}

async fn request(
    router: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("X-OVL-Request", "1")
        .header("Content-Type", "application/json");
    if let Some(token) = token {
        req = req.header("Authorization", format!("Bearer {token}"));
    }
    let response = router
        .clone()
        .oneshot(
            req.body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({"text":String::from_utf8_lossy(&bytes)})),
    )
}

async fn login(router: &Router, name: &str) -> String {
    let (status, v) = request(
        router,
        "POST",
        "/api/v1/login",
        None,
        Some(json!({"Name":name,"Password":"test-password-123"})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    v["token"].as_str().unwrap().to_owned()
}

/// An app with an administrator and a viewer, and their tokens.
async fn setup(root: &TempDir) -> (Arc<App>, Router, String, String, i64) {
    setup_with(config(root.path())).await
}

async fn setup_with(config: Config) -> (Arc<App>, Router, String, String, i64) {
    let app = App::open(config).unwrap();
    let router = app.router();
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/setup",
        None,
        Some(json!({"Name":"admin","Password":"test-password-123"})),
    )
    .await;
    assert_eq!(status, 201);
    let admin = login(&router, "admin").await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = login(&router, "viewer").await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    (app, router, admin, viewer, viewer_id)
}

fn xmltv_time(t: i64) -> String {
    let at = std::time::UNIX_EPOCH + Duration::from_secs(t as u64);
    let text = humantime::format_rfc3339_seconds(at).to_string();
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    format!("{digits} +0000")
}

/// Writes a playlist with two http channels and one local file entry that
/// must be dropped, and a guide with a programme on air now.
fn fixtures(dir: &Path, stream: &str) -> (String, String) {
    std::fs::create_dir_all(dir).unwrap();
    let playlist = dir.join("tv.m3u");
    std::fs::write(
        &playlist,
        format!(
            "#EXTM3U\n\
             #EXTINF:-1 tvg-id=\"news.example\" tvg-chno=\"101\" group-title=\"News\",News One\n{stream}\n\
             #EXTINF:-1 tvg-id=\"film.example\",Film Two\nhttps://example.invalid/film.ts\n\
             #EXTINF:-1,Local File\nfile:///etc/passwd\n"
        ),
    )
    .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let guide = dir.join("guide.xml");
    std::fs::write(
        &guide,
        format!(
            "<?xml version=\"1.0\"?><tv>\
             <channel id=\"news.example\"><display-name>News</display-name></channel>\
             <programme start=\"{}\" stop=\"{}\" channel=\"news.example\"><title>Morning &amp; News</title><desc>Headlines</desc></programme>\
             <programme start=\"{}\" stop=\"{}\" channel=\"news.example\"><title>Later</title></programme>\
             <programme start=\"{}\" stop=\"{}\" channel=\"news.example\"><title>Long ago</title></programme>\
             </tv>",
            xmltv_time(now - 600),
            xmltv_time(now + 600),
            xmltv_time(now + 600),
            xmltv_time(now + 4000),
            xmltv_time(now - 90_000),
            xmltv_time(now - 86_400),
        ),
    )
    .unwrap();
    (
        playlist.to_string_lossy().into_owned(),
        guide.to_string_lossy().into_owned(),
    )
}

#[tokio::test]
async fn tuners_channels_guide_and_access_follow_the_rules() {
    let root = TempDir::new().unwrap();
    let (app, router, admin, viewer, viewer_id) = setup(&root).await;
    let (playlist, guide) = fixtures(&root.path().join("tv"), "http://127.0.0.1:9/news.ts");

    // Only administrators manage tuners, and sources are validated.
    let body = json!({"Name":"Antenna","Playlist":playlist,"Guide":guide});
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&viewer),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, 403);
    for bad in [
        json!({"Name":"","Playlist":playlist}),
        json!({"Name":"x","Playlist":"relative/tv.m3u"}),
        json!({"Name":"x","Playlist":"ftp://example.invalid/tv.m3u"}),
        json!({"Name":"x","Playlist":playlist,"Guide":"file:///etc/passwd"}),
        json!({"Name":"x","Playlist":playlist,"Extra":1}),
    ] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/livetv/tuners",
            Some(&admin),
            Some(bad.clone()),
        )
        .await;
        assert_eq!(status, 400, "{bad}: {v}");
    }
    // A source inside the data directory is refused at load.
    let inside = app.config.data.join("tv.m3u");
    std::fs::write(&inside, "#EXTM3U\n").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Inside","Playlist":inside})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(v["channels"], 0);
    let (_, tuners) = request(&router, "GET", "/api/v1/livetv/tuners", Some(&admin), None).await;
    assert!(
        tuners[0]["error"].as_str().unwrap().contains("playlist"),
        "{tuners}"
    );
    let inside_id = tuners[0]["id"].as_i64().unwrap();
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/tuners/{inside_id}"),
            Some(&admin),
            None
        )
        .await
        .0,
        200
    );

    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(body),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    // The file:// entry is dropped; the expired programme is not stored.
    assert_eq!(
        (v["channels"].as_i64(), v["programmes"].as_i64()),
        (Some(2), Some(2)),
        "{v}"
    );
    let tuner = v["id"].as_i64().unwrap();

    // A viewer needs a grant; administrators always have it.
    let (status, _) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 403);
    let (status, channels) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(channels.as_array().unwrap().len(), 2, "{channels}");
    let news = &channels[0];
    assert_eq!(
        (
            &news["name"],
            &news["number"],
            &news["group"],
            &news["now"]["title"]
        ),
        (
            &json!("News One"),
            &json!("101"),
            &json!("News"),
            &json!("Morning & News")
        )
    );
    assert_eq!(channels[1]["now"], Value::Null);
    assert!(
        !channels.to_string().contains("127.0.0.1"),
        "stream addresses are not listed"
    );
    let channel = news["id"].as_i64().unwrap();

    let grant = async |allowed: bool| {
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{viewer_id}/livetv"),
            Some(&admin),
            Some(json!({"Allowed":allowed})),
        )
        .await
        .0
    };
    assert_eq!(grant(true).await, 200);
    let (status, _) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (_, users) = request(&router, "GET", "/api/v1/users", Some(&admin), None).await;
    let entry = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == viewer_id)
        .unwrap();
    assert_eq!(entry["live_tv"], true);

    // The guide is windowed and bounded.
    let (status, programmes) = request(
        &router,
        "GET",
        &format!("/api/v1/livetv/guide?channel={channel}"),
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(programmes.as_array().unwrap().len(), 2, "{programmes}");
    assert_eq!(programmes[0]["description"], "Headlines");
    for query in ["start=10&end=5", "start=0&end=999999999"] {
        let (status, _) = request(
            &router,
            "GET",
            &format!("/api/v1/livetv/guide?channel={channel}&{query}"),
            Some(&viewer),
            None,
        )
        .await;
        assert_eq!(status, 400, "{query}");
    }
    let (status, _) = request(
        &router,
        "GET",
        "/api/v1/livetv/guide?channel=99999",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 404);

    // A viewer who hides unrated titles is denied live TV: channels carry no
    // ratings.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":null,"BlockUnrated":true})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = request(
        &router,
        "POST",
        &format!("/api/v1/livetv/channels/{channel}/playback"),
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 404);
    request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":null,"BlockUnrated":false})),
    )
    .await;

    // Refreshing keeps channel IDs whose address is unchanged, and a source
    // that disappears keeps the last good copy.
    let (status, v) = request(
        &router,
        "POST",
        &format!("/api/v1/livetv/tuners/{tuner}/refresh"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        (status, v["error"].clone()),
        (StatusCode::OK, Value::Null),
        "{v}"
    );
    let (_, again) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(again[0]["id"], channel);
    let film = again[1]["id"].clone();
    let refresh = async || {
        request(
            &router,
            "POST",
            &format!("/api/v1/livetv/tuners/{tuner}/refresh"),
            Some(&admin),
            None,
        )
        .await
        .1
    };
    let ids = async || -> Vec<(Value, Value)> {
        let (_, list) = request(
            &router,
            "GET",
            "/api/v1/livetv/channels",
            Some(&admin),
            None,
        )
        .await;
        list.as_array()
            .unwrap()
            .iter()
            .map(|c| (c["name"].clone(), c["id"].clone()))
            .collect()
    };
    // A reordered playlist with rotated stream tokens and a new channel keeps
    // the existing channels' IDs.
    std::fs::write(
        &playlist,
        "#EXTM3U\n#EXTINF:-1,Added Three\nhttps://example.invalid/three.ts\n\
         #EXTINF:-1 tvg-id=\"film.example\",Film Two\nhttps://example.invalid/film.ts?token=2\n\
         #EXTINF:-1 tvg-id=\"news.example\" tvg-chno=\"101\",News One\nhttp://127.0.0.1:9/news.ts?token=2\n",
    )
    .unwrap();
    assert_eq!(refresh().await["error"], Value::Null);
    let reordered = ids().await;
    assert_eq!(reordered[1], (json!("Film Two"), film.clone()));
    assert_eq!(reordered[2], (json!("News One"), json!(channel)));
    assert_eq!(reordered.len(), 3);
    // A source answering with something else keeps the last good copy.
    std::fs::write(&playlist, "<html>Your subscription has expired</html>").unwrap();
    std::fs::write(&guide, "<html>Sign in</html>").unwrap();
    let v = refresh().await;
    let error = v["error"].as_str().unwrap();
    assert!(
        error.contains("no channels found") && error.contains("guide"),
        "{v}"
    );
    assert_eq!(
        (v["channels"].as_i64(), v["programmes"].as_i64()),
        (Some(3), Some(2)),
        "{v}"
    );
    std::fs::write(
        &guide,
        "<tv><programme channel=\"news.example\" start=\"20261219180000 +0000\"><title>Cut",
    )
    .unwrap();
    let v = refresh().await;
    assert!(
        v["error"].as_str().unwrap().contains("not valid XML"),
        "{v}"
    );
    assert_eq!(v["programmes"], 2);
    // A new tuner whose guide has a stray `&` keeps the programmes before it.
    let partial = root.path().join("partial.xml");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let at = |offset: u64| {
        humantime::format_rfc3339_seconds(std::time::UNIX_EPOCH + Duration::from_secs(now + offset))
            .to_string()
            .replace(['-', ':', 'T'], "")
            .replace('Z', " +0000")
    };
    std::fs::write(
        &partial,
        format!(
            "<tv><programme channel=\"news.example\" start=\"{}\" stop=\"{}\"><title>Kept</title></programme>\
             <programme channel=\"news.example\" start=\"{}\"><title>Fish & Chips</title></programme></tv>",
            at(0),
            at(3600),
            at(3600)
        ),
    )
    .unwrap();
    let second_playlist = root.path().join("second.m3u");
    std::fs::write(
        &second_playlist,
        "#EXTM3U\n#EXTINF:-1 tvg-id=\"news.example\",Second News\nhttp://127.0.0.1:9/second.ts\n",
    )
    .unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Second","Playlist":second_playlist,"Guide":partial})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(v["programmes"], 1, "{v}");
    let (_, tuners) = request(&router, "GET", "/api/v1/livetv/tuners", Some(&admin), None).await;
    let second = tuners
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == v["id"])
        .unwrap();
    assert!(
        second["error"]
            .as_str()
            .unwrap()
            .contains("kept 1 programmes before it"),
        "{second}"
    );
    let second_id = v["id"].as_i64().unwrap();
    let refresh_second = async || {
        request(
            &router,
            "POST",
            &format!("/api/v1/livetv/tuners/{second_id}/refresh"),
            Some(&admin),
            None,
        )
        .await
        .1
    };
    // With current programmes, the same broken guide keeps the last copy.
    let v = refresh_second().await;
    assert!(
        v["error"].as_str().unwrap().contains("kept the last copy"),
        "{v}"
    );
    assert_eq!(v["programmes"], 1);
    // Once that copy has expired, the partial guide is taken again rather
    // than the guide emptying for good.
    app.db
        .call(move |c| {
            Ok(c.execute(
                "UPDATE ovl_programmes SET start=1000,stop=2000 WHERE tuner_id=?",
                [second_id],
            )?)
        })
        .await
        .unwrap();
    let v = refresh_second().await;
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("kept 1 programmes before it"),
        "{v}"
    );
    assert_eq!(v["programmes"], 1);
    let (status, _) = request(
        &router,
        "DELETE",
        &format!("/api/v1/livetv/tuners/{second_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    // A guide window that would overflow is refused.
    for query in [
        format!("start={}", i64::MAX),
        format!("start={}&end={}", i64::MIN, i64::MAX),
    ] {
        let (status, _) = request(
            &router,
            "GET",
            &format!("/api/v1/livetv/guide?channel={channel}&{query}"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, 400, "{query}");
    }
    std::fs::remove_file(&playlist).unwrap();
    let (status, v) = request(
        &router,
        "POST",
        &format!("/api/v1/livetv/tuners/{tuner}/refresh"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert!(v["error"].as_str().unwrap().starts_with("playlist"), "{v}");
    assert_eq!(v["channels"], 3);

    // Bad playback requests.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/livetv/channels/99999/playback",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = request(
        &router,
        "POST",
        &format!("/api/v1/livetv/channels/{channel}/playback"),
        Some(&viewer),
        Some(json!({"Mode":"direct"})),
    )
    .await;
    assert_eq!(status, 400);

    // Removing access removes it everywhere.
    assert_eq!(grant(false).await, 200);
    let (status, _) = request(
        &router,
        "GET",
        &format!("/api/v1/livetv/guide?channel={channel}"),
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 403);
    let admin_id = request(&router, "GET", "/api/v1/me", Some(&admin), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{admin_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":false})),
    )
    .await;
    assert_eq!(status, 400);

    // Deleting the tuner removes its channels and guide.
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/tuners/{tuner}"),
            Some(&admin),
            None
        )
        .await
        .0,
        200
    );
    let (_, channels) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(channels, json!([]));
    let programmes: i64 = app
        .db
        .call(|c| Ok(c.query_row("SELECT count(*) FROM ovl_programmes", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(programmes, 0);
    app.shutdown().await;
}

/// Serves `body` to every HTTP request on a local port, like an IPTV source.
/// `/evil.m3u8` is an HLS playlist whose only segment is `evil`.
async fn serve(body: Vec<u8>, evil: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let body = Arc::new(body);
    let evil = Arc::new(format!(
        "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n{evil}\n#EXT-X-ENDLIST\n"
    ));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let body = body.clone();
            let evil_playlist = evil.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let read = socket.read(&mut buf).await.unwrap_or(0);
                let evil = String::from_utf8_lossy(&buf[..read]).starts_with("GET /evil.m3u8");
                let (kind, body): (&str, &[u8]) = if evil {
                    ("application/vnd.apple.mpegurl", evil_playlist.as_bytes())
                } else {
                    ("video/mp2t", &body)
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });
    format!("http://{address}/news.ts")
}

#[tokio::test]
#[ignore = "requires FFmpeg; run with --ignored"]
async fn a_live_channel_plays_and_access_removal_ends_the_session() {
    let root = TempDir::new().unwrap();
    let source = root.path().join("source.ts");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "48",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-c:a",
            "aac",
            "-f",
            "mpegts",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let url = serve(std::fs::read(&source).unwrap(), "file:///etc/hosts".into()).await;
    let (app, router, admin, viewer, viewer_id) = setup(&root).await;
    let (playlist, guide) = fixtures(&root.path().join("tv"), &url);
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Local","Playlist":playlist,"Guide":guide})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let (_, channels) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    let channel = channels[0]["id"].as_i64().unwrap();
    request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":true})),
    )
    .await;
    for mode in ["remux", "transcode"] {
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/livetv/channels/{channel}/playback"),
            Some(&viewer),
            Some(json!({"Mode":mode})),
        )
        .await;
        assert_eq!(status, 201, "{session}");
        let id = session["id"].as_str().unwrap().to_owned();
        // One stream slot: a second session is refused.
        let (status, _) = request(
            &router,
            "POST",
            &format!("/api/v1/livetv/channels/{channel}/playback"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, 429);
        let get = async |name: &str, token: &str| {
            let response = router
                .clone()
                .oneshot(
                    Request::get(format!("/api/v1/playback/{id}/{name}"))
                        .header("Authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            (
                status,
                response.into_body().collect().await.unwrap().to_bytes(),
            )
        };
        let (status, master) = get("index.m3u8", &viewer).await;
        assert_eq!(status, 200, "{mode}: {master:?}");
        let (status, variant) = get("v0.m3u8", &viewer).await;
        assert_eq!(status, 200, "{mode}");
        let variant = String::from_utf8(variant.to_vec()).unwrap();
        let first = variant
            .lines()
            .find(|l| l.ends_with(".ts"))
            .unwrap()
            .to_owned();
        let (status, bytes) = get(&first, &viewer).await;
        assert_eq!(status, 200);
        assert_eq!(bytes[0], 0x47, "{mode}: an MPEG-TS segment");
        // Someone else cannot use the session.
        assert_eq!(get("v0.m3u8", &admin).await.0, 404);
        // Administrators see the live session and its history entry.
        let (_, activity) =
            request(&router, "GET", "/api/v1/admin/activity", Some(&admin), None).await;
        let listed = activity["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == json!(id))
            .cloned()
            .unwrap_or_else(|| panic!("{mode}: {activity}"));
        assert_eq!(
            (&listed["live"], &listed["mode"], &listed["title"]),
            (&json!(true), &json!(mode), &json!("News One"))
        );
        assert_eq!(activity["history"][0]["title"], "News One");
        // 48 s at 4 s a segment is twelve segments; the rolling window keeps
        // six listed and deletes older files, so the workspace stays bounded.
        let dir = app.config.data.join("transcodes").join(&id);
        let mut most = 0;
        tokio::time::timeout(Duration::from_secs(90), async {
            loop {
                let (status, _) = get("v0.m3u8", &viewer).await;
                assert_eq!(status, 200, "{mode}");
                let segments = std::fs::read_dir(&dir)
                    .map(|d| {
                        d.flatten()
                            .filter(|e| e.file_name().to_string_lossy().ends_with(".ts"))
                            .count()
                    })
                    .unwrap_or(0);
                most = most.max(segments);
                let finished = app.streams.lock().await[&id]
                    .finished
                    .load(std::sync::atomic::Ordering::Acquire);
                if finished {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("the source ends");
        let (_, variant) = get("v0.m3u8", &viewer).await;
        let listed = String::from_utf8_lossy(&variant)
            .lines()
            .filter(|l| l.ends_with(".ts"))
            .count();
        assert!(listed <= 6, "{mode}: {listed} listed");
        assert!(
            String::from_utf8_lossy(&variant).contains("v0-11.ts"),
            "{mode}: the window rolled"
        );
        assert!(most <= 8, "{mode}: {most} segment files at once");
        if mode == "remux" {
            // Removing access ends the session on its next request.
            request(
                &router,
                "PUT",
                &format!("/api/v1/users/{viewer_id}/livetv"),
                Some(&admin),
                Some(json!({"Allowed":false})),
            )
            .await;
            assert_eq!(get("v0.m3u8", &viewer).await.0, 404);
            assert!(app.streams.lock().await[&id].cancel.is_cancelled());
            request(
                &router,
                "PUT",
                &format!("/api/v1/users/{viewer_id}/livetv"),
                Some(&admin),
                Some(json!({"Allowed":true})),
            )
            .await;
        }
        let (status, _) = request(
            &router,
            "DELETE",
            &format!("/api/v1/playback/{id}"),
            Some(&viewer),
            None,
        )
        .await;
        assert!(status == 200 || status == 404, "{status}");
        tokio::time::timeout(Duration::from_secs(20), async {
            while !app.streams.lock().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the session ends and frees its slot");
        assert!(!app.config.data.join("transcodes").join(&id).exists());
    }
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg; run with --ignored"]
async fn a_live_hls_source_cannot_open_local_files() {
    let root = TempDir::new().unwrap();
    // A real MPEG-TS file, so only the protocol allow-list stops it.
    let local = root.path().join("local.ts");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25",
            "-t",
            "8",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-f",
            "mpegts",
        ])
        .arg(&local)
        .status()
        .unwrap();
    assert!(status.success());
    let base = serve(Vec::new(), format!("file://{}", local.display()))
        .await
        .replace("/news.ts", "");
    let (app, router, admin, _, _) = setup(&root).await;
    let (playlist, guide) = fixtures(&root.path().join("tv"), &format!("{base}/evil.m3u8"));
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Evil","Playlist":playlist,"Guide":guide})),
    )
    .await;
    assert_eq!(status, 201);
    let (_, channels) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    let channel = channels[0]["id"].as_i64().unwrap();
    let (status, session) = request(
        &router,
        "POST",
        &format!("/api/v1/livetv/channels/{channel}/playback"),
        Some(&admin),
        Some(json!({"Mode":"remux"})),
    )
    .await;
    assert_eq!(status, 201, "{session}");
    let id = session["id"].as_str().unwrap().to_owned();
    // FFmpeg refuses the file: segment, so nothing is ever published.
    let (status, v) = request(
        &router,
        "GET",
        &format!("/api/v1/playback/{id}/index.m3u8"),
        Some(&admin),
        None,
    )
    .await;
    assert_ne!(status, 200, "{v}");
    let dir = app.config.data.join("transcodes").join(&id);
    let published: Vec<_> = std::fs::read_dir(&dir)
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(
        published
            .iter()
            .all(|n| !n.to_string_lossy().ends_with(".ts")),
        "{published:?}"
    );
    app.shutdown().await;
}

#[tokio::test]
async fn a_shorter_refresh_interval_refreshes_stale_tuners_at_once() {
    let root = TempDir::new().unwrap();
    let (app, router, admin, _, _) = setup(&root).await;
    let (playlist, guide) = fixtures(&root.path().join("tv"), "http://127.0.0.1:9/news.ts");
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Antenna","Playlist":playlist,"Guide":guide})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    // Loaded three hours ago: fresh under the 12-hour default.
    let old = ovl_server::auth::now() - 3 * 3600;
    app.db
        .call(move |c| {
            c.execute("UPDATE ovl_tuners SET refreshed=?", [old])?;
            Ok(())
        })
        .await
        .unwrap();
    let refreshed = |app: Arc<App>| async move {
        app.db
            .call(|c| {
                Ok(c.query_row("SELECT refreshed FROM ovl_tuners", [], |r| {
                    r.get::<_, i64>(0)
                })?)
            })
            .await
            .unwrap()
    };
    // The startup check passes it over.
    tokio::time::pause();
    app.background();
    tokio::time::sleep(Duration::from_secs(31)).await;
    tokio::time::resume();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(refreshed(app.clone()).await, old);
    // An hourly interval makes it stale, and the change wakes the check
    // rather than waiting for the next hourly one.
    let (status, v) = request(
        &router,
        "PUT",
        "/api/v1/admin/schedules/live-tv-refresh",
        Some(&admin),
        Some(json!({"interval_seconds":3600})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    tokio::time::timeout(Duration::from_secs(5), async {
        while refreshed(app.clone()).await == old {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the shorter interval did not refresh the stale tuner");
    app.shutdown().await;
}

/// Serves fixed bodies by path and counts requests per path.
async fn logo_server(
    routes: Vec<(&'static str, u16, Vec<u8>)>,
) -> (
    String,
    Arc<std::sync::Mutex<std::collections::HashMap<String, usize>>>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let hits = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let routes = Arc::new(routes);
    let counted = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let routes = routes.clone();
            let hits = counted.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let read = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                *hits.lock().unwrap().entry(path.clone()).or_insert(0) += 1;
                // Which agent asked, for checking the server names itself.
                let agent = request
                    .lines()
                    .find_map(|l| {
                        l.strip_prefix("user-agent: ")
                            .or_else(|| l.strip_prefix("User-Agent: "))
                    })
                    .unwrap_or("")
                    .to_owned();
                *hits
                    .lock()
                    .unwrap()
                    .entry(format!("agent:{agent}"))
                    .or_insert(0) += 1;
                let (status, body) = routes
                    .iter()
                    .find(|(p, _, _)| *p == path)
                    .map(|(_, s, b)| (*s, b.clone()))
                    .unwrap_or((404, Vec::new()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    (format!("http://{address}"), hits)
}

#[tokio::test]
async fn channel_logos_are_fetched_checked_and_cached_by_the_server() {
    let root = TempDir::new().unwrap();
    let (app, router, admin, viewer, viewer_id) = setup(&root).await;
    let png = b"\x89PNG\r\n\x1a\nrest-of-image".to_vec();
    let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut exact = b"\x89PNG\r\n\x1a\n".to_vec();
    exact.resize(ovl_server::logos::MAX_LOGO_BYTES, 0);
    big.resize(ovl_server::logos::MAX_LOGO_BYTES + 1, 0);
    let (base, hits) = logo_server(vec![
        ("/logo.png", 200, png.clone()),
        (
            "/logo.svg",
            200,
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>".to_vec(),
        ),
        ("/big.png", 200, big),
        ("/exact.png", 200, exact.clone()),
        ("/gone.png", 500, png.clone()),
    ])
    .await;
    let secret = root.path().join("secret.png");
    std::fs::write(&secret, &png).unwrap();
    let dir = root.path().join("tv");
    std::fs::create_dir_all(&dir).unwrap();
    let entry = |name: &str, logo: &str| {
        format!(
            "#EXTINF:-1 tvg-id=\"{name}\" tvg-logo=\"{logo}\",{name}\nhttp://127.0.0.1:9/{name}.ts\n"
        )
    };
    let playlist = dir.join("tv.m3u");
    std::fs::write(
        &playlist,
        format!(
            "#EXTM3U\n{}{}{}{}{}{}{}",
            entry("Png", &format!("{base}/logo.png")),
            entry("Svg", &format!("{base}/logo.svg")),
            entry("Big", &format!("{base}/big.png")),
            entry("Exact", &format!("{base}/exact.png")),
            entry("Gone", &format!("{base}/gone.png")),
            entry("Bare", ""),
            entry("Local", &secret.to_string_lossy()),
        ),
    )
    .unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Logos","Playlist":playlist.to_string_lossy()})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let (_, channels) = request(
        &router,
        "GET",
        "/api/v1/livetv/channels",
        Some(&admin),
        None,
    )
    .await;
    let id = |name: &str| {
        channels
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let url = |name: &str| format!("/api/v1/livetv/channels/{}/logo", id(name));
    let fetch = |token: Option<String>, path: String| {
        let router = router.clone();
        async move {
            let mut builder = Request::builder().uri(path);
            if let Some(token) = token {
                builder = builder.header("Authorization", format!("Bearer {token}"));
            }
            let response = router
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status().as_u16();
            let kind = response
                .headers()
                .get("content-type")
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default();
            let body = response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec();
            (status, kind, body)
        }
    };
    // Only accounts that may watch Live TV.
    assert_eq!(fetch(None, url("Png")).await.0, 401);
    assert_eq!(fetch(Some(viewer.clone()), url("Png")).await.0, 403);
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":true})),
    )
    .await;
    assert_eq!(status, 200);
    // A real image is served with its own type, then from the cache.
    for _ in 0..3 {
        let (status, kind, body) = fetch(Some(viewer.clone()), url("Png")).await;
        assert_eq!(
            (status, kind.as_str(), body),
            (200, "image/png", png.clone())
        );
    }
    assert_eq!(hits.lock().unwrap()["/logo.png"], 1);
    let agent = format!("agent:{}", ovl_server::logos::USER_AGENT);
    assert!(
        hits.lock().unwrap().contains_key(&agent),
        "{:?}",
        hits.lock().unwrap().keys().collect::<Vec<_>>()
    );
    // The largest allowed size is accepted.
    let (status, _, body) = fetch(Some(viewer.clone()), url("Exact")).await;
    assert_eq!(
        (status, body.len()),
        (200, ovl_server::logos::MAX_LOGO_BYTES)
    );
    // SVG, oversized images and failed answers are refused; a failure is
    // remembered rather than refetched.
    for name in ["Svg", "Big", "Gone", "Gone"] {
        assert_eq!(
            fetch(Some(viewer.clone()), url(name)).await.0,
            502,
            "{name}"
        );
    }
    assert_eq!(hits.lock().unwrap()["/gone.png"], 1);
    // No logo, a local path (never read) and an unknown channel.
    assert_eq!(fetch(Some(viewer.clone()), url("Bare")).await.0, 404);
    assert_eq!(fetch(Some(viewer.clone()), url("Local")).await.0, 404);
    assert_eq!(
        fetch(
            Some(viewer.clone()),
            "/api/v1/livetv/channels/999999/logo".into()
        )
        .await
        .0,
        404
    );
    // A cached logo is still refused once access goes: by a parental
    // restriction, or by revoking Live TV.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":null,"BlockUnrated":true})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(fetch(Some(viewer.clone()), url("Png")).await.0, 403);
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":null,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(fetch(Some(viewer.clone()), url("Png")).await.0, 200);
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(fetch(Some(viewer.clone()), url("Png")).await.0, 403);
    // A removed tuner's channels have no logos.
    let png_url = url("Png");
    let (_, tuners) = request(&router, "GET", "/api/v1/livetv/tuners", Some(&admin), None).await;
    let tuner = tuners[0]["id"].as_i64().unwrap();
    let (status, _) = request(
        &router,
        "DELETE",
        &format!("/api/v1/livetv/tuners/{tuner}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(fetch(Some(admin.clone()), png_url).await.0, 404);
    app.shutdown().await;
}

#[test]
fn logo_types_are_recognised_by_signature() {
    use ovl_server::logos::image_kind;
    assert_eq!(image_kind(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
    assert_eq!(image_kind(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
    assert_eq!(image_kind(b"GIF89a...."), Some("image/gif"));
    assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
    assert_eq!(image_kind(b"RIFF\0\0\0\0WAVEfmt "), None);
    assert_eq!(image_kind(b"<svg"), None);
    assert_eq!(image_kind(b""), None);
}

#[tokio::test]
async fn playlist_fetches_name_the_server() {
    let root = TempDir::new().unwrap();
    let (app, router, admin, _, _) = setup(&root).await;
    let (base, hits) = logo_server(vec![("/list.m3u", 200, b"#EXTM3U\n".to_vec())]).await;
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Remote","Playlist":format!("{base}/list.m3u")})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    assert_eq!(hits.lock().unwrap()["/list.m3u"], 1);
    let agent = format!("agent:{}", ovl_server::logos::USER_AGENT);
    assert!(hits.lock().unwrap().contains_key(&agent));
    app.shutdown().await;
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Adds the fixture tuner and returns the "News One" channel's ID.
async fn news_channel(router: &Router, admin: &str, root: &Path, stream: &str) -> i64 {
    let (playlist, guide) = fixtures(&root.join("tv"), stream);
    let (status, v) = request(
        router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(admin),
        Some(json!({"Name":"Fixture","Playlist":playlist,"Guide":guide})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let (_, channels) = request(router, "GET", "/api/v1/livetv/channels", Some(admin), None).await;
    channels
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "News One")
        .unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn recordings_are_scheduled_within_their_limits_and_permissions() {
    // Without a recording folder, recording is off.
    let root = TempDir::new().unwrap();
    let (app, router, admin, _, _) = setup(&root).await;
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    let (status, v) = request(
        &router,
        "GET",
        "/api/v1/livetv/recordings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!((status, &v["configured"]), (StatusCode::OK, &json!(false)));
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":now(),"Stop":now()+60})),
    )
    .await;
    assert_eq!(status, 409);
    app.shutdown().await;

    // A recording folder inside a library's folder is refused.
    let root = TempDir::new().unwrap();
    let library = root.path().join("media");
    std::fs::create_dir_all(library.join("recordings")).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(library.join("recordings"));
    let (app, router, admin, _, _) = setup_with(cfg).await;
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Media","Path":library,"Kind":"movie"})),
    )
    .await;
    assert_eq!(
        status, 409,
        "a library may not contain the recording folder: {v}"
    );
    // One registered before recording was configured.
    let registered = std::fs::canonicalize(&library).unwrap();
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('Media',?,'movie')",
                [registered.to_string_lossy()],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":now(),"Stop":now()+60})),
    )
    .await;
    assert_eq!(status, 409, "{v}");
    assert!(
        v["error"].as_str().unwrap().contains("inside a library"),
        "{v}"
    );
    app.shutdown().await;

    // The data folder and the recording folder must be apart, either way.
    for inside_data in [true, false] {
        let root = TempDir::new().unwrap();
        let mut cfg = config(root.path());
        if inside_data {
            cfg.recordings = Some(cfg.data.join("recordings"));
        } else {
            cfg.recordings = Some(root.path().to_path_buf());
        }
        let (app, router, admin, _, _) = setup_with(cfg.clone()).await;
        std::fs::create_dir_all(cfg.recordings.as_ref().unwrap()).unwrap();
        let channel =
            news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/livetv/recordings",
            Some(&admin),
            Some(json!({"ChannelID":channel,"Seconds":60})),
        )
        .await;
        assert_eq!(status, 409, "inside data {inside_data}: {v}");
        assert!(v["error"].as_str().unwrap().contains("data folder"), "{v}");
        app.shutdown().await;
    }

    // A folder reached through a link is used where it resolves, and a
    // library that would contain it is refused (it may be one itself).
    let root = TempDir::new().unwrap();
    let real = root.path().join("media").join("dvr");
    std::fs::create_dir_all(&real).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, root.path().join("dvr-link")).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(if cfg!(unix) {
        root.path().join("dvr-link")
    } else {
        real.clone()
    });
    let (app, router, admin, _, _) = setup_with(cfg).await;
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Seconds":60})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    assert!(
        !real.join(".ovl-recordings").exists(),
        "scheduling alone writes nothing into the folder"
    );
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Media","Path":root.path().join("media"),"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 409, "{v}");
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Recordings","Path":real,"Kind":"tv"})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the recording folder itself may be a library: {v}"
    );
    app.shutdown().await;

    let root = TempDir::new().unwrap();
    let dest = root.path().join("recordings");
    std::fs::create_dir_all(&dest).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(dest.clone());
    let (app, router, admin, viewer, viewer_id) = setup_with(cfg).await;
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    let post = |token: String, body: Value| {
        let router = router.clone();
        async move {
            request(
                &router,
                "POST",
                "/api/v1/livetv/recordings",
                Some(&token),
                Some(body),
            )
            .await
        }
    };
    let t = now();
    // A viewer needs Live TV.
    assert_eq!(
        post(
            viewer.clone(),
            json!({"ChannelID":channel,"Start":t,"Stop":t+60})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/livetv/recordings",
            Some(&viewer),
            None
        )
        .await
        .0,
        403
    );
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":true})),
    )
    .await;
    assert_eq!(status, 200);
    // Bad requests.
    for (body, want) in [
        (
            json!({"ChannelID":channel,"Start":t,"Stop":t+60,"Extra":1}),
            400,
        ),
        (json!({"ChannelID":channel,"Start":t+60,"Stop":t+60}), 400),
        (json!({"ChannelID":channel,"Start":t-120,"Stop":t-60}), 400),
        (
            json!({"ChannelID":channel,"Start":t,"Stop":t+12*3600+1}),
            400,
        ),
        (
            json!({"ChannelID":channel,"Start":t+31*86400,"Stop":t+31*86400+60}),
            400,
        ),
        (
            json!({"ChannelID":channel,"Start":t,"Stop":t+60,"Title":"a\u{7}b"}),
            400,
        ),
        (json!({"ChannelID":999_999,"Start":t,"Stop":t+60}), 404),
        (json!({"ChannelID":channel,"Start":t}), 400),
        (json!({"ChannelID":channel,"Seconds":0}), 400),
        (json!({"ChannelID":channel,"Seconds":60,"Start":t}), 400),
        (json!({"ChannelID":channel,"Seconds":12*3600+1}), 400),
    ] {
        assert_eq!(post(viewer.clone(), body.clone()).await.0, want, "{body}");
    }
    // Two may overlap (the configured limit); a third may not, but one
    // starting as another ends may.
    let start = t + 3600;
    let (status, first) = post(
        viewer.clone(),
        json!({"ChannelID":channel,"Start":start,"Stop":start+1800,"Title":"  Evening news  "}),
    )
    .await;
    assert_eq!(status, 201, "{first}");
    assert_eq!(
        (
            first["title"].as_str(),
            first["status"].as_str(),
            first["channel_name"].as_str()
        ),
        (Some("Evening news"), Some("scheduled"), Some("News One"))
    );
    let (status, second) = post(
        admin.clone(),
        json!({"ChannelID":channel,"Start":start+600,"Stop":start+2400}),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(
        second["title"], "News One",
        "the channel name is the default title"
    );
    let (status, v) = post(
        viewer.clone(),
        json!({"ChannelID":channel,"Start":start+900,"Stop":start+1000}),
    )
    .await;
    assert_eq!(status, 409, "{v}");
    assert_eq!(
        post(
            viewer.clone(),
            json!({"ChannelID":channel,"Start":start+2400,"Stop":start+3000})
        )
        .await
        .0,
        201
    );
    // A start in the past means now.
    let (status, v) = post(
        viewer.clone(),
        json!({"ChannelID":channel,"Start":t-600,"Stop":t+5*86400}),
    )
    .await;
    assert_eq!(status, 400, "longer than 12 hours from now: {v}");
    // Each account sees its own; an administrator sees all.
    let (_, mine) = request(
        &router,
        "GET",
        "/api/v1/livetv/recordings",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(mine["recordings"].as_array().unwrap().len(), 2);
    assert!(
        mine["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["owner"] == "viewer")
    );
    let (_, all) = request(
        &router,
        "GET",
        "/api/v1/livetv/recordings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(all["recordings"].as_array().unwrap().len(), 3);
    assert_eq!(all["configured"], true);
    // Others' recordings are not found.
    let theirs = second["id"].as_i64().unwrap();
    for (method, path) in [
        ("POST", format!("/api/v1/livetv/recordings/{theirs}/stop")),
        ("DELETE", format!("/api/v1/livetv/recordings/{theirs}")),
    ] {
        assert_eq!(
            request(&router, method, &path, Some(&viewer), None).await.0,
            404
        );
    }
    // Cancelling a scheduled recording, twice.
    let mine_id = first["id"].as_i64().unwrap();
    let stop = format!("/api/v1/livetv/recordings/{mine_id}/stop");
    assert_eq!(
        request(&router, "POST", &stop, Some(&viewer), None).await.0,
        204
    );
    assert_eq!(
        request(&router, "POST", &stop, Some(&viewer), None).await.0,
        409
    );
    let (_, mine) = request(
        &router,
        "GET",
        "/api/v1/livetv/recordings",
        Some(&viewer),
        None,
    )
    .await;
    assert!(
        mine["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == mine_id && r["status"] == "cancelled")
    );
    // A cancelled slot is free again.
    assert_eq!(
        post(
            viewer.clone(),
            json!({"ChannelID":channel,"Start":start+900,"Stop":start+1000})
        )
        .await
        .0,
        201
    );
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{mine_id}"),
            Some(&viewer),
            None
        )
        .await
        .0,
        204
    );
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{mine_id}"),
            Some(&viewer),
            None
        )
        .await
        .0,
        404
    );
    // At most 100 waiting per account.
    let viewer_pending = app
        .db
        .call(move |c| {
            for n in 0..98 {
                c.execute(
                    "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,created) VALUES(?,?,'News One','x',?,?,'scheduled',0)",
                    rusqlite::params![viewer_id, channel, t + 86400 + n * 100, t + 86400 + n * 100 + 50],
                )?;
            }
            Ok(c.query_row("SELECT count(*) FROM ovl_recordings WHERE user_id=? AND status='scheduled'", [viewer_id], |r| r.get::<_, i64>(0))?)
        })
        .await
        .unwrap();
    assert_eq!(viewer_pending, 100);
    let (status, v) = post(
        viewer.clone(),
        json!({"ChannelID":channel,"Start":t+20*86400,"Stop":t+20*86400+60}),
    )
    .await;
    assert_eq!(status, 409, "{v}");
    // And at most 1,000 of any status, until some are deleted.
    app.db
        .call(move |c| {
            c.execute("UPDATE ovl_recordings SET status='cancelled' WHERE user_id=?", [viewer_id])?;
            for n in 0..900 {
                c.execute(
                    "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,created) VALUES(?,?,'News One','old',?,?,'completed',0)",
                    rusqlite::params![viewer_id, channel, n * 100, n * 100 + 50],
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let (status, v) = post(viewer.clone(), json!({"ChannelID":channel,"Seconds":60})).await;
    assert_eq!(status, 409, "{v}");
    assert!(v["error"].as_str().unwrap().contains("delete some"), "{v}");
    // Losing Live TV loses the list.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/livetv/recordings",
            Some(&viewer),
            None
        )
        .await
        .0,
        403
    );
    app.shutdown().await;
}

#[tokio::test]
async fn recordings_recover_after_a_restart_and_old_ones_are_removed_safely() {
    let root = TempDir::new().unwrap();
    let dest = root.path().join("recordings");
    std::fs::create_dir_all(&dest).unwrap();
    let outside = root.path().join("outside.ts");
    std::fs::write(&outside, b"keep").unwrap();
    std::fs::write(dest.join("cut.ts"), b"12345").unwrap();
    std::fs::write(dest.join("old.ts"), b"old").unwrap();
    std::fs::write(dest.join("mine.ts"), b"mine").unwrap();
    std::fs::write(dest.join(".ovl-recordings"), b"").unwrap();
    std::fs::write(dest.join("part.ts.partial"), b"1234567").unwrap();
    std::fs::write(dest.join("empty.ts.partial"), b"").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dest.join("link.ts")).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(dest.clone());
    cfg.recording_keep = Some(Duration::from_secs(3600));
    let (app, router, admin, _, _) = setup_with(cfg).await;
    let t = now();
    // As a server stopped mid-recording would leave things. Channel 424242
    // does not exist, so the continuation fails at once without FFmpeg.
    let ids: Vec<i64> = app
        .db
        .call(move |c| {
            let mut ids = Vec::new();
            for (title, start, stop, status, file) in [
                ("Cut short", t - 600, t + 600, "recording", Some("cut.ts")),
                ("Missed", t - 900, t - 300, "scheduled", None),
                ("Old", t - 90_000, t - 86_400, "completed", Some("old.ts")),
                ("Linked", t - 90_000, t - 86_400, "completed", Some("link.ts")),
                ("Mine", t - 600, t - 60, "completed", Some("mine.ts")),
                ("Ended", t - 900, t - 30, "recording", None),
                ("Partial", t - 900, t - 20, "recording", Some("part.ts")),
                ("Empty", t - 900, t - 20, "recording", Some("empty.ts")),
            ] {
                c.execute(
                    "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,file,created) VALUES(1,424242,'Gone',?,?,?,?,?,0)",
                    rusqlite::params![title, start, stop, status, file],
                )?;
                ids.push(c.last_insert_rowid());
            }
            // A channel whose address is not a network stream is refused
            // when its recording starts.
            c.execute("INSERT INTO ovl_tuners(id,name,playlist) VALUES(77,'Odd','/nowhere.m3u')", [])?;
            c.execute("INSERT INTO ovl_channels(id,tuner_id,position,guide_id,name,number,logo,grp,url) VALUES(7700,77,0,'','Odd','','','','file:///etc/hosts')", [])?;
            c.execute(
                "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,created) VALUES(1,7700,'Odd','Local file',?,?,'scheduled',0)",
                rusqlite::params![t - 5, t + 600],
            )?;
            Ok(ids)
        })
        .await
        .unwrap();
    app.background();
    let list = || async {
        request(
            &router,
            "GET",
            "/api/v1/livetv/recordings",
            Some(&admin),
            None,
        )
        .await
        .1["recordings"]
            .as_array()
            .unwrap()
            .clone()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let recordings = loop {
        let recordings = list().await;
        let settled = recordings
            .iter()
            .all(|r| r["status"] != "scheduled" && r["status"] != "recording");
        if settled
            && recordings
                .iter()
                .any(|r| r["title"] == "Cut short (continued)")
            && recordings.len() == 8
        {
            break recordings;
        }
        assert!(std::time::Instant::now() < deadline, "{recordings:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let by = |title: &str| {
        recordings
            .iter()
            .find(|r| r["title"] == title)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let cut = by("Cut short");
    assert_eq!(
        (
            cut["status"].as_str(),
            cut["bytes"].as_i64(),
            cut["error"].as_str()
        ),
        (
            Some("interrupted"),
            Some(5),
            Some("interrupted by a restart")
        )
    );
    assert!(
        dest.join("cut.ts").exists(),
        "an interrupted recording is kept"
    );
    let continued = by("Cut short (continued)");
    assert_eq!(continued["status"], "failed");
    assert!(
        continued["error"].as_str().unwrap().contains("channel"),
        "{continued}"
    );
    assert_eq!(by("Missed")["status"], "failed");
    assert_eq!(
        by("Ended")["status"],
        "interrupted",
        "no continuation once its end has passed"
    );
    // A partial file is renamed and kept; an empty one is removed.
    let part = by("Partial");
    assert_eq!(
        (part["file"].as_str(), part["bytes"].as_i64()),
        (Some("part.ts"), Some(7))
    );
    assert!(dest.join("part.ts").is_file() && !dest.join("part.ts.partial").exists());
    assert_eq!(by("Empty")["file"], Value::Null);
    assert!(!dest.join("empty.ts.partial").exists());
    let odd = by("Local file");
    assert_eq!(odd["status"], "failed");
    assert!(
        odd["error"].as_str().unwrap().contains("not allowed"),
        "{odd}"
    );
    // Retention removed the old recording and its file, and the old record
    // whose file is a link: the link's target is untouched.
    assert_eq!(by("Old"), Value::Null);
    assert!(!dest.join("old.ts").exists());
    assert_eq!(by("Linked"), Value::Null);
    assert_eq!(std::fs::read(&outside).unwrap(), b"keep");
    #[cfg(unix)]
    assert!(
        dest.join("link.ts").symlink_metadata().is_ok(),
        "a link is left in place"
    );
    // Deleting a finished recording removes its file.
    let mine = by("Mine")["id"].as_i64().unwrap();
    assert!(ids.contains(&mine));
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{mine}"),
            Some(&admin),
            None
        )
        .await
        .0,
        204
    );
    assert!(!dest.join("mine.ts").exists());
    app.shutdown().await;
}

/// Serves a file over HTTP slowly, as a live source would.
async fn paced(body: Vec<u8>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let body = Arc::new(body);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let head =
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n";
                if socket.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                for chunk in body.chunks(188 * 40) {
                    if socket.write_all(chunk).await.is_err() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            });
        }
    });
    format!("http://{address}/live.ts")
}

#[tokio::test]
#[ignore = "requires FFmpeg; run with --ignored"]
async fn a_recording_copies_the_channel_and_stops_on_request() {
    let root = TempDir::new().unwrap();
    let source = root.path().join("source.ts");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "40",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-c:a",
            "aac",
            "-f",
            "mpegts",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let url = paced(std::fs::read(&source).unwrap()).await;
    let dest = root.path().join("recordings");
    std::fs::create_dir_all(&dest).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(dest.clone());
    // One at a time, so back-to-back recordings hand the slot over.
    cfg.max_recordings = 1;
    let (app, router, admin, viewer, viewer_id) = setup_with(cfg).await;
    let channel = news_channel(&router, &admin, root.path(), &url).await;
    app.background();
    let recording = |id: i64| {
        let router = router.clone();
        let admin = admin.clone();
        async move {
            let (_, v) = request(
                &router,
                "GET",
                "/api/v1/livetv/recordings",
                Some(&admin),
                None,
            )
            .await;
            v["recordings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .cloned()
                .unwrap()
        }
    };
    let wait = |id: i64, done: fn(&Value) -> bool| async move {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            let r = recording(id).await;
            if done(&r) {
                return r;
            }
            assert!(std::time::Instant::now() < deadline, "{r}");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    // A short recording runs to its end.
    let t = now();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":t,"Stop":t+3,"Title":"Short"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let short = wait(v["id"].as_i64().unwrap(), |r| {
        r["status"] != "scheduled" && r["status"] != "recording"
    })
    .await;
    assert_eq!(
        (short["status"].as_str(), short["error"].as_str()),
        (Some("completed"), None),
        "{short}"
    );
    let file = dest.join(short["file"].as_str().unwrap());
    let bytes = std::fs::read(&file).unwrap();
    assert!(!bytes.is_empty() && bytes[0] == 0x47, "an MPEG-TS file");
    assert_eq!(short["bytes"].as_u64(), Some(bytes.len() as u64));
    assert!(
        !dest
            .join(format!("{}.partial", short["file"].as_str().unwrap()))
            .exists()
    );
    // Back to back with one slot: the second starts as the first ends.
    let t = now() + 2;
    let mut pair = Vec::new();
    for (title, start) in [("First", t), ("Second", t + 4)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/livetv/recordings",
            Some(&admin),
            Some(json!({"ChannelID":channel,"Start":start,"Stop":start+4,"Title":title})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        pair.push(v["id"].as_i64().unwrap());
    }
    for id in pair {
        let done = wait(id, |r| {
            r["status"] != "scheduled" && r["status"] != "recording"
        })
        .await;
        assert_eq!(
            (done["status"].as_str(), done["error"].as_str()),
            (Some("completed"), None),
            "{done}"
        );
    }
    // A long one stops early on request and keeps what it recorded.
    let t = now();
    let (_, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":t,"Stop":t+600,"Title":"Long"})),
    )
    .await;
    let long = v["id"].as_i64().unwrap();
    let running = wait(long, |r| {
        r["status"] == "recording" && r["file"].is_string()
    })
    .await;
    // Written under a temporary name, which the scanner ignores.
    let file = dest.join(format!("{}.partial", running["file"].as_str().unwrap()));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0) == 0 {
        assert!(std::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{long}"),
            Some(&admin),
            None
        )
        .await
        .0,
        409,
        "running recordings are stopped first"
    );
    assert_eq!(
        request(
            &router,
            "POST",
            &format!("/api/v1/livetv/recordings/{long}/stop"),
            Some(&admin),
            None
        )
        .await
        .0,
        204
    );
    let stopped = wait(long, |r| r["status"] != "recording").await;
    assert_eq!(
        (stopped["status"].as_str(), stopped["error"].as_str()),
        (Some("completed"), Some("stopped early")),
        "{stopped}"
    );
    assert!(stopped["bytes"].as_i64().unwrap() > 0);
    // A viewer who loses Live TV mid-recording loses the recording too,
    // keeping what was recorded.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":true})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&viewer),
        Some(json!({"ChannelID":channel,"Seconds":600,"Title":"Viewer"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let theirs = v["id"].as_i64().unwrap();
    wait(theirs, |r| {
        r["status"] == "recording" && r["file"].is_string()
    })
    .await;
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/livetv"),
        Some(&admin),
        Some(json!({"Allowed":false})),
    )
    .await;
    assert_eq!(status, 200);
    let revoked = wait(theirs, |r| r["status"] != "recording").await;
    assert_eq!(
        (revoked["status"].as_str(), revoked["error"].as_str()),
        (Some("failed"), Some("live TV access was removed")),
        "{revoked}"
    );
    // Shutting down mid-recording ends FFmpeg and leaves the record for
    // recovery.
    let t = now();
    let (_, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":t,"Stop":t+600,"Title":"Cut"})),
    )
    .await;
    wait(v["id"].as_i64().unwrap(), |r| {
        r["status"] == "recording" && r["file"].is_string()
    })
    .await;
    tokio::time::timeout(Duration::from_secs(30), app.shutdown())
        .await
        .expect("shutdown waits for the recording to end");
    let status: String = rusqlite::Connection::open(root.path().join("data").join("library.db"))
        .unwrap()
        .query_row(
            "SELECT status FROM ovl_recordings WHERE title='Cut'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "recording");
}

#[tokio::test]
async fn a_recording_folder_without_its_marker_is_left_alone() {
    // As an unmounted share leaves its mount point: an empty folder.
    let root = TempDir::new().unwrap();
    let dest = root.path().join("recordings");
    std::fs::create_dir_all(&dest).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(dest.clone());
    cfg.recording_keep = Some(Duration::from_secs(3600));
    let (app, router, admin, _, _) = setup_with(cfg).await;
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    let t = now();
    let folder = std::fs::canonicalize(&dest)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (id, elsewhere): (i64, i64) = app
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,file,folder,created) VALUES(1,?,'News One','On the share',?,?,'completed','share.ts',?,0)",
                rusqlite::params![channel, t - 90_000, t - 86_400, folder],
            )?;
            let id = c.last_insert_rowid();
            // Recorded into a folder used before this one.
            c.execute(
                "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,file,folder,created) VALUES(1,?,'News One','Elsewhere',?,?,'completed','old.ts','/previous/recordings',0)",
                rusqlite::params![channel, t - 600, t - 300],
            )?;
            Ok((id, c.last_insert_rowid()))
        })
        .await
        .unwrap();
    app.background();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Seconds":60})),
    )
    .await;
    assert_eq!(status, 503, "{v}");
    assert!(v["error"].as_str().unwrap().contains("marker"), "{v}");
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{id}"),
            Some(&admin),
            None
        )
        .await
        .0,
        503
    );
    // A record from a previous folder can still be deleted: only the record
    // goes, as its file is not reachable.
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/livetv/recordings/{elsewhere}"),
            Some(&admin),
            None
        )
        .await
        .0,
        204
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, list) = request(
        &router,
        "GET",
        "/api/v1/livetv/recordings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        list["recordings"].as_array().unwrap().len(),
        1,
        "retention keeps the record too"
    );
    assert!(
        !dest.join(".ovl-recordings").exists(),
        "and nothing is written there"
    );
    app.shutdown().await;
}

#[tokio::test]
async fn a_new_recording_folder_is_not_held_to_an_old_ones_marker() {
    // Recordings exist from another folder; a fresh folder accepts new ones.
    let root = TempDir::new().unwrap();
    let dest = root.path().join("fresh");
    std::fs::create_dir_all(&dest).unwrap();
    let mut cfg = config(root.path());
    cfg.recordings = Some(dest.clone());
    let (app, router, admin, _, _) = setup_with(cfg).await;
    let channel = news_channel(&router, &admin, root.path(), "http://127.0.0.1:9/news.ts").await;
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,file,folder,created) VALUES(1,?,'News One','Old',0,60,'completed','old.ts','/previous/recordings',0)",
                [channel],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/recordings",
        Some(&admin),
        Some(json!({"ChannelID":channel,"Start":now()+3600,"Stop":now()+3700})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    app.shutdown().await;
}

#[tokio::test]
async fn a_recordings_table_from_before_folders_were_noted_is_upgraded() {
    let root = TempDir::new().unwrap();
    let cfg = config(root.path());
    // Opened once to create the database, then the table is replaced with
    // its earlier shape (no folder column), holding a row.
    let app = App::open(cfg.clone()).unwrap();
    app.shutdown().await;
    drop(app);
    {
        let c = rusqlite::Connection::open(cfg.data.join("library.db")).unwrap();
        c.execute_batch(
            "DROP INDEX ovl_recordings_folder; DROP TABLE ovl_recordings;
             CREATE TABLE ovl_recordings (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL, channel_id INTEGER NOT NULL,
              channel_name TEXT NOT NULL, title TEXT NOT NULL, start INTEGER NOT NULL, stop INTEGER NOT NULL CHECK(stop > start),
              status TEXT NOT NULL, file TEXT, bytes INTEGER NOT NULL DEFAULT 0, error TEXT, created INTEGER NOT NULL);
             INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,file,created) VALUES(1,1,'C','Kept',0,60,'completed','kept.ts',0);",
        )
        .unwrap();
    }
    let app = App::open(cfg).unwrap();
    let (title, folder): (String, Option<String>) = app
        .db
        .call(|c| {
            Ok(
                c.query_row("SELECT title,folder FROM ovl_recordings", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?,
            )
        })
        .await
        .unwrap();
    assert_eq!((title.as_str(), folder), ("Kept", None));
    app.shutdown().await;
}

#[tokio::test]
async fn a_daily_refresh_time_refreshes_tuners_not_loaded_since_it() {
    let root = TempDir::new().unwrap();
    let (app, router, admin, _, _) = setup(&root).await;
    let (playlist, guide) = fixtures(&root.path().join("tv"), "http://127.0.0.1:9/news.ts");
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/livetv/tuners",
        Some(&admin),
        Some(json!({"Name":"Antenna","Playlist":playlist,"Guide":guide})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let now = ovl_server::auth::now();
    // The daily time about two hours ago, in the server's local time, and
    // the slot the server works out for it (exact across clock changes).
    let local = rusqlite::Connection::open_in_memory().unwrap();
    let daily: String = local
        .query_row(
            "SELECT strftime('%H:%M',?,'unixepoch','localtime')",
            [now - 2 * 3600],
            |r| r.get(0),
        )
        .unwrap();
    let minute = daily[..2].parse::<i64>().unwrap() * 60 + daily[3..].parse::<i64>().unwrap();
    let (slot, _) = ovl_server::schedule::slots(&local, minute, now).unwrap();
    assert!(slot <= now);
    let set_refreshed = |at: i64| {
        let app = app.clone();
        async move {
            app.db
                .call(move |c| {
                    c.execute("UPDATE ovl_tuners SET refreshed=?", [at])?;
                    Ok(())
                })
                .await
                .unwrap()
        }
    };
    let refreshed = |app: Arc<App>| async move {
        app.db
            .call(|c| {
                Ok(c.query_row("SELECT refreshed FROM ovl_tuners", [], |r| {
                    r.get::<_, i64>(0)
                })?)
            })
            .await
            .unwrap()
    };
    // Loaded an hour ago, after today's time: not due, even though a
    // one-hour interval would make it so.
    let recent = (slot + 60).min(now - 3601);
    assert!(recent > slot, "the slot is over an hour ago");
    set_refreshed(recent).await;
    let schedule = |body: Value| {
        let router = router.clone();
        let admin = admin.clone();
        async move {
            request(
                &router,
                "PUT",
                "/api/v1/admin/schedules/live-tv-refresh",
                Some(&admin),
                Some(body),
            )
            .await
        }
    };
    let (status, v) = schedule(json!({"daily_at":daily,"interval_seconds":3600})).await;
    assert_eq!(status, 200, "{v}");
    tokio::time::pause();
    app.background();
    tokio::time::sleep(Duration::from_secs(31)).await;
    tokio::time::resume();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(refreshed(app.clone()).await, recent);
    // Loaded three hours ago, before it: refreshed when the check wakes.
    let old = slot - 3600;
    set_refreshed(old).await;
    let (status, _) = schedule(json!({"daily_at":daily})).await;
    assert_eq!(status, 200);
    tokio::time::timeout(Duration::from_secs(5), async {
        while refreshed(app.clone()).await == old {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a tuner loaded before the daily time was not refreshed");
    app.shutdown().await;
}
