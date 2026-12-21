use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use ovl_server::{
    App, Config, auth, media,
    playback::{self, ClientCapabilities, Playback},
};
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
        max_streams: 2,
        transcode_bytes: 16 << 20,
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
async fn account(router: &Router, name: &str) -> String {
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
async fn setup(root: &TempDir) -> (Arc<App>, Router, String) {
    setup_with(root, config(root.path())).await
}
/// For tests that inspect a finished session's files on disk without touching
/// it over HTTP and then DELETE it: the shared 5 s idle period could reap the
/// session mid-check, so the DELETE returned 404.
async fn setup_retained(root: &TempDir) -> (Arc<App>, Router, String) {
    setup_with(
        root,
        Config {
            stream_idle: Duration::from_secs(600),
            watch: None,
            recordings: None,
            max_recordings: 2,
            recording_keep: None,
            ..config(root.path())
        },
    )
    .await
}
async fn setup_with(root: &TempDir, config: Config) -> (Arc<App>, Router, String) {
    assert!(config.data.starts_with(root.path()));
    let app = App::open(config).unwrap();
    let router = app.router();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/setup",
        None,
        Some(json!({"Name":"admin","Password":"test-password-123"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let token = account(&router, "admin").await;
    (app, router, token)
}
async fn add_media(app: &Arc<App>, root: &Path) -> i64 {
    let dir = root.join("media");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Example.S01E01.mp4");
    std::fs::write(&path, b"0123456789").unwrap();
    let dir = std::fs::canonicalize(dir)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let path = std::fs::canonicalize(path)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('TV',?,'tv')",
                [dir],
            )?;
            let lib = c.last_insert_rowid();
            c.execute(
                "INSERT INTO items(title,series,season,episode) VALUES('Example','Example',1,1)",
                [],
            )?;
            let item = c.last_insert_rowid();
            c.execute(
                "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,10)",
                rusqlite::params![item, lib, path],
            )?;
            Ok(item)
        })
        .await
        .unwrap()
}
#[tokio::test]
async fn authorization_ranges_lists_revocation_and_csrf() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    assert_eq!(
        request(&router, "GET", "/api/v1/items", None, None).await.0,
        401
    );
    let (_, items) = request(
        &router,
        "GET",
        "/api/v1/items?q=Example",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(items.as_array().unwrap().len(), 1);
    let (_, res) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[1]})),
    )
    .await;
    let viewer_id = res["id"].as_i64().unwrap();
    let viewer = account(&router, "viewer").await;
    assert_eq!(
        request(&router, "GET", "/api/v1/users", Some(&viewer), None)
            .await
            .0,
        403
    );
    let range = Request::builder()
        .uri(format!("/api/v1/items/{id}/file"))
        .header("Authorization", format!("Bearer {viewer}"))
        .header("Range", "bytes=2-5")
        .body(Body::empty())
        .unwrap();
    let res = router.clone().oneshot(range).await.unwrap();
    assert_eq!(res.status(), 206);
    assert_eq!(res.into_body().collect().await.unwrap().to_bytes(), "2345");
    let list = json!({"Kind":"queue","Name":"Tonight","ItemIDs":[id,id],"Cursor":0});
    let (status, created) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&viewer),
        Some(list.clone()),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let list_id = created["id"].as_i64().unwrap();
    let url = format!("/api/v1/lists/{list_id}");
    let (_, saved) = request(&router, "GET", &url, Some(&viewer), None).await;
    assert_eq!(saved["entries"].as_array().unwrap().len(), 2);
    let mut update = list.clone();
    update["Revision"] = json!(1);
    update["Cursor"] = json!(1);
    assert_eq!(
        request(&router, "PUT", &url, Some(&viewer), Some(update.clone()))
            .await
            .0,
        200
    );
    assert_eq!(
        request(&router, "PUT", &url, Some(&viewer), Some(update))
            .await
            .0,
        409
    );
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        404
    );
    let cookie = Request::builder()
        .method("PUT")
        .uri(format!("/api/v1/items/{id}/progress"))
        .header("Cookie", format!("ovl_session={viewer}"))
        .header("Content-Type", "application/json")
        .body(Body::from(r#"{"Position":2,"Watched":false}"#))
        .unwrap();
    assert_eq!(router.clone().oneshot(cookie).await.unwrap().status(), 403);
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{viewer_id}/access"),
            Some(&token),
            Some(json!({"Libraries":[]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(
            &router,
            "GET",
            &format!("/api/v1/items/{id}/file"),
            Some(&viewer),
            None
        )
        .await
        .0,
        404
    );
    let (_, saved) = request(&router, "GET", &url, Some(&viewer), None).await;
    assert!(saved["entries"].as_array().unwrap().is_empty());
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&viewer), None).await;
    assert!(items.as_array().unwrap().is_empty());
    assert_eq!(
        request(
            &router,
            "POST",
            &format!("/api/v1/users/{viewer_id}/password"),
            Some(&token),
            Some(json!({"Password":"replacement-password"}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&viewer), None)
            .await
            .0,
        401
    );
    app.shutdown().await;
}
#[tokio::test]
async fn password_reset_rejects_a_login_that_read_the_old_hash() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    let db = app.db.clone();
    let barrier = tokio::spawn(async move {
        db.call(move |_| {
            let _ = entered.send(());
            let _ = blocked.recv_timeout(Duration::from_secs(5));
            Ok(())
        })
        .await
        .unwrap();
    });
    waiting.await.unwrap();

    // Park login at the hash lookup. Let that lookup finish, but do not
    // poll the login again until the reset has committed.
    let mut stale_login = Box::pin(request(
        &router,
        "POST",
        "/api/v1/login",
        None,
        Some(json!({"Name":"admin","Password":"test-password-123"})),
    ));
    let first_poll = stale_login
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()));
    release.send(()).unwrap();
    barrier.await.unwrap();
    assert!(matches!(first_poll, Poll::Pending));
    assert_eq!(app.hashing.available_permits(), 1);
    // The FIFO SQLite worker has already read the old hash when this returns.
    let admin: i64 = app
        .db
        .call(|c| {
            Ok(
                c.query_row("SELECT id FROM users WHERE name='admin'", [], |row| {
                    row.get(0)
                })?,
            )
        })
        .await
        .unwrap();
    let (status, body) = request(
        &router,
        "POST",
        &format!("/api/v1/users/{admin}/password"),
        Some(&token),
        Some(json!({"Password":"replacement-password"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(stale_login.await.0, 401);
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&token), None)
            .await
            .0,
        401
    );
    let (status, body) = request(
        &router,
        "POST",
        "/api/v1/login",
        None,
        Some(json!({"Name":"admin","Password":"replacement-password"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        request(&router, "GET", "/api/v1/me", body["token"].as_str(), None)
            .await
            .0,
        200
    );
    app.shutdown().await;
}

#[tokio::test]
async fn background_prunes_old_progress_order_without_losing_progress() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    let url = format!("/api/v1/items/{item}/progress");
    for (client, position) in [("old-tab", 10), ("current-tab", 20)] {
        let (status, body) = request(
            &router,
            "PUT",
            &url,
            Some(&token),
            Some(json!({"Position":position,"Watched":false,"Client":client,"Sequence":2})),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["applied"], true);
    }
    app.db
        .call(move |c| {
            assert_eq!(
                c.execute(
                    "UPDATE ovl_progress_order SET updated=? WHERE item_id=? AND client='old-tab'",
                    (auth::now() - 86401, item),
                )?,
                1
            );
            Ok(())
        })
        .await
        .unwrap();

    // Advance only the scheduler. Retention still uses the seeded wall-clock ages.
    tokio::time::pause();
    app.background();
    tokio::time::sleep(Duration::from_secs(61)).await;
    tokio::time::resume();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let old_exists: bool = app.db.call(move |c| Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM ovl_progress_order WHERE item_id=? AND client='old-tab')",
                [item], |row| row.get(0),
            )?)).await.unwrap();
            if !old_exists {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("maintenance did not prune the old progress order");

    let (status, items) = request(
        &router,
        "GET",
        "/api/v1/items?q=Example",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(items[0]["position"], 20.0);
    let (status, body) = request(
        &router,
        "PUT",
        &url,
        Some(&token),
        Some(json!({"Position":1,"Watched":true,"Client":"current-tab","Sequence":1})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["applied"], false, "fresh ordering state was lost");
    app.shutdown().await;
}

#[tokio::test]
async fn progress_ignores_an_older_write_from_the_same_client() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let url = format!("/api/v1/items/{id}/progress");
    let put = |body: Value| {
        let (router, url, token) = (router.clone(), url.clone(), token.clone());
        async move { request(&router, "PUT", &url, Some(&token), Some(body)).await }
    };
    let position = || {
        let (router, token) = (router.clone(), token.clone());
        async move {
            let (_, items) = request(
                &router,
                "GET",
                "/api/v1/items?q=Example",
                Some(&token),
                None,
            )
            .await;
            items[0]["position"].as_f64().unwrap()
        }
    };
    let applied = |(status, v): (StatusCode, Value)| {
        assert_eq!(status, 200, "{v}");
        v["applied"].as_bool().unwrap()
    };
    assert!(applied(
        put(json!({"Position":10,"Watched":false,"Client":"tab-a","Sequence":2})).await
    ));
    // A late, older write from the same client is ignored, as is a repeat.
    assert!(!applied(
        put(json!({"Position":5,"Watched":false,"Client":"tab-a","Sequence":1})).await
    ));
    assert!(!applied(
        put(json!({"Position":6,"Watched":true,"Client":"tab-a","Sequence":2})).await
    ));
    assert_eq!(position().await, 10.0);
    // Another client's writes are ordered separately and still apply.
    assert!(applied(
        put(json!({"Position":7,"Watched":false,"Client":"tab-b","Sequence":1})).await
    ));
    assert_eq!(position().await, 7.0);
    assert!(applied(
        put(json!({"Position":20,"Watched":false,"Client":"tab-a","Sequence":3})).await
    ));
    assert_eq!(position().await, 20.0);
    // Writes without ordering behave as before.
    assert!(applied(put(json!({"Position":3,"Watched":false})).await));
    assert_eq!(position().await, 3.0);
    // Ordering is per account: another user's client with the same name is separate.
    let (_, res) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[1]})),
    )
    .await;
    assert!(res["id"].is_i64(), "{res}");
    let viewer = account(&router, "viewer").await;
    let (status, v) = request(
        &router,
        "PUT",
        &url,
        Some(&viewer),
        Some(json!({"Position":1,"Watched":false,"Client":"tab-a","Sequence":1})),
    )
    .await;
    assert_eq!(
        (status, v["applied"].as_bool()),
        (StatusCode::OK, Some(true))
    );
    // Malformed ordering is rejected without writing anything.
    for body in [
        json!({"Position":9,"Watched":false,"Client":"tab-a"}),
        json!({"Position":9,"Watched":false,"Sequence":9}),
        json!({"Position":9,"Watched":false,"Client":"","Sequence":9}),
        json!({"Position":9,"Watched":false,"Client":"tab a","Sequence":9}),
        json!({"Position":9,"Watched":false,"Client":"x".repeat(65),"Sequence":9}),
        json!({"Position":9,"Watched":false,"Client":"tab-a","Sequence":9007199254740992u64}),
        json!({"Position":9,"Watched":false,"Client":"tab-a","Sequence":-1}),
        json!({"Position":9,"Watched":false,"Client":"tab-a","Sequence":1.5}),
    ] {
        assert_eq!(put(body.clone()).await.0, 400, "{body}");
    }
    assert_eq!(position().await, 3.0);
    // The largest exact JavaScript integer is accepted.
    assert!(applied(
        put(json!({"Position":4,"Watched":false,"Client":"tab-c","Sequence":9007199254740991u64}))
            .await
    ));
    let rows: i64 = app
        .db
        .call(|c| Ok(c.query_row("SELECT count(*) FROM ovl_progress_order", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(rows, 4);
    // Only the eight most recent clients per user and title are kept.
    for n in 0..10 {
        assert!(applied(
            put(json!({"Position":5,"Watched":false,"Client":format!("spray-{n}"),"Sequence":1}))
                .await
        ));
    }
    let clients = || {
        let app = app.clone();
        async move {
            app.db
                .call(move |c| {
                    let mut s = c.prepare(
                        "SELECT client FROM ovl_progress_order WHERE item_id=? AND user_id=(SELECT id FROM users WHERE name='admin') ORDER BY client",
                    )?;
                    let rows = s
                        .query_map([id], |r| r.get(0))?
                        .collect::<rusqlite::Result<Vec<String>>>()?;
                    Ok(rows)
                })
                .await
                .unwrap()
        }
    };
    assert_eq!(
        clients().await,
        (2..10).map(|n| format!("spray-{n}")).collect::<Vec<_>>()
    );
    // Eviction follows write order even within one second: the oldest client
    // writes again, so the next new client evicts the least recently written one.
    assert!(applied(
        put(json!({"Position":5,"Watched":false,"Client":"spray-2","Sequence":2})).await
    ));
    assert!(applied(
        put(json!({"Position":5,"Watched":false,"Client":"spray-new","Sequence":1})).await
    ));
    let mut expected: Vec<String> = (2..10)
        .filter(|n| *n != 3)
        .map(|n| format!("spray-{n}"))
        .collect();
    expected.push("spray-new".into());
    expected.sort();
    assert_eq!(clients().await, expected);
    // Its older write, arriving late, is still ignored.
    assert!(!applied(
        put(json!({"Position":6,"Watched":false,"Client":"spray-2","Sequence":1})).await
    ));
    app.shutdown().await;
}
#[tokio::test]
async fn logout_revokes_the_session_without_clearing_the_cookie() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/logout")
                .header("X-OVL-Request", "1")
                .header("Cookie", format!("ovl_session={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    // A late logout response must not delete a cookie set by a newer sign-in.
    assert!(response.headers().get("set-cookie").is_none());
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&token), None)
            .await
            .0,
        401
    );
    app.shutdown().await;
}
#[tokio::test]
async fn v1_migration_preserves_accounts_files_progress_and_sessions() {
    let root = TempDir::new().unwrap();
    let cfg = config(root.path());
    std::fs::create_dir_all(&cfg.data).unwrap();
    let c = rusqlite::Connection::open(cfg.data.join("library.db")).unwrap();
    c.execute_batch(include_str!("../src/schema.sql")).unwrap();
    let hash = bcrypt::hash("test-password-123", 4)
        .unwrap()
        .replacen("$2b$", "$2a$", 1);
    c.execute(
        "INSERT INTO users VALUES(7,'legacy',?,1)",
        [hash.as_bytes()],
    )
    .unwrap();
    let library = root.path().join("media");
    std::fs::create_dir_all(&library).unwrap();
    let path = library.join("sample.mp4");
    std::fs::write(&path, b"media").unwrap();
    c.execute(
        "INSERT INTO libraries VALUES(4,'Movies',?,'movie',0)",
        [library.to_string_lossy()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO items VALUES(9,4,?,'Original','',0,0,12,5,'Overview')",
        [path.to_string_lossy()],
    )
    .unwrap();
    c.execute("INSERT INTO progress VALUES(7,9,42,0,1)", [])
        .unwrap();
    c.execute(
        "INSERT INTO sessions VALUES(?,7,?)",
        rusqlite::params![auth::digest("legacy-token"), auth::now() + 3600],
    )
    .unwrap();
    drop(c);
    let app = App::open(cfg.clone()).unwrap();
    assert!(App::open(cfg).is_err());
    let router = app.router();
    let (_, me) = request(&router, "GET", "/api/v1/me", Some("legacy-token"), None).await;
    assert_eq!(me, json!({"ID":7,"Admin":true,"LiveTV":true}));
    let (_, items) = request(&router, "GET", "/api/v1/items", Some("legacy-token"), None).await;
    assert_eq!(items[0]["id"], 9);
    assert_eq!(items[0]["position"], 42.0);
    let (_, scoped) = request(
        &router,
        "GET",
        "/api/v1/items?library=4",
        Some("legacy-token"),
        None,
    )
    .await;
    assert_eq!(items, scoped);
    let _ = account(&router, "legacy").await;
    app.db
        .call(|c| {
            assert_eq!(
                c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
                2
            );
            assert_eq!(
                c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
                "ok"
            );
            Ok(())
        })
        .await
        .unwrap();
    app.shutdown().await;
}
#[tokio::test]
async fn scans_preserve_offline_roots_and_manual_metadata() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    std::fs::write(root.path().join("media/Second.S01E02.mkv"), b"second").unwrap();
    std::fs::write(
        root.path().join("media/Second.S01E02.nfo"),
        "<episodedetails><title>NFO title</title><plot>Imported plot</plot></episodedetails>",
    )
    .unwrap();
    ovl_server::scan::start(app.clone()).await.unwrap();
    while app.scans.available_permits() == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&token), None).await;
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert!(
        items
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["title"] == "NFO title")
    );
    assert_eq!(
        request(
            &router,
            "PATCH",
            &format!("/api/v1/items/{id}"),
            Some(&token),
            Some(json!({"Title":"Edited","Overview":"Manual"}))
        )
        .await
        .0,
        200
    );
    let media = root.path().join("media");
    let offline = root.path().join("offline");
    std::fs::rename(media, offline).unwrap();
    ovl_server::scan::start(app.clone()).await.unwrap();
    while app.scans.available_permits() == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&token), None).await;
    assert_eq!(items.as_array().unwrap().len(), 2);
    let (_, libs) = request(&router, "GET", "/api/v1/libraries", Some(&token), None).await;
    assert_eq!(libs[0]["offline"], true);
    app.shutdown().await;
}
#[cfg(unix)]
#[tokio::test]
async fn symlink_escape_is_denied_on_all_media_paths() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let path = root.path().join("media/Example.S01E01.mp4");
    let outside = root.path().join("outside.mp4");
    std::fs::write(&outside, b"secret").unwrap();
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(outside, path).unwrap();
    for suffix in ["file", "probe", "artwork"] {
        assert_eq!(
            request(
                &router,
                "GET",
                &format!("/api/v1/items/{id}/{suffix}"),
                Some(&token),
                None
            )
            .await
            .0,
            404
        );
    }
    for suffix in ["playback", "subtitles", "match"] {
        assert_eq!(
            request(
                &router,
                "POST",
                &format!("/api/v1/items/{id}/{suffix}"),
                Some(&token),
                Some(json!({}))
            )
            .await
            .0,
            404
        );
    }
    app.shutdown().await;
}
#[test]
fn negotiation_handles_hdr_audio_container_and_subtitles() {
    let mut info:media::Info=serde_json::from_value(json!({"streams":[{"codec_type":"video","codec_name":"hevc","pix_fmt":"yuv420p10le","color_transfer":"smpte2084","width":3840,"height":2160},{"codec_type":"audio","codec_name":"truehd","channels":2}],"format":{"format_name":"matroska","duration":"60"}})).unwrap();
    let mut request = Playback {
        mode: "auto".into(),
        capabilities: Some(ClientCapabilities {
            containers: vec!["matroska".into()],
            video_codecs: vec!["hevc".into()],
            audio_codecs: vec!["truehd".into()],
            hls_audio_passthrough: vec![],
            hls_transports: None,
            source_audio_layouts: None,
            source_audio_profiles: Default::default(),
            source_video_profiles: Default::default(),
            source_video_levels: Default::default(),
            generated_h264_profile: None,
            generated_h264_level: None,
            max_audio_channels: None,
            max_audio_sample_rate: None,
            hdr: true,
            video_pixel_formats: [("hevc".into(), vec!["yuv420p10le".into()])].into(),
        }),
        ..Default::default()
    };
    assert_eq!(playback::negotiate(&info, &request).0, "direct");
    request.capabilities.as_mut().unwrap().hdr = false;
    assert_eq!(playback::negotiate(&info, &request).0, "transcode");
    let variants = playback::ladder(3840, 2160, true);
    let args = playback::encoding_args(
        Path::new("media.mkv"),
        &Playback {
            mode: "transcode".into(),
            ..Default::default()
        },
        &info,
        &variants,
    );
    assert!(args.iter().any(|a| a.contains("tonemap=tonemap=hable")));
    assert_eq!(variants.len(), 3);
    info.streams[0].codec_name = "h264".into();
    info.streams[0].pix_fmt = "yuv420p".into();
    info.streams[0].color_transfer.clear();
    request.capabilities = None;
    assert_eq!(playback::negotiate(&info, &request).0, "remux");
    request.subtitle = Some(0);
    assert_eq!(playback::negotiate(&info, &request).0, "transcode");
}
#[tokio::test]
async fn process_timeout_and_output_limits_reap_children() {
    let root = TempDir::new().unwrap();
    let app = App::open(config(root.path())).unwrap();
    for overflow in [false, true] {
        let pidfile = root.path().join(if overflow {
            "overflow.pid"
        } else {
            "timeout.pid"
        });
        let script = format!(
            "import os,time;open({:?},'w').write(str(os.getpid()));{}time.sleep(60)",
            pidfile.to_str().unwrap(),
            if overflow {
                "print('x'*4096,flush=True);"
            } else {
                ""
            }
        );
        let result = media::process(
            &app,
            "python3",
            vec!["-c".into(), script],
            None,
            Duration::from_millis(300),
            64,
            app.cancel.child_token(),
        )
        .await;
        assert!(result.is_err());
        let pid = std::fs::read_to_string(pidfile).unwrap();
        assert!(
            !std::process::Command::new("kill")
                .args(["-0", &pid])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
    }
    app.shutdown().await;
}
#[tokio::test]
async fn dropping_request_cancels_and_reaps_process() {
    let root = TempDir::new().unwrap();
    let app = App::open(config(root.path())).unwrap();
    let pidfile = root.path().join("dropped.pid");
    let script = format!(
        "import os,time;open({:?},'w').write(str(os.getpid()));time.sleep(60)",
        pidfile.to_str().unwrap()
    );
    let task_app = app.clone();
    let task = tokio::spawn(async move {
        media::process(
            &task_app,
            "python3",
            vec!["-c".into(), script],
            None,
            Duration::from_secs(60),
            64,
            task_app.cancel.child_token(),
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        while !pidfile.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
    app.shutdown().await;
    let pid = std::fs::read_to_string(pidfile).unwrap();
    assert!(
        !std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}
#[tokio::test]
async fn invalid_requests_and_setup_reentry_do_not_mutate() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"Name":"second","Password":"test-password-123"}))
        )
        .await
        .0,
        409
    );
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&token),
            Some(json!({"Kind":"queue","Name":"Bad","ItemIDs":[],"Cursor":1}))
        )
        .await
        .0,
        400
    );
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/users",
            Some(&token),
            Some(json!({"Name":"bad","Password":"short"}))
        )
        .await
        .0,
        400
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/status", None, None)
            .await
            .1["setup"],
        false
    );
    app.shutdown().await;
}

#[tokio::test]
async fn live_backup_restore_preserves_lists_and_revokes_sessions() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&token),
            Some(json!({"Kind":"playlist","Name":"Preserved","ItemIDs":[item]}))
        )
        .await
        .0,
        201
    );
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/backup.py");
    let snapshot = root.path().join("snapshot");
    let restored = root.path().join("restored");
    let data = app.config.data.clone();
    let copy_script = script.clone();
    let copy_snapshot = snapshot.clone();
    let status = tokio::task::spawn_blocking(move || {
        std::process::Command::new("python3")
            .arg(copy_script)
            .args(["backup", "--data"])
            .arg(data)
            .arg("--output")
            .arg(copy_snapshot)
            .status()
    })
    .await
    .unwrap()
    .unwrap();
    assert!(status.success());
    let status = tokio::task::spawn_blocking(move || {
        std::process::Command::new("python3")
            .arg(script)
            .args(["restore", "--source"])
            .arg(snapshot)
            .arg("--data")
            .arg(restored)
            .status()
    })
    .await
    .unwrap()
    .unwrap();
    assert!(status.success());
    let mut cfg = config(root.path());
    cfg.data = root.path().join("restored");
    let restored_app = App::open(cfg).unwrap();
    let restored_router = restored_app.router();
    assert_eq!(
        request(&restored_router, "GET", "/api/v1/me", Some(&token), None)
            .await
            .0,
        401
    );
    // The restore removes revoked sessions' sign-in details too.
    let details = |app: Arc<App>| async move {
        app.db
            .call(|c| {
                Ok(
                    c.query_row("SELECT count(*) FROM ovl_session_info", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .await
            .unwrap()
    };
    assert!(
        details(app.clone()).await > 0,
        "the backup held sign-in details"
    );
    assert_eq!(details(restored_app.clone()).await, 0);
    let new_token = account(&restored_router, "admin").await;
    let (_, lists) = request(
        &restored_router,
        "GET",
        "/api/v1/lists/1",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(lists["name"], "Preserved");
    assert_eq!(lists["entries"][0]["item"]["id"], item);
    let library = lists["entries"][0]["item"]["library_id"].as_i64().unwrap();
    let page = format!("/api/v1/items?library={library}");
    let (status, restored_page) =
        request(&restored_router, "GET", &page, Some(&new_token), None).await;
    assert_eq!(status, 200);
    assert_eq!(restored_page[0]["id"], item);
    assert_eq!(
        restored_page,
        request(&router, "GET", &page, Some(&token), None).await.1
    );
    restored_app.shutdown().await;
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg with libx264, libass and AAC; run explicitly with media tooling on PATH"]
async fn real_media_remux_adaptive_audio_subtitles_and_cleanup() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    let srt = root.path().join("captions.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:03,000\nCaption example\n").unwrap();
    let path = root.path().join("media/Example.S01E01.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880",
            "-i",
        ])
        .arg(&srt)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-map",
            "3:s",
            "-t",
            "5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "2",
            "-c:a",
            "aac",
            "-c:s",
            "mov_text",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::copy(&srt, path.with_extension("srt")).unwrap();
    let (_, probe) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{item}/probe"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(probe["streams"].as_array().unwrap().len(), 4);
    for external in [false, true] {
        let (status, sub) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/subtitles"),
            Some(&token),
            Some(json!({"Index":0,"External":external})),
        )
        .await;
        assert_eq!(status, 200, "{sub}");
        assert!(sub["text"].as_str().unwrap().contains("WEBVTT"));
    }
    for (mode, adaptive, subtitle) in [
        ("remux", false, None),
        ("transcode", true, None),
        ("transcode", false, Some(0)),
    ] {
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(
                json!({"Mode":mode,"Audio":1,"Adaptive":adaptive,"Subtitle":subtitle,"Start":0.5}),
            ),
        )
        .await;
        assert_eq!(status, 201, "{session}");
        let id = session["id"].as_str().unwrap();
        let url = session["url"].as_str().unwrap();
        let (status, master) = request(&router, "GET", url, Some(&token), None).await;
        assert_eq!(status, 200, "{master}");
        let master = master["text"].as_str().unwrap();
        assert!(master.contains("v0.m3u8"));
        if adaptive {
            assert!(master.contains("v1.m3u8"));
        }
        let (status, playlist) = request(
            &router,
            "GET",
            &format!("/api/v1/playback/{id}/v0.m3u8"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{playlist}");
        assert!(playlist["text"].as_str().unwrap().contains(".ts"));
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
        assert!(!app.config.data.join("transcodes").join(id).exists());
    }
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg with libx265, zscale and tonemap; this is a software test, not GPU acceptance"]
async fn real_hdr_software_tone_mapping() {
    for transfer in ["smpte2084", "arib-std-b67"] {
        let root = TempDir::new().unwrap();
        let (app, router, token) = setup_retained(&root).await;
        let item = add_media(&app, root.path()).await;
        let path = root.path().join("media/Example.S01E01.mp4");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=12",
                "-t",
                "1",
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-x265-params",
                "pools=1:frame-threads=1:log-level=error",
                "-pix_fmt",
                "yuv420p10le",
                "-color_primaries",
                "bt2020",
                "-color_trc",
                transfer,
                "-colorspace",
                "bt2020nc",
            ])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
        let (_, probe) = request(
            &router,
            "GET",
            &format!("/api/v1/items/{item}/probe"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(probe["streams"][0]["color_transfer"], transfer);
        assert_eq!(probe["streams"][0]["color_primaries"], "bt2020");
        assert_eq!(probe["streams"][0]["color_space"], "bt2020nc");
        assert_eq!(probe["streams"][0]["pix_fmt"], "yuv420p10le");
        assert!(probe["streams"][0]["side_data_list"].is_array());
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"auto","CanPlayMP4":true})),
        )
        .await;
        assert_eq!(status, 201, "{session}");
        assert_eq!(session["mode"], "transcode");
        let (status, master) = request(
            &router,
            "GET",
            session["url"].as_str().unwrap(),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{master}");
        let id = session["id"].as_str().unwrap();
        let output = app.config.data.join("transcodes").join(id).join("v0.m3u8");
        let out = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(output)
            .output()
            .unwrap();
        assert!(out.status.success());
        let info: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(info["streams"][0]["color_transfer"], "bt709");
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
        app.shutdown().await;
    }
}

#[tokio::test]
async fn database_queue_rejects_overload_without_blocking_the_runtime() {
    let root = TempDir::new().unwrap();
    let app = App::open(config(root.path())).unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let first_db = app.db.clone();
    let first = tokio::spawn(async move {
        first_db
            .call(move |_| {
                let _ = started_tx.send(());
                release_rx.recv().unwrap();
                Ok(())
            })
            .await
    });
    started_rx.await.unwrap();
    let mut requests = Vec::new();
    let overload = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for _ in 0..100 {
        let db = app.db.clone();
        let counter = overload.clone();
        requests.push(tokio::spawn(async move {
            let result = db.call(|_| Ok(())).await;
            if let Err(e) = &result {
                assert_eq!(e.0, 503);
                counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            result
        }));
    }
    let observed = tokio::time::timeout(Duration::from_secs(2), async {
        while overload.load(std::sync::atomic::Ordering::Relaxed) < 36 {
            tokio::task::yield_now().await;
        }
    })
    .await;
    release_tx.send(()).unwrap();
    first.await.unwrap().unwrap();
    for request in requests {
        let _ = request.await.unwrap();
    }
    assert!(observed.is_ok());
    app.shutdown().await;
}
#[tokio::test]
async fn future_schema_is_rejected_without_rewriting_database() {
    let root = TempDir::new().unwrap();
    let cfg = config(root.path());
    std::fs::create_dir_all(&cfg.data).unwrap();
    let c = rusqlite::Connection::open(cfg.data.join("library.db")).unwrap();
    c.execute_batch("PRAGMA user_version=99;CREATE TABLE sentinel(value TEXT);INSERT INTO sentinel VALUES('preserved');").unwrap();
    drop(c);
    let original = std::fs::read(cfg.data.join("library.db")).unwrap();
    assert!(App::open(cfg.clone()).is_err());
    assert_eq!(
        std::fs::read(cfg.data.join("library.db")).unwrap(),
        original
    );
    assert!(!cfg.data.join("library.db-wal").exists());
    let c = rusqlite::Connection::open(cfg.data.join("library.db")).unwrap();
    assert_eq!(
        c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        99
    );
    assert_eq!(
        c.query_row("SELECT value FROM sentinel", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "preserved"
    );
}
#[tokio::test]
async fn login_rate_limit_and_unknown_fields_are_enforced() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&token),
            Some(json!({"Kind":"playlist","Name":"invalid","ItemIDs":[],"Unexpected":true}))
        )
        .await
        .0,
        400
    );
    for _ in 0..19 {
        assert_eq!(
            request(
                &router,
                "POST",
                "/api/v1/login",
                None,
                Some(json!({"Name":"missing","Password":"wrong"}))
            )
            .await
            .0,
            401
        );
    }
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/login",
            None,
            Some(json!({"Name":"missing","Password":"wrong"}))
        )
        .await
        .0,
        429
    );
    app.shutdown().await;
}

#[tokio::test]
async fn queue_cursor_is_atomic_and_preserves_hidden_entries_across_restart() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let (_, viewer) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"queue-viewer","Password":"test-password-123","Libraries":[1]})),
    )
    .await;
    let viewer_id = viewer["id"].as_i64().unwrap();
    let viewer_token = account(&router, "queue-viewer").await;
    let (status, created) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&viewer_token),
        Some(json!({"Kind":"queue","Name":"Persistent","ItemIDs":[id,id,id]})),
    )
    .await;
    assert_eq!(status, 201);
    let url = format!("/api/v1/lists/{}", created["id"]);
    let cursor_url = format!("{url}/cursor");
    let write = json!({"Revision":1,"Cursor":1});
    let (first, second) = tokio::join!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(write.clone())
        ),
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(write)
        )
    );
    let mut statuses = [first.0.as_u16(), second.0.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    let file = root.path().join("media/Example.S01E01.mp4");
    std::fs::rename(&file, file.with_extension("offline")).unwrap();
    let (_, hidden) = request(&router, "GET", &url, Some(&viewer_token), None).await;
    assert_eq!(hidden["entry_count"], 3);
    assert_eq!(hidden["cursor"], 1);
    assert!(hidden["entries"].as_array().unwrap().is_empty());
    assert_eq!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(json!({"Revision":2,"Cursor":2}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&token),
            Some(json!({"Revision":3,"Cursor":0}))
        )
        .await
        .0,
        404
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(json!({"Revision":3,"Cursor":4}))
        )
        .await
        .0,
        400
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(json!({"Cursor":0}))
        )
        .await
        .0,
        400
    );
    request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/access"),
        Some(&token),
        Some(json!({"Libraries":[]})),
    )
    .await;
    // Ownership authorizes a cursor change, but no hidden media information leaks.
    assert_eq!(
        request(
            &router,
            "PUT",
            &cursor_url,
            Some(&viewer_token),
            Some(json!({"Revision":3,"Cursor":0}))
        )
        .await
        .0,
        200
    );
    app.shutdown().await;
    drop(router);
    drop(app);
    let app = App::open(config(root.path())).unwrap();
    let router = app.router();
    let (_, hidden) = request(&router, "GET", &url, Some(&viewer_token), None).await;
    assert_eq!(hidden["revision"], 4);
    assert_eq!(hidden["cursor"], 0);
    assert_eq!(hidden["entry_count"], 3);
    assert!(hidden["entries"].as_array().unwrap().is_empty());
    std::fs::rename(file.with_extension("offline"), &file).unwrap();
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{viewer_id}/access"),
            Some(&token),
            Some(json!({"Libraries":[1]}))
        )
        .await
        .0,
        200
    );
    let (_, saved) = request(&router, "GET", &url, Some(&viewer_token), None).await;
    assert_eq!(saved["entries"].as_array().unwrap().len(), 3);
    assert_eq!(saved["entries"][2]["position"], 2);
    app.shutdown().await;
}

#[tokio::test]
async fn database_shutdown_drains_admitted_work_and_rejects_clones() {
    let root = TempDir::new().unwrap();
    let app = App::open(config(root.path())).unwrap();
    let clone = app.db.clone();
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let pending = tokio::spawn({
        let db = clone.clone();
        async move {
            db.call(move |c| {
                entered_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                c.execute(
                    "INSERT INTO users(name,password,admin) VALUES('drained',x'00',0)",
                    [],
                )?;
                Ok(())
            })
            .await
        }
    });
    entered_rx.await.unwrap();
    let stopping = tokio::spawn({
        let app = app.clone();
        async move { app.shutdown().await }
    });
    tokio::task::yield_now().await;
    assert!(!stopping.is_finished());
    release_tx.send(()).unwrap();
    pending.await.unwrap().unwrap();
    stopping.await.unwrap();
    assert_eq!(clone.call(|_| Ok(())).await.unwrap_err().0, 503);
    // Idempotent shutdown, even with retained Db clones.
    app.shutdown().await;
    drop(app);
    let reopened = App::open(config(root.path())).unwrap();
    assert_eq!(
        reopened
            .db
            .call(|c| Ok(c.query_row(
                "SELECT count(*) FROM users WHERE name='drained'",
                [],
                |r| r.get::<_, i64>(0)
            )?))
            .await
            .unwrap(),
        1
    );
    reopened.shutdown().await;
}

#[test]
fn demuxer_aliases_do_not_claim_webm_compatibility_for_matroska() {
    let info:media::Info=serde_json::from_value(json!({"streams":[{"codec_type":"video","codec_name":"vp9","pix_fmt":"yuv420p"},{"codec_type":"audio","codec_name":"opus","channels":2}],"format":{"format_name":"matroska,webm"}})).unwrap();
    let request = Playback {
        capabilities: Some(ClientCapabilities {
            containers: vec!["webm".into()],
            video_codecs: vec!["vp9".into()],
            audio_codecs: vec!["opus".into()],
            hls_audio_passthrough: vec![],
            hls_transports: None,
            source_audio_layouts: None,
            source_audio_profiles: Default::default(),
            source_video_profiles: Default::default(),
            source_video_levels: Default::default(),
            generated_h264_profile: None,
            generated_h264_level: None,
            max_audio_channels: None,
            max_audio_sample_rate: None,
            hdr: false,
            video_pixel_formats: Default::default(),
        }),
        ..Default::default()
    };
    assert_eq!(playback::negotiate(&info, &request).0, "transcode");
    let mut webm = info;
    webm.format.format_name = "webm".into();
    assert_eq!(playback::negotiate(&webm, &request).0, "direct");
}

#[tokio::test]
async fn browse_pagination_preserves_order_search_and_current_grants() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    app.db.call(|c|{
        let tx=c.transaction()?;
        tx.execute("INSERT INTO libraries(id,name,path,kind) VALUES(1,'Synthetic','/synthetic','movie')",[])?;
        for id in 1..=3000 {
            tx.execute("INSERT INTO items(id,title) VALUES(?,?)",rusqlite::params![id,format!("Movie {:04}",1001-id)])?;
            tx.execute("INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,1,?,0,0)",rusqlite::params![id,format!("/synthetic/{id}.mp4")])?;
        }
        tx.commit()?;Ok(())
    }).await.unwrap();
    for path in [
        "/api/v1/items?offset=2900",
        "/api/v1/items?offset=2900&q=Movie",
        "/api/v1/items?offset=2900&library=1",
    ] {
        let (status, items) = request(&router, "GET", path, Some(&token), None).await;
        assert_eq!(status, 200, "{items}");
        let ids: Vec<i64> = items
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, (1..=100).rev().collect::<Vec<_>>());
    }
    assert!(
        request(
            &router,
            "GET",
            "/api/v1/items?q=NoMatches",
            Some(&token),
            None
        )
        .await
        .1
        .as_array()
        .unwrap()
        .is_empty()
    );
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"no-grants","Password":"test-password-123"})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "no-grants").await;
    assert!(
        request(
            &router,
            "GET",
            "/api/v1/items?offset=2900",
            Some(&viewer),
            None
        )
        .await
        .1
        .as_array()
        .unwrap()
        .is_empty()
    );
    let page = "/api/v1/items?library=1&offset=2900";
    assert_eq!(
        request(&router, "GET", page, Some(&viewer), None).await.1,
        json!([])
    );
    app.db.call(|c| {
        c.execute("INSERT INTO access(user_id,library_id) SELECT id,1 FROM users WHERE name='no-grants'", [])?;
        c.execute("INSERT INTO progress(user_id,item_id,position,watched,updated) SELECT id,100,12,1,0 FROM users WHERE name='no-grants'", [])?;
        Ok(())
    }).await.unwrap();
    let (_, single) = request(&router, "GET", page, Some(&viewer), None).await;
    assert_eq!(single[0]["position"].as_f64(), Some(12.0));
    assert_eq!(single[0]["watched"], true);
    app.db.call(|c| {
        c.execute("INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(101,1,'/synthetic/alternate.mp4',0,0)", [])?;
        Ok(())
    }).await.unwrap();
    let (_, single) = request(&router, "GET", page, Some(&viewer), None).await;
    assert_eq!(single[0]["id"], 101);
    assert_eq!(single[1]["id"], 100);

    app.db
        .call(|c| {
            c.execute(
                "INSERT INTO libraries(id,name,path,kind) VALUES(2,'Sparse','/sparse','movie')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (_, multiple) = request(&router, "GET", page, Some(&viewer), None).await;
    assert_eq!(single, multiple);
    let (_, original) = request(
        &router,
        "GET",
        "/api/v1/items?library=1.0&offset=2900",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(single, original);
    app.db.call(|c| {
        c.execute("UPDATE media_files SET library_id=2,item_id=100 WHERE path='/synthetic/alternate.mp4'", [])?;
        c.execute("UPDATE items SET title='Renamed' WHERE id=100", [])?;
        Ok(())
    }).await.unwrap();
    let (status, moved) = request(
        &router,
        "GET",
        "/api/v1/items?library=2",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(moved[0]["title"], "Renamed");
    assert_eq!(moved[0]["id"], 100);
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/items?library=2",
            Some(&viewer),
            None
        )
        .await
        .1,
        json!([])
    );
    app.db
        .call(|c| {
            c.execute("DELETE FROM items WHERE id=100", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/items?library=2",
            Some(&token),
            None
        )
        .await
        .1,
        json!([])
    );
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg libx264 and FFprobe; generated video acceptance"]
async fn generated_h264_level_31_caps_every_adaptive_rendition() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = root.path().join("media/Example.S01E01.mp4");
    ffmpeg(&[
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1440x810:rate=60",
        "-t",
        "2",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-threads",
        "2",
        path.to_str().unwrap(),
    ]);
    let endpoint = format!("/api/v1/items/{item}/playback");
    let body = |level| {
        json!({"Mode":"transcode","Adaptive":true,"Capabilities":{
            "containers":[], "video_codecs":["h264"], "audio_codecs":[],
            "generated_h264_level":level,
        }})
    };
    let (status, _) = request(&router, "POST", &endpoint, Some(&token), Some(body(32))).await;
    assert_eq!(status, 400);
    assert!(app.streams.lock().await.is_empty());
    let (status, session) = request(&router, "POST", &endpoint, Some(&token), Some(body(31))).await;
    assert_eq!(status, 201, "{session}");
    let url = session["url"].as_str().unwrap();
    assert_eq!(
        request(&router, "GET", url, Some(&token), None).await.0,
        200
    );
    let id = session["id"].as_str().unwrap();
    let stream = app.streams.lock().await.get(id).unwrap().clone();
    tokio::time::timeout(Duration::from_secs(15), async {
        while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(stream.error.lock().await.is_none());
    assert!(stream.accelerator.lock().await.is_none());
    for (i, width, height) in [(0, 1280, 720), (1, 852, 480)] {
        let playlist = stream.dir.join(format!("v{i}.m3u8"));
        let out = media::process(
            &app,
            "ffprobe",
            [
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=profile,level,width,height,avg_frame_rate,nb_read_frames",
                "-of",
                "json",
                playlist.to_str().unwrap(),
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            None,
            Duration::from_secs(15),
            4096,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let probe: Value = serde_json::from_slice(&out).unwrap();
        let video = &probe["streams"][0];
        assert_eq!(video["profile"], "Constrained Baseline");
        assert_eq!(video["level"], 31);
        assert_eq!(video["width"], width);
        assert_eq!(video["height"], height);
        assert_eq!(video["avg_frame_rate"], "30/1");
        assert_eq!(video["nb_read_frames"], "60");
    }
    assert!(!stream.dir.join("v2.m3u8").exists());
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/playback/{id}"),
            Some(&token),
            None
        )
        .await
        .0,
        200
    );
    app.shutdown().await;
}

/// Leading empty-edit durations of each track in the served fMP4 init.
/// A track without an empty edit reports zero.
async fn served_init_delays(router: &Router, base: &str, token: &str) -> Vec<u64> {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("{base}/v0-init.mp4"))
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let init = response.into_body().collect().await.unwrap().to_bytes();
    let tracks = init.windows(4).filter(|w| w == b"trak").count();
    let mut delays = Vec::new();
    let mut at = 0;
    while let Some(found) = init[at..].windows(4).position(|w| w == b"elst") {
        let edit = at + found + 4;
        let width = if init[edit] == 1 { 8 } else { 4 };
        let entries = u32::from_be_bytes(init[edit + 4..edit + 8].try_into().unwrap());
        let record = &init[edit + 8..];
        let read = |bytes: &[u8]| bytes.iter().fold(0u64, |v, b| v << 8 | u64::from(*b));
        let empty = entries == 2 && record[width..2 * width].iter().all(|b| *b == 0xff);
        delays.push(if empty { read(&record[..width]) } else { 0 });
        at = edit;
    }
    delays.resize(tracks.max(delays.len()), 0);
    delays
}

async fn assert_fmp4_assets(router: &Router, base: &str, token: &str, content_type: &str) {
    let (status, playlist) =
        request(router, "GET", &format!("{base}/v0.m3u8"), Some(token), None).await;
    assert_eq!(status, 200);
    let playlist = playlist["text"].as_str().unwrap();
    assert!(playlist.contains("#EXT-X-MAP:URI=\"v0-init.mp4\""));
    assert!(playlist.lines().any(|line| line == "v0-0.m4s"));
    for asset in ["v0-init.mp4", "v0-0.m4s"] {
        let url = format!("{base}/{asset}");
        assert_eq!(request(router, "GET", &url, None, None).await.0, 401);
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(url)
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Range", "bytes=0-15")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.headers()["content-type"], content_type);
        assert_eq!(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .len(),
            16
        );
    }
    assert_eq!(
        request(router, "GET", &format!("{base}/v0-0.ts"), Some(token), None)
            .await
            .0,
        404
    );
}

#[tokio::test]
#[ignore = "generated software corpus requires FFmpeg with VP9, Opus, H.264, MPEG4 and MP2"]
async fn real_media_container_audio_matrix_decodes_negotiated_output() {
    for (extension, muxer, video, pixel_format, audio, expected_container, expected_mode) in [
        ("mp4", "mp4", "libx264", "yuv420p", "aac", "mp4", "direct"),
        (
            "mp4",
            "mp4",
            "libx264",
            "yuv420p",
            "aac",
            "mp4",
            "transcode",
        ),
        (
            "mp4",
            "mp4",
            "libx264",
            "yuv420p10le",
            "aac",
            "mp4",
            "transcode",
        ),
        (
            "mp4",
            "mp4",
            "libx264",
            "yuv444p",
            "aac",
            "mp4",
            "transcode",
        ),
        (
            "mkv", "matroska", "libx264", "yuv420p", "aac", "matroska", "remux",
        ),
        (
            "mkv",
            "matroska",
            "libx264",
            "yuv420p",
            "aac",
            "matroska",
            "transcode",
        ),
        (
            "webm",
            "webm",
            "libvpx-vp9",
            "yuv420p",
            "libopus",
            "webm",
            "direct",
        ),
        (
            "ts", "mpegts", "libx264", "yuv420p", "mp2", "mpegts", "remux",
        ),
        (
            "avi",
            "avi",
            "mpeg4",
            "yuv420p",
            "libmp3lame",
            "avi",
            "transcode",
        ),
        (
            "mov",
            "mov",
            "libx264",
            "yuv420p",
            "pcm_s16le",
            "mov",
            "remux",
        ),
    ] {
        let root = TempDir::new().unwrap();
        let (app, router, token) = setup_retained(&root).await;
        let item = add_media(&app, root.path()).await;
        let path = root
            .path()
            .join("media")
            .join(format!("corpus.{extension}"));
        let args: Vec<String> = vec![
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "1",
            "-c:v",
            video,
            "-threads",
            "2",
            "-pix_fmt",
            pixel_format,
            "-c:a",
            audio,
            "-ac",
            "2",
            "-f",
            muxer,
            path.to_str().unwrap(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(30),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let saved_path = path.to_string_lossy().into_owned();
        app.db
            .call(move |c| {
                c.execute(
                    "UPDATE media_files SET path=? WHERE item_id=?",
                    rusqlite::params![saved_path, item],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let info = media::inspect(&app, &path).await.unwrap();
        assert_eq!(info.format.format_name, expected_container, "{extension}");
        assert_eq!(info.video().unwrap().pix_fmt, pixel_format, "{extension}");
        let mut body = json!({"Mode":"auto","Capabilities":{
            "containers":["mp4","webm"], "video_codecs":["h264","vp9"],
            "video_pixel_formats":{"h264":["yuv420p","yuvj420p"],"vp9":["yuv420p"]},
            "audio_codecs":["aac","opus","mp3"], "hdr":false,
        }});
        if extension == "mp4" && pixel_format == "yuv420p" {
            let track = info.video().unwrap();
            assert!(!track.profile.is_empty());
            let level = track.level.filter(|level| *level > 0).unwrap();
            body["Capabilities"]["source_video_profiles"] = json!({"h264":[track.profile]});
            let allowed = if expected_mode == "direct" {
                level
            } else {
                level - 1
            };
            body["Capabilities"]["source_video_levels"] = json!({"h264":[allowed]});
        }
        let constrained =
            extension == "mp4" && pixel_format == "yuv420p" && expected_mode == "transcode";
        if constrained {
            body["Capabilities"]["generated_h264_profile"] = json!("constrained_baseline");
        }
        let endpoint = format!("/api/v1/items/{item}/playback");
        let fmp4 = extension == "mkv";
        if matches!(expected_mode, "remux" | "transcode") {
            {
                body["Capabilities"]["hls_transports"] = json!([]);
                let (status, reply) =
                    request(&router, "POST", &endpoint, Some(&token), Some(body.clone())).await;
                assert_eq!(status, 422, "{extension}: {reply}");
                assert_eq!(reply["error"], "Client does not support an HLS transport");
                assert!(app.streams.lock().await.is_empty());
            }
            if fmp4 && expected_mode == "transcode" {
                body["Mode"] = json!("transcode");
            }
            body["Capabilities"]["hls_transports"] = if fmp4 {
                json!(["fmp4"])
            } else {
                json!(["mpegts"])
            };
        } else {
            body["Capabilities"]["hls_transports"] = json!(["fmp4"]);
            if extension == "webm" {
                let mut manual = body.clone();
                manual["Mode"] = json!("remux");
                let (status, reply) =
                    request(&router, "POST", &endpoint, Some(&token), Some(manual)).await;
                assert_eq!(status, 422, "{reply}");
                assert_eq!(reply["error"], "Fragmented MP4 remux requires H.264 video");
                assert!(app.streams.lock().await.is_empty());
            }
        }
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(body),
        )
        .await;
        assert!(status == 200 || status == 201, "{extension}: {session}");
        assert_eq!(session["mode"], expected_mode, "{extension}");
        let output = if expected_mode == "direct" {
            path.clone()
        } else {
            let (status, master) = request(
                &router,
                "GET",
                session["url"].as_str().unwrap(),
                Some(&token),
                None,
            )
            .await;
            assert_eq!(status, 200, "{extension}: {master}");
            if fmp4 {
                let base = format!("/api/v1/playback/{}", session["id"].as_str().unwrap());
                assert!(
                    master["text"]
                        .as_str()
                        .unwrap()
                        .contains("#EXT-X-VERSION:7")
                );
                assert_fmp4_assets(&router, &base, &token, "video/mp4").await;
            }
            app.config
                .data
                .join("transcodes")
                .join(session["id"].as_str().unwrap())
                .join("v0.m3u8")
        };
        if expected_mode == "transcode" {
            let converted = media::inspect(&app, &output).await.unwrap();
            let track = converted.video().unwrap();
            assert_eq!(track.codec_name, "h264", "{extension}/{pixel_format}");
            assert_eq!(track.pix_fmt, "yuv420p", "{extension}/{pixel_format}");
            if constrained {
                assert_eq!(track.profile, "Constrained Baseline");
            }
        }
        // Compare decoded RGB, not merely encoder exit status or a nonblack frame.
        let mut pictures = Vec::new();
        for picture_path in [&path, &output] {
            let args = [
                "-v",
                "error",
                "-i",
                picture_path.to_str().unwrap(),
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            pictures.push(
                media::process(
                    &app,
                    "ffmpeg",
                    args,
                    None,
                    Duration::from_secs(15),
                    1 << 20,
                    app.cancel.child_token(),
                )
                .await
                .unwrap(),
            );
        }
        assert_eq!(pictures[0].len(), 320 * 180 * 3);
        assert_eq!(pictures[1].len(), pictures[0].len());
        if fmp4 && expected_mode == "remux" {
            assert_eq!(pictures[0], pictures[1]);
        }
        let difference = pictures[0]
            .iter()
            .zip(&pictures[1])
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / pictures[0].len() as f64;
        assert!(
            difference < 12.0,
            "{extension}/{pixel_format}: RGB mean absolute error {difference}"
        );
        let args: Vec<String> = vec![
            "-v",
            "error",
            "-i",
            output.to_str().unwrap(),
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let pixels = media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(15),
            1 << 20,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        assert_eq!(pixels.len(), 320 * 180, "{extension}");
        assert!(
            pixels.iter().any(|v| *v > 100) && pixels.iter().any(|v| *v < 40),
            "{extension}: decoded image lacks expected test pattern"
        );
        let args: Vec<String> = vec![
            "-v",
            "error",
            "-i",
            output.to_str().unwrap(),
            "-map",
            "0:a:0",
            "-t",
            "0.5",
            "-ac",
            "1",
            "-ar",
            "48000",
            "-f",
            "f32le",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let pcm = media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(15),
            1 << 20,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        assert!(pcm.len() > 80000, "{extension}: missing decoded audio");
        let rms = (pcm
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f64::from(f32::from_le_bytes(*v)).powi(2))
            .sum::<f64>()
            / (pcm.len() / 4) as f64)
            .sqrt();
        assert!(
            rms > 0.01 && rms < 0.2,
            "{extension}: unexpected decoded audio RMS {rms}"
        );
        app.shutdown().await;
    }
}

#[tokio::test]
async fn stopping_an_owned_unavailable_stream_still_cleans_up() {
    use std::sync::atomic::{AtomicBool, AtomicI64};
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let stream_id = "a".repeat(64);
    let dir = app.config.data.join("transcodes").join(&stream_id);
    std::fs::create_dir_all(&dir).unwrap();
    let (done_tx, done) = tokio::sync::watch::channel(false);
    let cancel = app.cancel.child_token();
    let stream = Arc::new(playback::Stream {
        owner: 1,
        library: 1,
        item: id,
        live: false,
        started: 0,
        mode: "auto".into(),
        dir: dir.clone(),
        cancel: cancel.clone(),
        done,
        first_request: tokio_util::sync::CancellationToken::new(),
        fmp4: false,
        audio_only: false,
        touched: AtomicI64::new(auth::now()),
        finished: AtomicBool::new(false),
        error: tokio::sync::Mutex::new(None),
        accelerator: tokio::sync::Mutex::new(None),
    });
    app.streams.lock().await.insert(stream_id.clone(), stream);
    app.tasks.spawn({
        let app = app.clone();
        let stream_id = stream_id.clone();
        let dir = dir.clone();
        async move {
            cancel.cancelled().await;
            tokio::fs::remove_dir_all(dir).await.unwrap();
            app.streams.lock().await.remove(&stream_id);
            done_tx.send(true).unwrap();
        }
    });
    std::fs::remove_file(root.path().join("media/Example.S01E01.mp4")).unwrap();
    assert_eq!(
        request(
            &router,
            "DELETE",
            &format!("/api/v1/playback/{stream_id}"),
            Some(&token),
            None
        )
        .await
        .0,
        404
    );
    assert!(!dir.exists());
    assert!(app.streams.lock().await.is_empty());
    app.shutdown().await;
}

#[tokio::test]
async fn variant_playlists_are_held_until_clients_can_start() {
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
    use std::time::Instant;
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let stream_id = "b".repeat(64);
    let dir = app.config.data.join("transcodes").join(&stream_id);
    std::fs::create_dir_all(&dir).unwrap();
    let (done_tx, done) = tokio::sync::watch::channel(false);
    let cancel = app.cancel.child_token();
    let stream = Arc::new(playback::Stream {
        owner: 1,
        library: 1,
        item: id,
        live: false,
        started: 0,
        mode: "auto".into(),
        dir: dir.clone(),
        cancel: cancel.clone(),
        done,
        first_request: tokio_util::sync::CancellationToken::new(),
        fmp4: false,
        audio_only: false,
        touched: AtomicI64::new(auth::now()),
        finished: AtomicBool::new(false),
        error: tokio::sync::Mutex::new(None),
        accelerator: tokio::sync::Mutex::new(None),
    });
    app.streams
        .lock()
        .await
        .insert(stream_id.clone(), stream.clone());
    let playlist = |segments: usize, ended: bool| {
        let mut text =
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:EVENT\n"
                .to_owned();
        for i in 0..segments {
            text.push_str(&format!("#EXTINF:4.000000,\nv0-{i}.ts\n"));
        }
        if ended {
            text.push_str("#EXT-X-ENDLIST\n");
        }
        text
    };
    let get = |name: &'static str, native: bool| {
        let router = router.clone();
        let uri = format!("/api/v1/playback/{stream_id}/{name}");
        let token = token.clone();
        async move {
            let mut builder = Request::builder()
                .uri(uri)
                .header("Authorization", format!("Bearer {token}"));
            if native {
                builder = builder.header(
                    "X-Playback-Session-Id",
                    "4C1A9E2B-0000-4000-8000-000000000000",
                );
            }
            let started = Instant::now();
            let response = router
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status().as_u16();
            let body = response.into_body().collect().await.unwrap().to_bytes();
            let text = String::from_utf8_lossy(&body).into_owned();
            (status, text.matches("#EXTINF:").count(), started.elapsed())
        }
    };
    let variant = dir.join("v0.m3u8");
    std::fs::write(&variant, playlist(1, false)).unwrap();
    std::fs::write(
        dir.join("index.m3u8"),
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv0.m3u8\n",
    )
    .unwrap();

    // The master playlist is never held, even for a native player.
    let (status, _, elapsed) = get("index.m3u8", true).await;
    assert_eq!(status, 200);
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");

    // A native player waits until three segments are published, written
    // like FFmpeg's temp_file flag: a complete file renamed into place.
    let publish = |after: u64, text: String| {
        let variant = variant.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(after)).await;
            let temporary = variant.with_extension("m3u8.tmp");
            tokio::fs::write(&temporary, text).await.unwrap();
            tokio::fs::rename(temporary, variant).await.unwrap();
        })
    };
    // hls.js and other MSE clients wait only for a second fragment, and for
    // at most one second, since they start on whatever they receive.
    let writer = publish(300, playlist(2, false));
    let (status, segments, elapsed) = get("v0.m3u8", false).await;
    writer.await.unwrap();
    assert_eq!((status, segments), (200, 2));
    assert!(
        elapsed >= Duration::from_millis(250) && elapsed < Duration::from_millis(900),
        "{elapsed:?}"
    );
    let (status, segments, elapsed) = get("v0.m3u8", false).await;
    assert_eq!((status, segments), (200, 2));
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");
    std::fs::write(&variant, playlist(1, false)).unwrap();
    let (status, segments, elapsed) = get("v0.m3u8", false).await;
    assert_eq!((status, segments), (200, 1));
    assert!(
        elapsed >= Duration::from_millis(950) && elapsed < Duration::from_millis(1900),
        "{elapsed:?}"
    );
    // A finished short playlist (a brief music track) is served at once.
    std::fs::write(&variant, playlist(1, true)).unwrap();
    let (status, segments, elapsed) = get("v0.m3u8", false).await;
    assert_eq!((status, segments), (200, 1));
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");
    // The bound runs from the request. A playlist first published after it,
    // as by a slow transcode, is served at once with one segment.
    std::fs::remove_file(&variant).unwrap();
    let writer = publish(1300, playlist(1, false));
    let (status, segments, elapsed) = get("v0.m3u8", false).await;
    writer.await.unwrap();
    assert_eq!((status, segments), (200, 1));
    assert!(
        elapsed >= Duration::from_millis(1250) && elapsed < Duration::from_millis(1900),
        "{elapsed:?}"
    );
    // Two segments are not enough for a native player.
    std::fs::write(&variant, playlist(2, false)).unwrap();
    let writer = publish(400, playlist(3, false));
    let (status, segments, elapsed) = get("v0.m3u8", true).await;
    writer.await.unwrap();
    assert_eq!((status, segments), (200, 3));
    assert!(
        elapsed >= Duration::from_millis(350) && elapsed < Duration::from_millis(2000),
        "{elapsed:?}"
    );
    // An encoder slower than real time but within one target duration is
    // still caught by the hold instead of costing a whole reload interval.
    std::fs::write(&variant, playlist(1, false)).unwrap();
    let writer = publish(3500, playlist(3, false));
    let (status, segments, elapsed) = get("v0.m3u8", true).await;
    writer.await.unwrap();
    assert_eq!((status, segments), (200, 3));
    assert!(
        elapsed >= Duration::from_millis(3450) && elapsed < Duration::from_millis(3950),
        "{elapsed:?}"
    );

    // A finished short playlist needs no more segments.
    std::fs::write(&variant, playlist(1, true)).unwrap();
    let (status, segments, elapsed) = get("v0.m3u8", true).await;
    assert_eq!((status, segments), (200, 1));
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");

    // A slower encoder releases the hold at one target duration, where the
    // player's own reload would have come.
    std::fs::write(&variant, playlist(1, false)).unwrap();
    let (status, segments, elapsed) = get("v0.m3u8", true).await;
    assert_eq!((status, segments), (200, 1));
    assert!(
        elapsed >= Duration::from_millis(3950) && elapsed < Duration::from_millis(5000),
        "{elapsed:?}"
    );

    // A completed encode is served at once, as is a stopped session's 404.
    stream.finished.store(true, Ordering::Release);
    for native in [true, false] {
        let (status, segments, elapsed) = get("v0.m3u8", native).await;
        assert_eq!((status, segments), (200, 1), "native {native}");
        assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");
    }
    stream.finished.store(false, Ordering::Release);
    let held = tokio::spawn(get("v0.m3u8", true));
    tokio::time::sleep(Duration::from_millis(200)).await;
    cancel.cancel();
    let (status, _, elapsed) = held.await.unwrap();
    assert_eq!(status, 404);
    assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");

    app.streams.lock().await.remove(&stream_id);
    let _ = done_tx.send(true);
    app.shutdown().await;
}

#[tokio::test]
async fn active_direct_response_body_ends_when_server_stops() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let response = router
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/items/{id}/file"))
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    // Hold the response body without consuming it, as a stalled network peer can.
    app.shutdown().await;
    let bytes = tokio::time::timeout(Duration::from_secs(1), response.into_body().collect())
        .await
        .unwrap()
        .unwrap()
        .to_bytes();
    assert!(bytes.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn owned_storage_symlinks_never_redirect_startup_cleanup_or_database_writes() {
    for (name, directory) in [
        ("transcodes", true),
        ("artwork", true),
        ("library.db", false),
        ("library.db-wal", false),
        ("library.db-shm", false),
        ("server.lock", false),
    ] {
        let root = TempDir::new().unwrap();
        let cfg = config(root.path());
        std::fs::create_dir_all(&cfg.data).unwrap();
        let outside = root.path().join("outside");
        if directory {
            let media = outside.join("a".repeat(64));
            std::fs::create_dir_all(&media).unwrap();
            std::fs::write(media.join("keep.mp4"), b"preserved").unwrap();
        } else {
            std::fs::write(&outside, b"preserved").unwrap();
        }
        std::os::unix::fs::symlink(&outside, cfg.data.join(name)).unwrap();
        assert!(App::open(cfg).is_err(), "{name}");
        let preserved = if directory {
            outside.join("a".repeat(64)).join("keep.mp4")
        } else {
            outside
        };
        assert_eq!(std::fs::read(preserved).unwrap(), b"preserved", "{name}");
    }
}

#[tokio::test]
async fn media_library_cannot_overlap_application_storage() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let nested = app.config.data.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    for path in [root.path(), &app.config.data, &nested] {
        assert_eq!(
            request(
                &router,
                "POST",
                "/api/v1/libraries",
                Some(&token),
                Some(json!({"Name":"unsafe","Kind":"movie","Path":path}))
            )
            .await
            .0,
            400
        );
    }
    assert!(
        request(&router, "GET", "/api/v1/libraries", Some(&token), None)
            .await
            .1
            .as_array()
            .unwrap()
            .is_empty()
    );
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn cached_artwork_cannot_escape_owned_cache() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let artwork = app.config.data.join("artwork");
    std::fs::create_dir(&artwork).unwrap();
    let outside = root.path().join("private.jpg");
    std::fs::write(&outside, b"not public artwork").unwrap();
    std::os::unix::fs::symlink(&outside, artwork.join(format!("{id}.jpg"))).unwrap();
    assert_eq!(
        request(
            &router,
            "GET",
            &format!("/api/v1/items/{id}/artwork"),
            Some(&token),
            None
        )
        .await
        .0,
        404
    );
    app.shutdown().await;
}

#[tokio::test]
async fn broad_search_cache_keeps_metadata_and_permissions_current_and_falls_back_on_quota() {
    for constrained in [false, true] {
        let root = TempDir::new().unwrap();
        let (app, router, token) = setup(&root).await;
        app.db.call(move|c|{
            let tx=c.transaction()?;
            tx.execute("INSERT INTO libraries(id,name,path,kind) VALUES(1,'Synthetic','/synthetic','movie')",[])?;
            for id in 1..=5000 {
                tx.execute("INSERT INTO items(id,title) VALUES(?,?)",rusqlite::params![id,format!("Movie {id:05}")])?;
                tx.execute("INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,1,?,0,0)",rusqlite::params![id,format!("/synthetic/{id}.mp4")])?;
            }
            tx.commit()?;
            if constrained {c.execute_batch("PRAGMA ovl_query_cache.max_page_count=4")?;}
            Ok(())
        }).await.unwrap();
        let url = "/api/v1/items?q=Movie&offset=4900";
        for _ in 0..3 {
            let (status, items) = request(&router, "GET", url, Some(&token), None).await;
            assert_eq!(status, 200, "constrained={constrained}: {items}");
            let ids: Vec<i64> = items
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_i64().unwrap())
                .collect();
            assert_eq!(
                ids,
                (4901..=5000).collect::<Vec<_>>(),
                "cache must not truncate matches"
            );
        }
        if !constrained {
            app.db
                .call(|c| {
                    assert_eq!(
                        c.query_row("SELECT count(*) FROM ovl_query_cache.entries", [], |r| r
                            .get::<_, i64>(0))?,
                        5000
                    );
                    c.execute("INSERT INTO progress VALUES(1,3,42,0,0)", [])?;
                    Ok(())
                })
                .await
                .unwrap();
            let (_, progress) =
                request(&router, "GET", "/api/v1/items?q=Movie", Some(&token), None).await;
            assert_eq!(
                progress
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|v| v["id"] == 3)
                    .unwrap()["position"],
                42.0
            );
            app.db
                .call(|c| {
                    c.execute(
                        "UPDATE items SET title='Removed from search' WHERE id=1",
                        [],
                    )?;
                    Ok(())
                })
                .await
                .unwrap();
            let (status, items) =
                request(&router, "GET", "/api/v1/items?q=Movie", Some(&token), None).await;
            assert_eq!(status, 200);
            assert_eq!(items[0]["id"], 2);
            // Repopulate after the internal mutation so the external-write
            // assertion exercises invalidation of actual cached membership.
            assert_eq!(
                request(&router, "GET", "/api/v1/items?q=Movie", Some(&token), None)
                    .await
                    .0,
                200
            );
            app.db
                .call(|c| {
                    assert_eq!(
                        c.query_row("SELECT count(*) FROM ovl_query_cache.entries", [], |r| r
                            .get::<_, i64>(0))?,
                        4999
                    );
                    Ok(())
                })
                .await
                .unwrap();
            // External writes occur only on this disposable fixture. They must
            // also invalidate the cache, independently of our TEMP triggers.
            let c = rusqlite::Connection::open(app.config.data.join("library.db")).unwrap();
            c.execute("UPDATE items SET title='Removed externally' WHERE id=2", [])
                .unwrap();
            drop(c);
            let (status, items) =
                request(&router, "GET", "/api/v1/items?q=Movie", Some(&token), None).await;
            assert_eq!(status, 200);
            assert_eq!(items[0]["id"], 3);
            for term in [
                "movie", "MOVIE", "mOvie", "moVie", "movIe", "moviE", "MOvie", "MovIe", "MOvIE",
            ] {
                for _ in 0..2 {
                    assert_eq!(
                        request(
                            &router,
                            "GET",
                            &format!("/api/v1/items?q={term}"),
                            Some(&token),
                            None
                        )
                        .await
                        .0,
                        200
                    );
                }
            }
            app.db
                .call(|c| {
                    assert!(
                        c.query_row("SELECT count(*) FROM ovl_query_cache.queries", [], |r| r
                            .get::<_, i64>(0))?
                            <= 8
                    );
                    assert!(
                        c.query_row("SELECT count(*) FROM ovl_query_cache.entries", [], |r| r
                            .get::<_, i64>(0))?
                            <= 200000
                    );
                    Ok(())
                })
                .await
                .unwrap();
        }
        let (status, created) = request(
            &router,
            "POST",
            "/api/v1/users",
            Some(&token),
            Some(json!({"Name":"cache-viewer","Password":"test-password-123","Libraries":[1]})),
        )
        .await;
        assert_eq!(status, 201);
        let viewer = account(&router, "cache-viewer").await;
        assert!(
            !request(&router, "GET", url, Some(&viewer), None)
                .await
                .1
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            request(
                &router,
                "PUT",
                &format!("/api/v1/users/{}/access", created["id"]),
                Some(&token),
                Some(json!({"Libraries":[]}))
            )
            .await
            .0,
            200
        );
        assert!(
            request(&router, "GET", url, Some(&viewer), None)
                .await
                .1
                .as_array()
                .unwrap()
                .is_empty()
        );
        app.shutdown().await;
    }
}

#[tokio::test]
async fn broad_search_above_cache_cap_preserves_tail_results() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    app.db.call(|c| {
        let tx = c.transaction()?;
        tx.execute("INSERT INTO libraries(id,name,path,kind) VALUES(1,'Synthetic','/synthetic','movie')", [])?;
        tx.execute_batch("WITH RECURSIVE ids(id) AS (VALUES(1) UNION ALL SELECT id+1 FROM ids WHERE id<100005) INSERT INTO items(id,title) SELECT id,printf('Movie %08d',id) FROM ids;
            INSERT INTO media_files(item_id,library_id,path,mtime,size) SELECT id,1,printf('/synthetic/%d.mp4',id),0,0 FROM items;")?;
        tx.commit()?;
        Ok(())
    }).await.unwrap();
    for _ in 0..3 {
        let (status, items) = request(
            &router,
            "GET",
            "/api/v1/items?q=Movie&offset=100000",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{items}");
        let ids: Vec<_> = items
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, (100001..=100005).collect::<Vec<_>>());
    }
    app.db
        .call(|c| {
            assert_eq!(
                c.query_row("SELECT count(*) FROM ovl_query_cache.entries", [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
            assert_eq!(
                c.query_row("SELECT status FROM ovl_query_cache.queries", [], |r| r
                    .get::<_, i64>(0))?,
                2
            );
            Ok(())
        })
        .await
        .unwrap();
    app.shutdown().await;
}

#[test]
fn hdr_hardware_selection_requires_verified_color_metadata_and_opt_in() {
    let mut info: media::Info = serde_json::from_value(json!({"streams":[{
        "codec_type":"video","codec_name":"hevc","color_transfer":"smpte2084",
        "color_primaries":"bt2020","color_space":"bt2020nc","color_range":"tv","pix_fmt":"yuv420p10le",
        "side_data_list":[{"side_data_type":"Mastering display metadata"},{"side_data_type":"Content light level metadata"}]
    }]})).unwrap();
    let b = Playback {
        mode: "transcode".into(),
        ..Default::default()
    };
    assert!(
        !playback::vaapi_hdr_eligible(&info, &b),
        "unchecked frame metadata must not admit hardware"
    );
    info.streams[0].hdr_frame_metadata_checked = true;
    assert!(playback::vaapi_hdr_eligible(&info, &b));
    for changes in [
        json!({"color_transfer":"arib-std-b67"}),
        json!({"color_primaries":""}),
        json!({"color_space":"bt709"}),
        json!({"color_range":"pc"}),
        json!({"color_range":""}),
        json!({"pix_fmt":"yuv420p"}),
        json!({"codec_name":"av1"}),
        json!({"codec_tag_string":"dvh1"}),
        json!({"side_data_list":[]}),
        json!({"side_data_list":[{"side_data_type":"DOVI configuration record"},{"side_data_type":"Mastering display metadata"},{"side_data_type":"Content light level metadata"}]}),
    ] {
        let mut changed = serde_json::to_value(&info).unwrap();
        for (key, value) in changes.as_object().unwrap() {
            changed["streams"][0][key] = value.clone();
        }
        let mut changed: media::Info = serde_json::from_value(changed).unwrap();
        changed.streams[0].hdr_frame_metadata_checked = true;
        assert!(!playback::vaapi_hdr_eligible(&changed, &b));
    }
    assert!(!playback::vaapi_hdr_eligible(
        &info,
        &Playback {
            subtitle: Some(0),
            ..b.clone()
        }
    ));
    assert!(!playback::vaapi_hdr_eligible(
        &info,
        &Playback {
            mode: "remux".into(),
            ..b
        }
    ));
    for accelerator in ["auto", "vaapi"] {
        assert!(ovl_server::hardware::wants_vaapi_hdr(accelerator, "vaapi"));
    }
    for accelerator in ["cpu", "qsv", "nvenc", ""] {
        assert!(!ovl_server::hardware::wants_vaapi_hdr(accelerator, "vaapi"));
    }
    for hdr in ["", "auto", "cpu", "qsv", "nvenc"] {
        assert!(!ovl_server::hardware::wants_vaapi_hdr("auto", hdr));
    }
}

#[test]
fn negotiation_requires_source_pixel_format_support() {
    let mut info:media::Info=serde_json::from_value(json!({"streams":[{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"},{"codec_type":"audio","codec_name":"aac","channels":2}],"format":{"format_name":"mp4"}})).unwrap();
    let mut request:Playback=serde_json::from_value(json!({"Mode":"auto","CanPlayMP4":true,"Capabilities":{"containers":["mp4"],"video_codecs":["h264"],"audio_codecs":["aac"],"hdr":false}})).unwrap();
    assert_eq!(playback::negotiate(&info, &request).0, "direct");
    for format in ["yuv420p10le", "yuv444p", "yuv444p10le", ""] {
        info.streams[0].pix_fmt = format.into();
        assert_eq!(
            playback::negotiate(&info, &request).0,
            "transcode",
            "{format}"
        );
        let mut legacy = request.clone();
        legacy.capabilities = None;
        assert_eq!(
            playback::negotiate(&info, &legacy).0,
            "transcode",
            "legacy {format}"
        );
        legacy.can_play_mp4 = false;
        assert_eq!(
            playback::negotiate(&info, &legacy).0,
            "transcode",
            "legacy remux {format}"
        );
    }
    info.streams[0].pix_fmt = "yuv420p10le".into();
    request
        .capabilities
        .as_mut()
        .unwrap()
        .video_pixel_formats
        .insert("h264".into(), vec!["yuv420p10le".into()]);
    assert_eq!(playback::negotiate(&info, &request).0, "direct");
    info.format.format_name = "matroska".into();
    assert_eq!(playback::negotiate(&info, &request).0, "remux");
    request
        .capabilities
        .as_mut()
        .unwrap()
        .video_pixel_formats
        .insert("h264".into(), vec![]);
    assert_eq!(playback::negotiate(&info, &request).0, "transcode");
    info.streams[0].pix_fmt.clear();
    request
        .capabilities
        .as_mut()
        .unwrap()
        .video_pixel_formats
        .insert("h264".into(), vec![String::new()]);
    assert_eq!(playback::negotiate(&info, &request).0, "transcode");
}

#[test]
fn automatic_video_copy_checks_source_profiles_and_levels() {
    let mut info: media::Info = serde_json::from_value(json!({"streams":[
        {"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p","profile":"High","level":41}
    ], "format":{"format_name":"mp4"}}))
    .unwrap();
    let mut request: Playback = serde_json::from_value(json!({"Mode":"auto","Capabilities":{
        "containers":["mp4"],"video_codecs":["h264"],"audio_codecs":[],
        "source_video_profiles":{"h264":["High"]},"source_video_levels":{"h264":[41]}
    }}))
    .unwrap();
    assert_eq!(playback::negotiate(&info, &request).0, "direct");
    info.format.format_name = "matroska".into();
    assert_eq!(playback::negotiate(&info, &request).0, "remux");
    for (profile, level) in [
        ("Main", Some(41)),
        ("", Some(41)),
        ("High", Some(42)),
        ("High", Some(-99)),
        ("High", None),
    ] {
        info.streams[0].profile = profile.into();
        info.streams[0].level = level;
        assert_eq!(playback::negotiate(&info, &request).0, "transcode");
    }
    let caps = request.capabilities.as_mut().unwrap();
    caps.source_video_profiles.clear();
    caps.source_video_levels.clear();
    assert_eq!(playback::negotiate(&info, &request).0, "remux");
}

// Original synthetic PGS display sets: a white rectangle from 1s through 3s.
// No media or subtitle artwork is copied from an external source.
fn bitmap_fixture(x: u16, y: u16) -> Vec<u8> {
    fn segment(out: &mut Vec<u8>, second: u32, kind: u8, payload: &[u8]) {
        out.extend(b"PG");
        out.extend((second * 90_000).to_be_bytes());
        out.extend(0_u32.to_be_bytes());
        out.push(kind);
        out.extend(u16::try_from(payload.len()).unwrap().to_be_bytes());
        out.extend(payload);
    }
    fn composition(number: u16, state: u8, position: Option<(u16, u16)>) -> Vec<u8> {
        let mut bytes = vec![];
        bytes.extend(1280_u16.to_be_bytes());
        bytes.extend(720_u16.to_be_bytes());
        bytes.push(0x10);
        bytes.extend(number.to_be_bytes());
        bytes.extend([state, 0, 0, u8::from(position.is_some())]);
        if let Some((x, y)) = position {
            bytes.extend([0, 0, 0, 0]);
            bytes.extend(x.to_be_bytes());
            bytes.extend(y.to_be_bytes());
        }
        bytes
    }
    let mut out = vec![];
    segment(&mut out, 1, 0x16, &composition(0, 0x80, Some((x, y))));
    let mut window = vec![1, 0];
    for value in [x, y, 160, 40] {
        window.extend(value.to_be_bytes());
    }
    segment(&mut out, 1, 0x17, &window);
    segment(
        &mut out,
        1,
        0x14,
        &[
            0, 0, 0, 16, 128, 128, 0, 1, 235, 128, 128, 255, 2, 235, 128, 128, 128,
        ],
    );
    let mut rle = vec![];
    for _ in 0..40 {
        rle.extend([1; 80]);
        rle.extend([2; 80]);
        rle.extend([0, 0]);
    }
    let mut object = vec![0, 0, 0, 0xc0];
    let length = u32::try_from(rle.len() + 4).unwrap().to_be_bytes();
    object.extend(&length[1..]);
    object.extend(160_u16.to_be_bytes());
    object.extend(40_u16.to_be_bytes());
    object.extend(rle);
    segment(&mut out, 1, 0x15, &object);
    segment(&mut out, 1, 0x80, &[]);
    segment(&mut out, 3, 0x16, &composition(1, 0, None));
    segment(&mut out, 3, 0x80, &[]);
    out
}

#[tokio::test]
#[ignore = "generated bitmap matrix requires PGS/DVD/DVB/XSUB, overlay, libx264/libx265 and tone mapping; software acceptance"]
async fn real_bitmap_subtitles_select_seek_clear_and_scale() {
    for hdr in [false, true] {
        let root = TempDir::new().unwrap();
        let (app, router, token) = setup_retained(&root).await;
        let item = add_media(&app, root.path()).await;
        let first = root.path().join("first.sup");
        let second = root.path().join("second.sup");
        std::fs::write(&first, bitmap_fixture(200, 560)).unwrap();
        std::fs::write(&second, bitmap_fixture(800, 100)).unwrap();
        let path = root.path().join("media/bitmap.mkv");
        let mut args: Vec<String> = [
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:size=1280x720:rate=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-itsoffset",
            "1",
            "-i",
            first.to_str().unwrap(),
            "-itsoffset",
            "1",
            "-i",
            second.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:s",
            "-map",
            "3:s",
            "-t",
            "5",
            "-c:v",
            if hdr { "libx265" } else { "libx264" },
            "-preset",
            "ultrafast",
            "-threads",
            "2",
            "-g",
            "12",
            "-c:a",
            "aac",
            "-c:s",
            "copy",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        if hdr {
            args.extend(
                [
                    "-pix_fmt",
                    "yuv420p10le",
                    "-x265-params",
                    "pools=1:frame-threads=1:log-level=error",
                    "-color_trc",
                    "smpte2084",
                    "-color_primaries",
                    "bt2020",
                    "-colorspace",
                    "bt2020nc",
                ]
                .into_iter()
                .map(str::to_owned),
            );
        }
        args.push(path.to_string_lossy().into_owned());
        media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(30),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let source_path = path;
        for (codec, extension, expected_codec) in [
            ("copy", "mkv", "hdmv_pgs_subtitle"),
            ("dvdsub", "mkv", "dvd_subtitle"),
            // DVD-style MPEG program stream: MPEG-2 video, AC-3 and dvd_subtitle.
            ("dvdsub", "vob", "dvd_subtitle"),
            ("dvbsub", "ts", "dvb_subtitle"),
            ("xsub", "avi", "xsub"),
        ] {
            if hdr && (codec == "xsub" || extension == "vob") {
                continue;
            }
            let path = if codec == "copy" {
                source_path.clone()
            } else {
                let output = root
                    .path()
                    .join("media")
                    .join(format!("{codec}.{extension}"));
                let mut args: Vec<String> = [
                    "-nostdin",
                    "-v",
                    "error",
                    "-fix_sub_duration",
                    "-i",
                    source_path.to_str().unwrap(),
                    "-map",
                    "0",
                    "-c",
                    "copy",
                    "-c:s",
                    codec,
                ]
                .into_iter()
                .map(str::to_owned)
                .collect();
                if codec == "xsub" {
                    args.extend(["-bsf:v".into(), "h264_mp4toannexb".into()]);
                }
                if extension == "vob" {
                    args.extend(
                        [
                            "-c:v",
                            "mpeg2video",
                            "-g",
                            "12",
                            "-b:v",
                            "4M",
                            "-c:a",
                            "ac3",
                            "-f",
                            "vob",
                        ]
                        .into_iter()
                        .map(str::to_owned),
                    );
                }
                args.push(output.to_string_lossy().into_owned());
                media::process(
                    &app,
                    "ffmpeg",
                    args,
                    None,
                    Duration::from_secs(30),
                    1024,
                    app.cancel.child_token(),
                )
                .await
                .unwrap();
                output
            };
            if codec == "xsub" {
                let args = [
                    "-v",
                    "error",
                    "-select_streams",
                    "s:0",
                    "-show_frames",
                    "-of",
                    "json",
                    path.to_str().unwrap(),
                ]
                .into_iter()
                .map(str::to_owned)
                .collect();
                let decoded = media::process(
                    &app,
                    "ffprobe",
                    args,
                    None,
                    Duration::from_secs(15),
                    1 << 20,
                    app.cancel.child_token(),
                )
                .await
                .unwrap();
                let decoded: serde_json::Value = serde_json::from_slice(&decoded).unwrap();
                let frame = &decoded["frames"][0];
                let pts = frame["pts_time"].as_str().unwrap().parse::<f64>().unwrap();
                let from = pts + frame["start_display_time"].as_f64().unwrap() / 1000.0;
                let to = pts + frame["end_display_time"].as_f64().unwrap() / 1000.0;
                assert!(
                    (from - 1.0).abs() < 0.15 && (to - 3.0).abs() < 0.15,
                    "XSUB decoded interval {from}..{to}"
                );
            }
            // Check the converted source's cue timeline and native alpha semantics
            // independently before exercising the application's seek/scaling path.
            for track in [0, 1] {
                for (at, visible) in [(0.25, false), (1.5, true), (3.5, false)] {
                    let graph = format!(
                        "[0:v:0][{}:s:{track}]overlay=eof_action=pass:repeatlast=0[v]",
                        // A second program-stream input shows DVD cues from its
                        // start, so stream-based fixtures composite one input.
                        if codec == "dvbsub" || extension == "vob" {
                            0
                        } else {
                            1
                        }
                    );
                    let mut args: Vec<String> = [
                        "-v",
                        "error",
                        "-i",
                        path.to_str().unwrap(),
                        "-filter_complex",
                        &graph,
                        "-map",
                        "[v]",
                        "-ss",
                        &at.to_string(),
                        "-frames:v",
                        "1",
                        "-pix_fmt",
                        "gray",
                        "-f",
                        "rawvideo",
                        "pipe:1",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                    if codec != "dvbsub" && extension != "vob" {
                        args.splice(4..4, ["-i".into(), path.to_string_lossy().into_owned()]);
                    }
                    let pixels = media::process(
                        &app,
                        "ffmpeg",
                        args,
                        None,
                        Duration::from_secs(15),
                        1 << 20,
                        app.cancel.child_token(),
                    )
                    .await
                    .unwrap();
                    assert_eq!(pixels.len(), 1280 * 720);
                    let (x, y) = if track == 0 { (240, 580) } else { (840, 120) };
                    let white = pixels[y * 1280 + x];
                    let alpha = pixels[y * 1280 + x + 80];
                    assert!(
                        if visible { white > 220 } else { white < 20 },
                        "native {codec} t{at} opaque {white}"
                    );
                    assert!(
                        if !visible {
                            alpha < 20
                        } else if codec == "xsub" {
                            alpha > 220
                        } else {
                            (90..=160).contains(&alpha)
                        },
                        "native {codec} t{at} alpha {alpha}"
                    );
                }
            }
            let saved = path.to_string_lossy().into_owned();
            app.db
                .call(move |c| {
                    c.execute(
                        "UPDATE media_files SET path=? WHERE item_id=?",
                        rusqlite::params![saved, item],
                    )?;
                    Ok(())
                })
                .await
                .unwrap();
            let info = media::inspect(&app, &path).await.unwrap();
            assert_eq!(info.hdr(), hdr);
            assert_eq!(info.tracks("subtitle").len(), 2);
            assert!(
                info.tracks("subtitle")
                    .iter()
                    .all(|t| t.codec_name == expected_codec)
            );
            assert_eq!(
                request(
                    &router,
                    "POST",
                    &format!("/api/v1/items/{item}/playback"),
                    Some(&token),
                    Some(json!({"Mode":"auto","Subtitle":2}))
                )
                .await
                .0,
                400
            );
            assert!(app.streams.lock().await.is_empty());
            let mut cases = vec![
                (0.0, true, false),
                (1.5, true, false),
                (2.5, true, false),
                (3.5, true, false),
                (0.0, false, false),
            ];
            if expected_codec == "hdmv_pgs_subtitle" {
                cases.push((1.53, true, true));
            }
            for subtitle in [0, 1] {
                for &(start, adaptive, level_31) in &cases {
                    let mut body = json!({"Mode":"auto","Subtitle":subtitle,"Start":start,"Adaptive":adaptive});
                    if level_31 {
                        body["Capabilities"] = json!({
                            "containers":[], "video_codecs":["h264"], "audio_codecs":["aac"],
                            "generated_h264_level":31,
                        });
                    }
                    let (status, session) = request(
                        &router,
                        "POST",
                        &format!("/api/v1/items/{item}/playback"),
                        Some(&token),
                        Some(body),
                    )
                    .await;
                    assert_eq!(status, 201, "{session}");
                    assert_eq!(session["mode"], "transcode");
                    let id = session["id"].as_str().unwrap();
                    let (status, master) = request(
                        &router,
                        "GET",
                        session["url"].as_str().unwrap(),
                        Some(&token),
                        None,
                    )
                    .await;
                    assert_eq!(status, 200, "{master}");
                    assert_eq!(
                        master["text"].as_str().unwrap().contains("v1.m3u8"),
                        adaptive
                    );
                    let stream = app.streams.lock().await.get(id).unwrap().clone();
                    tokio::time::timeout(Duration::from_secs(30), async {
                        while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    })
                    .await
                    .unwrap();
                    let failure = stream.error.lock().await.clone();
                    assert!(failure.is_none(), "{failure:?}");
                    let samples: Vec<(f64, bool)> = if start == 0.0 {
                        vec![(0.25, false), (1.5, true), (3.5, false)]
                    } else if start < 3.0 {
                        vec![(0.25, true), (3.5 - start, false)]
                    } else {
                        vec![(0.25, false)]
                    };
                    for (variant, width, height) in [(0, 1280, 720), (1, 852, 480)]
                        .into_iter()
                        .take(if adaptive { 2 } else { 1 })
                    {
                        let output = stream.dir.join(format!("v{variant}.m3u8"));
                        let converted = media::inspect(&app, &output).await.unwrap();
                        assert_eq!(converted.video().unwrap().pix_fmt, "yuv420p");
                        if level_31 {
                            assert_eq!(session["start"], start);
                            assert_eq!(converted.video().unwrap().level, Some(31));
                        }
                        if hdr {
                            assert!(!converted.hdr());
                            assert_eq!(converted.video().unwrap().color_transfer, "bt709");
                        }
                        for (at, visible) in &samples {
                            let args = [
                                "-v",
                                "error",
                                "-i",
                                output.to_str().unwrap(),
                                "-ss",
                                &at.to_string(),
                                "-frames:v",
                                "1",
                                "-pix_fmt",
                                "gray",
                                "-f",
                                "rawvideo",
                                "pipe:1",
                            ]
                            .into_iter()
                            .map(str::to_owned)
                            .collect();
                            let pixels = media::process(
                                &app,
                                "ffmpeg",
                                args,
                                None,
                                Duration::from_secs(15),
                                1 << 20,
                                app.cancel.child_token(),
                            )
                            .await
                            .unwrap();
                            assert_eq!(pixels.len(), width * height);
                            for (index, (x, y)) in [(240, 580), (840, 120)].into_iter().enumerate()
                            {
                                let x = x * width / 1280;
                                let y = y * height / 720;
                                let value = pixels[y * width + x];
                                let translucent = pixels[y * width + x + 80 * width / 1280];
                                let present = *visible && index == subtitle;
                                assert!(
                                    if present {
                                        if codec == "xsub" {
                                            translucent > 220
                                        } else {
                                            (90..=160).contains(&translucent)
                                        }
                                    } else {
                                        translucent < 20
                                    },
                                    "codec {codec}, HDR {hdr}, track {subtitle}, start {start}, sample {at}, alpha pixel {translucent}"
                                );
                                let white = *visible && index == subtitle;
                                assert!(
                                    if white { value > 220 } else { value < 20 },
                                    "codec {codec}, track {subtitle}, start {start}, t {at}, variant {variant}, region {index}, pixel {value}"
                                );
                            }
                        }
                        let args = [
                            "-v",
                            "error",
                            "-i",
                            output.to_str().unwrap(),
                            "-map",
                            "0:a:0",
                            "-t",
                            "0.25",
                            "-ac",
                            "1",
                            "-ar",
                            "48000",
                            "-f",
                            "f32le",
                            "pipe:1",
                        ]
                        .into_iter()
                        .map(str::to_owned)
                        .collect();
                        let audio = media::process(
                            &app,
                            "ffmpeg",
                            args,
                            None,
                            Duration::from_secs(15),
                            1 << 20,
                            app.cancel.child_token(),
                        )
                        .await
                        .unwrap();
                        let samples = audio
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_le_bytes(*b))
                            .collect::<Vec<_>>();
                        assert!(samples.len() > 8000);
                        let power = samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>()
                            / samples.len() as f64;
                        assert!(power > 0.001 && power < 0.1, "audio power {power}");
                    }
                    assert_eq!(
                        request(
                            &router,
                            "DELETE",
                            &format!("/api/v1/playback/{id}"),
                            Some(&token),
                            None
                        )
                        .await
                        .0,
                        200
                    );
                    assert!(!stream.dir.exists());
                }
            }
        }
        app.shutdown().await;
    }
}

#[tokio::test]
#[ignore = "original embedded-font ASS corpus requires FFmpeg libass/libx264; software acceptance"]
async fn real_styled_subtitles_preserve_embedded_font_and_seek_timing() {
    for source_offset in [0, 5] {
        let root = TempDir::new().unwrap();
        let (app, router, token) = setup_retained(&root).await;
        let item = add_media(&app, root.path()).await;
        let font = root.path().join("font.ttf");
        std::fs::write(&font, include_bytes!("fixtures/OVLFixtureBars.ttf")).unwrap();
        let mut inputs = vec![];
        for (index, (x, y)) in [(80, 60), (400, 180)].into_iter().enumerate() {
            let file = root.path().join(format!("track{index}.ass"));
            let script = format!(
                "[Script Info]\nScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,OVLFixtureBars,100,&H000000FF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{{\\an7\\pos({x},{y})}}X\n"
            );
            std::fs::write(&file, script).unwrap();
            inputs.push(file);
        }
        let path = root.path().join("media/styled.mkv");
        let mut args: Vec<String> = [
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:size=640x360:rate=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000,volume='if(between(t,1,3),1,0)':eval=frame",
            "-i",
            inputs[0].to_str().unwrap(),
            "-i",
            inputs[1].to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:s",
            "-map",
            "3:s",
            "-t",
            "5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "2",
            "-c:a",
            "aac",
            "-c:s",
            "ass",
            "-attach",
            font.to_str().unwrap(),
            "-metadata:s:t:0",
            "mimetype=application/x-truetype-font",
            "-metadata:s:t:0",
            "filename=OVLFixtureBars.ttf",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        if source_offset != 0 {
            args.extend(["-output_ts_offset".into(), source_offset.to_string()]);
        }
        args.push(path.to_string_lossy().into_owned());
        media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(30),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let saved = path.to_string_lossy().into_owned();
        app.db
            .call(move |c| {
                c.execute(
                    "UPDATE media_files SET path=? WHERE item_id=?",
                    rusqlite::params![saved, item],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        // A fontless control must not accidentally satisfy the distinctive glyph geometry.
        let fontless = root.path().join("fontless.mkv");
        let args = [
            "-nostdin",
            "-v",
            "error",
            "-i",
            path.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "0:a",
            "-map",
            "0:s",
            "-c",
            "copy",
            fontless.to_str().unwrap(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(15),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let args = [
            "-v",
            "error",
            "-i",
            fontless.to_str().unwrap(),
            "-vf",
            "subtitles=filename=fontless.mkv:si=0",
            "-ss",
            "1.5",
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let control = media::process(
            &app,
            "ffmpeg",
            args,
            Some(root.path().to_path_buf()),
            Duration::from_secs(15),
            1 << 20,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        assert_eq!(control.len(), 640 * 360 * 3);
        let red = |x: usize| {
            let p = (90 * 640 + x) * 3;
            control[p] > 180 && control[p + 1] < 70 && control[p + 2] < 70
        };
        assert!(
            !(red(90) && !red(130) && red(170)),
            "fontless fallback unexpectedly matches original bars"
        );
        let info = media::inspect(&app, &path).await.unwrap();
        let (status, probe) = request(
            &router,
            "GET",
            &format!("/api/v1/items/{item}/probe"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{probe}");
        let origin = probe["format"]["start_time"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!(
            (origin - f64::from(source_offset)).abs() < 0.05,
            "reported origin {origin}"
        );
        assert_eq!(info.tracks("subtitle").len(), 2);
        assert_eq!(info.tracks("attachment").len(), 1);
        assert!(
            info.tracks("subtitle")
                .iter()
                .all(|t| t.codec_name == "ass")
        );
        for subtitle in [0, 1] {
            for (start, level_31) in [(0.0, false), (1.5, false), (3.5, false), (1.53, true)] {
                let mut body = json!({"Mode":"auto","Subtitle":subtitle,"Start":start});
                if level_31 {
                    body["Capabilities"] = json!({
                        "containers":[], "video_codecs":["h264"], "audio_codecs":["aac"],
                        "generated_h264_level":31,
                    });
                }
                let (status, session) = request(
                    &router,
                    "POST",
                    &format!("/api/v1/items/{item}/playback"),
                    Some(&token),
                    Some(body),
                )
                .await;
                assert_eq!(status, 201, "{session}");
                let id = session["id"].as_str().unwrap();
                let (status, master) = request(
                    &router,
                    "GET",
                    session["url"].as_str().unwrap(),
                    Some(&token),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{master}");
                let stream = app.streams.lock().await.get(id).unwrap().clone();
                tokio::time::timeout(Duration::from_secs(30), async {
                    while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                })
                .await
                .unwrap();
                let failure = stream.error.lock().await.clone();
                assert!(failure.is_none(), "{failure:?}");
                let samples = if start == 0.0 {
                    vec![(0.25, false), (1.5, true), (3.5, false)]
                } else if start < 3.0 {
                    vec![(0.25, true), (3.25 - start, false)]
                } else {
                    vec![(0.25, false)]
                };
                let output = stream.dir.join("v0.m3u8");
                if level_31 {
                    let converted = media::inspect(&app, &output).await.unwrap();
                    assert_eq!(converted.video().unwrap().level, Some(31));
                    assert_eq!(session["start"], start);
                }
                for (at, visible) in samples {
                    let args = [
                        "-v",
                        "error",
                        "-i",
                        output.to_str().unwrap(),
                        "-ss",
                        &at.to_string(),
                        "-frames:v",
                        "1",
                        "-pix_fmt",
                        "rgb24",
                        "-f",
                        "rawvideo",
                        "pipe:1",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                    let rgb = media::process(
                        &app,
                        "ffmpeg",
                        args,
                        None,
                        Duration::from_secs(15),
                        1 << 20,
                        app.cancel.child_token(),
                    )
                    .await
                    .unwrap();
                    assert_eq!(rgb.len(), 640 * 360 * 3);
                    let args = [
                        "-v",
                        "error",
                        "-i",
                        output.to_str().unwrap(),
                        "-ss",
                        &at.to_string(),
                        "-map",
                        "0:a:0",
                        "-t",
                        "0.15",
                        "-ac",
                        "1",
                        "-ar",
                        "48000",
                        "-f",
                        "f32le",
                        "pipe:1",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                    let audio = media::process(
                        &app,
                        "ffmpeg",
                        args,
                        None,
                        Duration::from_secs(15),
                        1 << 20,
                        app.cancel.child_token(),
                    )
                    .await
                    .unwrap();
                    let samples = audio.as_chunks::<4>().0;
                    assert!(samples.len() > 6000);
                    let power = samples
                        .iter()
                        .map(|b| f64::from(f32::from_le_bytes(*b)).powi(2))
                        .sum::<f64>()
                        / samples.len() as f64;
                    assert!(
                        if visible {
                            power > 0.001 && power < 0.1
                        } else {
                            power < 0.00001
                        },
                        "audio timing at start {start}, sample {at}, power {power}"
                    );
                    for (index, (x, y)) in [(80, 60), (400, 180)].into_iter().enumerate() {
                        for (dx, colored) in [(10, true), (50, false), (90, true)] {
                            let p = ((y + 30) * 640 + x + dx) * 3;
                            let pixel = &rgb[p..p + 3];
                            let red = visible && index == subtitle && colored;
                            assert!(
                                if red {
                                    pixel[0] > 180 && pixel[1] < 70 && pixel[2] < 70
                                } else {
                                    pixel.iter().all(|v| *v < 20)
                                },
                                "track {subtitle}, start {start}, sample {at}, region {index}, dx {dx}, RGB {pixel:?}"
                            );
                        }
                    }
                }
                assert_eq!(
                    request(
                        &router,
                        "DELETE",
                        &format!("/api/v1/playback/{id}"),
                        Some(&token),
                        None
                    )
                    .await
                    .0,
                    200
                );
                assert!(!stream.dir.exists());
            }
        }
        app.shutdown().await;
    }
}

#[test]
fn negotiation_respects_audio_channel_limits_and_unknown_sources() {
    let mut info: media::Info = serde_json::from_value(json!({"streams":[
        {"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"},
        {"codec_type":"audio","codec_name":"aac","channels":6},
        {"codec_type":"audio","codec_name":"aac","channels":2}
    ],"format":{"format_name":"mp4"}}))
    .unwrap();
    let mut b: Playback = serde_json::from_value(json!({"Mode":"auto","CanPlayMP4":true,
        "Capabilities":{"containers":["mp4"],"video_codecs":["h264"],"audio_codecs":["aac"],"hdr":false}})).unwrap();
    for channels in [0, 1, 2, 6, 8] {
        info.streams[1].channels = channels;
        for limit in [None, Some(1), Some(2), Some(6), Some(8)] {
            b.capabilities.as_mut().unwrap().max_audio_channels = limit;
            let expected = if channels > 0 && channels <= u32::from(limit.unwrap_or(2)) {
                "direct"
            } else {
                "remux"
            };
            assert_eq!(
                playback::negotiate(&info, &b).0,
                expected,
                "source {channels}, limit {limit:?}"
            );
        }
        let mut legacy = b.clone();
        legacy.capabilities = None;
        assert_eq!(
            playback::negotiate(&info, &legacy).0,
            if (1..=2).contains(&channels) {
                "direct"
            } else {
                "remux"
            }
        );
    }
    info.streams[1].channels = 2;
    for (source, limit, mode) in [
        ("", None, "direct"),
        ("", Some(48_000), "remux"),
        ("48000", Some(48_000), "direct"),
        ("48001", Some(48_000), "remux"),
        ("8000", Some(8_000), "direct"),
        ("384000", Some(384_000), "direct"),
    ] {
        info.streams[1].sample_rate = source.into();
        b.capabilities.as_mut().unwrap().max_audio_sample_rate = limit;
        assert_eq!(
            playback::negotiate(&info, &b).0,
            mode,
            "{source}, {limit:?}"
        );
    }
    b.capabilities.as_mut().unwrap().max_audio_sample_rate = None;
    b.capabilities.as_mut().unwrap().max_audio_channels = Some(6);
    info.streams[1].channels = 6;
    for (source, allowed, expected) in [
        ("5.1(side)", vec!["5.1(side)"], "direct"),
        ("5.1", vec!["5.1(side)"], "remux"),
        ("", vec!["5.1(side)"], "remux"),
        ("unknown", vec!["unknown"], "remux"),
        ("5.1", vec![], "remux"),
    ] {
        info.streams[1].channel_layout = source.into();
        b.capabilities.as_mut().unwrap().source_audio_layouts =
            Some(allowed.into_iter().map(str::to_owned).collect());
        assert_eq!(playback::negotiate(&info, &b).0, expected);
    }
    b.capabilities.as_mut().unwrap().source_audio_layouts = None;
    for (profile, profiles, expected) in [
        ("LC", json!({"aac":["LC"]}), "direct"),
        ("HE-AAC", json!({"aac":["LC"]}), "remux"),
        ("", json!({"aac":["LC"]}), "remux"),
        ("unknown", json!({"aac":["unknown"]}), "remux"),
        ("LC", json!({"aac":[]}), "remux"),
        ("LC", json!({"ac3":[]}), "direct"),
    ] {
        info.streams[1].profile = profile.into();
        b.capabilities.as_mut().unwrap().source_audio_profiles =
            serde_json::from_value(profiles).unwrap();
        assert_eq!(playback::negotiate(&info, &b).0, expected);
    }
    b.capabilities.as_mut().unwrap().max_audio_sample_rate = Some(8_000);
    let args = playback::encoding_args(
        std::path::Path::new("fixture.mp4"),
        &b,
        &info,
        &playback::ladder(320, 180, false),
    );
    assert!(args.windows(2).any(|pair| pair == ["-ar", "8000"]));
    b.audio = 1;
    assert_eq!(
        playback::negotiate(&info, &b).0,
        "remux",
        "secondary track must be selected by conversion"
    );
    b.audio = 0;
    info.streams.truncate(1);
    assert_eq!(
        playback::negotiate(&info, &b).0,
        "direct",
        "silent video needs no audio conversion"
    );
    let null: Playback = serde_json::from_value(json!({"Capabilities":{"containers":[],"video_codecs":[],"audio_codecs":[],"hdr":false,"max_audio_channels":null}})).unwrap();
    assert_eq!(null.capabilities.unwrap().max_audio_channels, None);
}

#[tokio::test]
async fn invalid_audio_channel_reports_fail_before_probe_or_allocation() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    // The source is deliberately not valid media: probing would fail with 502.
    for limit in [
        json!(0),
        json!(9),
        json!(256),
        json!(-1),
        json!(1.5),
        json!("2"),
    ] {
        for mode in ["auto", "direct", "remux", "transcode"] {
            let (status,body)=request(&router,"POST",&format!("/api/v1/items/{item}/playback"),Some(&token),
                Some(json!({"Mode":mode,"Capabilities":{"containers":["mp4"],"video_codecs":["h264"],"audio_codecs":["aac"],"hdr":false,"max_audio_channels":limit}}))).await;
            assert_eq!(status, 400, "{mode}, {limit}: {body}");
            assert!(app.streams.lock().await.is_empty());
        }
    }
    for invalid in [
        json!({"aac":[" "]}),
        json!({" ":["LC"]}),
        json!({"aac":vec!["LC"; 33]}),
        json!({"aac":["x".repeat(65)]}),
    ] {
        let (status, _) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"auto","Capabilities":{
                "containers":["mp4"], "video_codecs":["h264"], "audio_codecs":["aac"],
                "source_audio_profiles":invalid,
            }})),
        )
        .await;
        assert_eq!(status, 400, "{invalid}");
        assert!(app.streams.lock().await.is_empty());
    }
    for levels in [
        json!({"h264":[-1]}),
        json!({"h264":[65536]}),
        json!({"h264":vec![41; 33]}),
    ] {
        let (status, _) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"auto","Capabilities":{
                "containers":["mp4"], "video_codecs":["h264"], "audio_codecs":["aac"],
                "source_video_levels":levels,
            }})),
        )
        .await;
        assert_eq!(status, 400, "{levels}");
        assert!(app.streams.lock().await.is_empty());
    }
    for (rate, expected) in [(7999, 400), (8000, 200), (384000, 200), (384001, 400)] {
        let (status, body) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(
                json!({"Mode":"direct","Capabilities":{"containers":["mp4"],"video_codecs":["h264"],
                "audio_codecs":["aac"],"hdr":false,"max_audio_sample_rate":rate}}),
            ),
        )
        .await;
        assert_eq!(status, expected, "{rate}: {body}");
    }
    let temporary = app.config.data.join("transcodes");
    assert!(!temporary.exists() || std::fs::read_dir(temporary).unwrap().count() == 0);
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg AAC 5.1 encode/decode and libx264; decoded channel-tone software acceptance"]
async fn real_surround_audio_negotiates_and_downmixes_selected_channels() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = root.path().join("media/Example.S01E01.mp4");
    let args=["-nostdin","-v","error","-y","-f","lavfi","-i","testsrc2=size=320x180:rate=12",
        "-f","lavfi","-i","aevalsrc=0.08*sin(2*PI*400*t)|0.08*sin(2*PI*600*t)|0.08*sin(2*PI*800*t)|0.08*sin(2*PI*80*t)|0.08*sin(2*PI*1000*t)|0.08*sin(2*PI*1200*t):s=48000:c=5.1",
        "-f","lavfi","-i","aevalsrc=0.08*sin(2*PI*1600*t)|0.08*sin(2*PI*1800*t):s=48000:c=stereo",
        "-map","0:v:0","-map","1:a:0","-map","2:a:0","-t","3","-c:v","libx264","-threads","2","-g","12","-pix_fmt","yuv420p",
        "-c:a","aac","-b:a:0","384k","-b:a:1","128k",path.to_str().unwrap()].into_iter().map(str::to_owned).collect();
    media::process(
        &app,
        "ffmpeg",
        args,
        None,
        Duration::from_secs(30),
        1024,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    let (status, probe) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{item}/probe"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{probe}");
    let info: media::Info = serde_json::from_value(probe).unwrap();
    assert_eq!(
        info.tracks("audio")
            .iter()
            .map(|a| a.channels)
            .collect::<Vec<_>>(),
        vec![6, 2]
    );
    // The source is valid H.264/AAC, but these clients cannot decode the
    // conversion that automatic mode would otherwise allocate.
    for (video, formats, audio, expected) in [
        (json!([]), json!({}), json!(["aac"]), "H.264"),
        (json!(["h264"]), json!({"h264":[]}), json!(["aac"]), "H.264"),
        (json!(["h264"]), json!({}), json!(["opus"]), "AAC"),
    ] {
        let (status, body) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(
                json!({"Mode":"auto","Capabilities":{"containers":[],"video_codecs":video,
                "video_pixel_formats":formats,"audio_codecs":audio,"hdr":false}}),
            ),
        )
        .await;
        assert_eq!(status, 422, "{body}");
        assert!(body.to_string().contains(expected), "{body}");
        assert!(app.streams.lock().await.is_empty());
    }
    // Mono and stereo conversion, legacy default, explicit six-channel direct,
    // secondary-track selection and a seeked full-video conversion.
    for (limit, audio, mode, start, expected) in [
        (Some(2), 0, "auto", 0.0, "remux"),
        (Some(1), 0, "auto", 0.0, "remux"),
        (None, 0, "auto", 0.0, "remux"),
        (Some(6), 0, "auto", 0.0, "direct"),
        (Some(2), 1, "auto", 0.0, "remux"),
        (Some(2), 0, "transcode", 1.5, "transcode"),
    ] {
        let (status,session)=request(&router,"POST",&format!("/api/v1/items/{item}/playback"),Some(&token),
            Some(json!({"Mode":mode,"Audio":audio,"Start":start,"Capabilities":{"containers":["mov","mp4","m4a","3gp","3g2","mj2"],"video_codecs":["h264"],"audio_codecs":["aac"],"hdr":false,"max_audio_channels":limit}}))).await;
        assert!(status == 200 || status == 201, "{session}");
        assert_eq!(session["mode"], expected, "{session}");
        if expected == "direct" {
            continue;
        }
        let id = session["id"].as_str().unwrap();
        let (status, master) = request(
            &router,
            "GET",
            session["url"].as_str().unwrap(),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{master}");
        let output = app.config.data.join("transcodes").join(id).join("v0.m3u8");
        let converted = media::inspect(&app, &output).await.unwrap();
        let channels = limit.unwrap_or(2).min(2) as usize;
        assert_eq!(converted.tracks("audio")[0].channels, channels as u32);
        assert_eq!(converted.tracks("audio")[0].codec_name, "aac");
        let args = [
            "-v",
            "error",
            "-i",
            output.to_str().unwrap(),
            "-ss",
            "0.25",
            "-map",
            "0:a:0",
            "-t",
            "0.5",
            "-ar",
            "48000",
            "-f",
            "f32le",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let pcm = media::process(
            &app,
            "ffmpeg",
            args,
            None,
            Duration::from_secs(15),
            1 << 20,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let samples: Vec<f64> = pcm
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f64::from(f32::from_le_bytes(*b)))
            .collect();
        assert!(samples.len() >= 23_000 * channels);
        assert!(
            samples.iter().all(|s| s.is_finite() && s.abs() < 0.98),
            "nonfinite or clipped audio"
        );
        let amplitude = |channel: usize, hz: f64| {
            let signal: Vec<_> = samples
                .iter()
                .skip(channel)
                .step_by(channels)
                .copied()
                .collect();
            let mut re = 0.0;
            let mut im = 0.0;
            for (n, sample) in signal.iter().enumerate() {
                let phase = std::f64::consts::TAU * hz * n as f64 / 48000.0;
                re += sample * phase.cos();
                im += sample * phase.sin();
            }
            2.0 * re.hypot(im) / signal.len() as f64
        };
        if audio == 1 {
            assert!(
                amplitude(0, 1600.0) > 0.04 && amplitude(1, 1800.0) > 0.04,
                "wrong secondary track"
            );
            assert!(
                amplitude(0, 400.0) < 0.002 && amplitude(1, 600.0) < 0.002,
                "primary track leaked"
            );
            assert!(
                amplitude(0, 1800.0) < 0.002 && amplitude(1, 1600.0) < 0.002,
                "secondary channel swap/leak"
            );
        } else {
            for hz in [400.0, 600.0, 800.0, 1000.0, 1200.0] {
                assert!(
                    (0..channels).map(|c| amplitude(c, hz)).fold(0.0, f64::max) > 0.008,
                    "lost {hz}Hz channel, cap {limit:?}"
                );
            }
            if channels == 2 {
                for hz in [400.0, 1000.0] {
                    assert!(
                        amplitude(0, hz) > 4.0 * amplitude(1, hz),
                        "left channel {hz} misrouted"
                    );
                }
                for hz in [600.0, 1200.0] {
                    assert!(
                        amplitude(1, hz) > 4.0 * amplitude(0, hz),
                        "right channel {hz} misrouted"
                    );
                }
                assert!(
                    (amplitude(0, 800.0) / amplitude(1, 800.0) - 1.0).abs() < 0.15,
                    "center not balanced"
                );
            }
        }
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
        assert!(!app.config.data.join("transcodes").join(id).exists());
    }
    app.shutdown().await;
}

#[test]
fn playable_video_selection_skips_artwork_and_timed_thumbnails() {
    let info: media::Info = serde_json::from_value(json!({"streams":[
        {"index":0,"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
        {"index":1,"codec_type":"video","codec_name":"h264","disposition":{"timed_thumbnails":1}},
        {"index":2,"codec_type":"audio"},
        {"index":3,"codec_type":"video","codec_name":"hevc","color_transfer":"smpte2084"}
    ]}))
    .unwrap();
    assert_eq!(info.video().unwrap().index, 3);
    assert!(info.hdr());
    let args = playback::encoding_args(
        Path::new("movie.mp4"),
        &Playback {
            mode: "transcode".into(),
            ..Default::default()
        },
        &info,
        &playback::ladder(320, 180, false),
    );
    assert!(args.windows(2).any(|a| a == ["-map", "0:3"]));
}

#[tokio::test]
#[ignore = "requires FFmpeg AAC, MJPEG and H.264 encoders"]
async fn real_embedded_artwork_does_not_count_as_playable_video() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = root.path().join("media/Example.S01E01.mp4");
    for movie in [false, true] {
        let mut args = vec![
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=64x64:rate=1",
        ];
        if movie {
            args.extend(["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=12"]);
        }
        args.extend([
            "-map",
            "0:a:0",
            "-map",
            "1:v:0",
            "-c:a",
            "aac",
            "-c:v:0",
            "mjpeg",
            "-threads:v:0",
            "1",
            "-frames:v:0",
            "1",
            "-disposition:v:0",
            "attached_pic",
        ]);
        if movie {
            args.extend([
                "-map",
                "2:v:0",
                "-c:v:1",
                "libx264",
                "-threads:v:1",
                "2",
                "-pix_fmt:v:1",
                "yuv420p",
            ]);
        }
        args.extend(["-t", "2", path.to_str().unwrap()]);
        media::process(
            &app,
            "ffmpeg",
            args.into_iter().map(str::to_owned).collect(),
            None,
            Duration::from_secs(20),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        let info = media::inspect(&app, &path).await.unwrap();
        assert!(info.streams.iter().any(|t| t.disposition.attached_pic == 1));
        assert_eq!(info.video().is_some(), movie);
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"auto","CanPlayMP4":false})),
        )
        .await;
        if !movie {
            assert_eq!(status, 422, "{session}");
            assert!(app.streams.lock().await.is_empty());
            continue;
        }
        assert_eq!(status, 201, "{session}");
        assert_eq!(session["mode"], "remux");
        let (status, master) = request(
            &router,
            "GET",
            session["url"].as_str().unwrap(),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{master}");
        let id = session["id"].as_str().unwrap();
        let output = app.config.data.join("transcodes").join(id).join("v0.m3u8");
        let info = media::inspect(&app, &output).await.unwrap();
        let v = info.video().unwrap();
        assert_eq!(
            (v.codec_name.as_str(), v.width, v.height),
            ("h264", 320, 180)
        );
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
    }
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires FFmpeg audio encoders and FFprobe"]
async fn real_music_library_tags_playback_and_current_grants() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let dir = root.path().join("music");
    std::fs::create_dir(&dir).unwrap();
    let cover = root.path().join("fixture-cover.png");
    media::process(
        &app,
        "ffmpeg",
        [
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=640x320",
            "-frames:v",
            "1",
            "-threads",
            "1",
            cover.to_str().unwrap(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        None,
        Duration::from_secs(20),
        1024,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    let cases = [
        ("mp3", "libmp3lame", "mp3", "mp3"),
        ("m4a", "aac", "m4a", "aac"),
        ("flac", "flac", "flac", "flac"),
        ("ogg", "libvorbis", "ogg", "vorbis"),
        ("opus", "libopus", "ogg", "opus"),
        ("wav", "pcm_s16le", "wav", "pcm_s16le"),
    ];
    // Ogg carries a cover as a FLAC picture block in a base64 comment.
    let picture = {
        let png = std::fs::read(&cover).unwrap();
        let mut block = Vec::new();
        block.extend(3u32.to_be_bytes());
        block.extend((b"image/png".len() as u32).to_be_bytes());
        block.extend(b"image/png");
        block.extend(0u32.to_be_bytes());
        for value in [640u32, 320, 24, 0, png.len() as u32] {
            block.extend(value.to_be_bytes());
        }
        block.extend(&png);
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for chunk in block.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
            for i in 0..4 {
                text.push(if i <= chunk.len() {
                    ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        format!("METADATA_BLOCK_PICTURE={text}")
    };
    for (extension, encoder, _, _) in cases {
        let path = dir.join(format!("S01E01 Music {extension}.{extension}"));
        let mut args = vec![
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000",
        ];
        if matches!(extension, "ogg" | "opus") {
            args.extend(["-metadata", picture.as_str()]);
        }
        if matches!(extension, "mp3" | "flac" | "m4a") {
            args.extend([
                "-i",
                cover.to_str().unwrap(),
                "-map",
                "0:a:0",
                "-map",
                "1:v:0",
                "-c:v",
                "copy",
                "-disposition:v",
                "attached_pic",
            ]);
        }
        if matches!(extension, "mp3" | "flac") {
            args.extend([
                "-metadata",
                "album_artist=Fixture band",
                "-metadata",
                if extension == "mp3" {
                    "track=2/2"
                } else {
                    "track=1/2"
                },
            ]);
        }
        args.extend([
            "-t",
            "1",
            "-c:a",
            encoder,
            "-metadata",
            "TITLE=Tagged track",
            "-metadata",
            "ARTIST=Fixture artist",
            "-metadata",
            "ALBUM=Fixture album",
            "-metadata",
            "comment=private comment",
            "-metadata",
            "LYRICS=[00:00.10]Embedded lyric",
            path.to_str().unwrap(),
        ]);
        media::process(
            &app,
            "ffmpeg",
            args.into_iter().map(str::to_owned).collect(),
            None,
            Duration::from_secs(20),
            1024,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        if extension == "m4a" {
            // FFmpeg writes the index after the audio, the harder layout.
            let bytes = std::fs::read(&path).unwrap();
            let at = |name: &[u8]| bytes.windows(4).position(|w| w == name).unwrap();
            assert!(
                at(b"moov") > at(b"mdat"),
                "the fixture's index is at the end"
            );
        }
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    let single = dir.join("Standalone track.mp3");
    media::process(
        &app,
        "ffmpeg",
        [
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-c:a",
            "libmp3lame",
            "-metadata",
            "artist=Fixture band",
            single.to_str().unwrap(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        None,
        Duration::from_secs(20),
        1024,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    std::fs::set_permissions(single, std::os::unix::fs::PermissionsExt::from_mode(0o444)).unwrap();
    std::fs::write(dir.join("Disguised.mp3"), b"#EXTM3U\n#EXT-X-VERSION:3\n").unwrap();
    std::fs::write(dir.join("ignore.mp4"), b"not in the music library").unwrap();
    let outside = root.path().join("outside.mp3");
    std::fs::write(&outside, b"outside media").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("escape.mp3")).unwrap();
    let (status, library) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&token),
        Some(json!({"Name":"Music fixture","Path":dir,"Kind":"music"})),
    )
    .await;
    assert_eq!(status, 201, "{library}");
    assert_eq!(
        request(&router, "POST", "/api/v1/scan", Some(&token), None)
            .await
            .0,
        202
    );
    tokio::time::timeout(Duration::from_secs(10), async {
        while request(&router, "GET", "/api/v1/scan", Some(&token), None)
            .await
            .1["running"]
            == true
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&token), None).await;
    assert_eq!(items.as_array().unwrap().len(), cases.len() + 2);
    let (_, series) = request(&router, "GET", "/api/v1/series", Some(&token), None).await;
    assert_eq!(
        series,
        json!([]),
        "episode-like track names must not become TV series"
    );
    let (status,viewer)=request(&router,"POST","/api/v1/users",Some(&token),
        Some(json!({"Name":"music-viewer","Password":"test-password-123","Libraries":[library["id"]]}))).await;
    assert_eq!(status, 201, "{viewer}");
    let listener = account(&router, "music-viewer").await;
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/music/albums?offset=100001",
            Some(&listener),
            None
        )
        .await
        .0,
        400
    );
    let albums = request(
        &router,
        "GET",
        "/api/v1/music/albums?q=Fixture%20band",
        Some(&listener),
        None,
    )
    .await
    .1;
    assert_eq!(
        albums,
        json!([{"library_id":library["id"],"artist":"Fixture band","album":"Fixture album","tracks":2}])
    );
    let (status, artists) = request(
        &router,
        "GET",
        "/api/v1/music/artists?q=Fixture%20band",
        Some(&listener),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        artists,
        json!([{"library_id":library["id"],"artist":"Fixture band","albums":1,"tracks":3}])
    );
    let artist_tracks = format!(
        "/api/v1/music/tracks?library={}&artist=Fixture%20band",
        library["id"]
    );
    let (status, all_tracks) = request(&router, "GET", &artist_tracks, Some(&listener), None).await;
    assert_eq!(status, 200);
    assert_eq!(all_tracks.as_array().unwrap().len(), 3);
    assert_eq!(all_tracks[0]["title"], "Standalone track");
    let (status, rows) = request(
        &router,
        "GET",
        &format!("{artist_tracks}&album="),
        Some(&listener),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(rows, json!([]));
    let group_url = format!(
        "/api/v1/music/tracks?library={}&artist=Fixture%20band&album=Fixture%20album",
        library["id"]
    );
    let tracks = request(&router, "GET", &group_url, Some(&listener), None)
        .await
        .1;
    let file_id = |name: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["title"] == name)
            .unwrap()["id"]
            .clone()
    };
    assert_eq!(tracks[0]["id"], file_id("S01E01 Music flac"));
    assert_eq!(tracks[1]["id"], file_id("S01E01 Music mp3"));
    assert_eq!(tracks[0]["title"], "Tagged track");
    // MP4 tags are read too (with its index at the end).
    let m4a = file_id("S01E01 Music m4a").as_i64().unwrap();
    let tags: (String, String, String) = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT t.title,t.artist,t.album FROM ovl_music_tags t JOIN media_files f ON f.id=t.file_id WHERE f.item_id=?",
                [m4a],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(
        tags,
        (
            "Tagged track".into(),
            "Fixture artist".into(),
            "Fixture album".into()
        )
    );
    for (extension, _, container, codec) in cases {
        let item = items
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["title"] == format!("S01E01 Music {extension}"))
            .unwrap();
        let id = item["id"].as_i64().unwrap();
        let (status, probe) = request(
            &router,
            "GET",
            &format!("/api/v1/items/{id}/probe"),
            Some(&listener),
            None,
        )
        .await;
        assert_eq!(status, 200, "{probe}");
        assert_eq!(probe["format"]["format_name"], container);
        assert!(probe["format"]["tags"].get("comment").is_none());
        assert!(!probe.to_string().contains("private comment"));
        if extension == "mp3" || extension == "opus" {
            assert_eq!(probe["format"]["tags"]["artist"], "Fixture artist");
            assert_eq!(probe["format"]["tags"]["album"], "Fixture album");
        }
        assert!(!probe.to_string().contains("Embedded lyric"));
        let lyrics = format!("/api/v1/items/{id}/lyrics");
        let (status, body) = request(&router, "GET", &lyrics, Some(&listener), None).await;
        assert_eq!(status, 200, "{extension}: {body}");
        let expected = if ["mp3", "flac", "ogg", "opus", "m4a"].contains(&extension) {
            json!({"lines":[{"time_ms":100,"text":"Embedded lyric"}]})
        } else {
            json!({"lines":[]})
        };
        assert_eq!(body, expected, "{extension}");
        if extension == "mp3" {
            std::fs::write(dir.join("S01E01 Music mp3.txt"), "Local override").unwrap();
            assert_eq!(
                request(&router, "GET", &lyrics, Some(&listener), None)
                    .await
                    .1,
                json!({"lines":[{"time_ms":null,"text":"Local override"}]})
            );
        }
        let cover_url = format!("/api/v1/items/{id}/artwork");
        assert_eq!(
            request(&router, "GET", &cover_url, Some(&listener), None)
                .await
                .0,
            404
        );
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("{cover_url}?embedded=true"))
                    .header("Authorization", format!("Bearer {listener}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        if extension != "wav" {
            assert_eq!(response.status(), 200, "{extension}");
            assert_eq!(response.headers()["content-type"], "image/png");
            let png = response.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(
                &png[16..24],
                &[0, 0, 2, 0, 0, 0, 1, 0],
                "512x256 scaled cover"
            );
        } else {
            assert_eq!(response.status(), 404);
        }
        let path = format!("/api/v1/items/{id}/playback");
        let (status, session) = request(
            &router,
            "POST",
            &path,
            Some(&listener),
            Some(
                json!({"Mode":"auto","Capabilities":{"containers":[container],"video_codecs":[],
                "audio_codecs":[codec],"hdr":false}}),
            ),
        )
        .await;
        assert_eq!(status, 200, "{session}");
        assert_eq!(session["mode"], "direct");
        assert_eq!(session["url"], format!("/api/v1/items/{id}/file"));
        assert_eq!(
            request(
                &router,
                "POST",
                &path,
                Some(&listener),
                Some(
                    json!({"Mode":"auto","Capabilities":{"containers":[container],"video_codecs":[],
                "audio_codecs":[],"hdr":false}})
                )
            )
            .await
            .0,
            422
        );
        assert_eq!(
            request(
                &router,
                "POST",
                &path,
                Some(&listener),
                Some(json!({"Mode":"transcode"}))
            )
            .await
            .0,
            422
        );
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(session["url"].as_str().unwrap())
                    .header("Authorization", format!("Bearer {listener}"))
                    .header("Range", "bytes=0-63")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 206);
        let content = response.into_body().collect().await.unwrap().to_bytes();
        let original =
            std::fs::read(dir.join(format!("S01E01 Music {extension}.{extension}"))).unwrap();
        assert_eq!(&content[..], &original[..64]);
    }
    let endpoint = format!("/api/v1/items/{}/playback", file_id("S01E01 Music flac"));
    let mut body = json!({"Mode":"auto","Start":0.25,"Capabilities":{
        "containers":["flac","hls"], "video_codecs":[], "audio_codecs":["flac","aac"],
        "max_audio_channels":1, "max_audio_sample_rate":25000,
        "hls_transports":[],
    }});
    let (status, _) = request(
        &router,
        "POST",
        &endpoint,
        Some(&listener),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, 422);
    assert!(app.streams.lock().await.is_empty());
    body["Capabilities"]["containers"] = json!(["flac"]);
    for transport in ["mpegts", "fmp4"] {
        body["Capabilities"]["hls_transports"] = json!([transport]);
        let (status, converted) = request(
            &router,
            "POST",
            &endpoint,
            Some(&listener),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 201, "{converted}");
        assert_eq!(converted["mode"], "transcode");
        let id = converted["id"].as_str().unwrap();
        let base = format!("/api/v1/playback/{id}");
        let entry = if transport == "fmp4" {
            assert_fmp4_assets(&router, &base, &listener, "audio/mp4").await;
            "v0-0.m4s"
        } else {
            "v0-0.ts"
        };
        for (playlist, entry) in [
            (converted["url"].as_str().unwrap().to_owned(), "v0.m3u8"),
            (format!("{base}/v0.m3u8"), entry),
        ] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(playlist)
                        .header("Authorization", format!("Bearer {listener}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 200);
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            assert!(
                std::str::from_utf8(&bytes)
                    .unwrap()
                    .lines()
                    .any(|line| line == entry)
            );
        }
        let sample = if transport == "fmp4" {
            app.config.data.join("transcodes").join(id).join("v0.m3u8")
        } else {
            let segment = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("{base}/v0-0.ts"))
                        .header("Authorization", format!("Bearer {listener}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(segment.status(), 200);
            let sample = root.path().join("converted.ts");
            std::fs::write(
                &sample,
                segment.into_body().collect().await.unwrap().to_bytes(),
            )
            .unwrap();
            sample
        };
        let info = media::inspect(&app, &sample).await.unwrap();
        assert!(info.video().is_none());
        assert_eq!(info.tracks("audio")[0].codec_name, "aac");
        assert_eq!(info.tracks("audio")[0].channels, 1);
        assert_eq!(info.tracks("audio")[0].sample_rate, "24000");
        let decoded = media::process(
            &app,
            "ffmpeg",
            [
                "-v",
                "error",
                "-i",
                sample.to_str().unwrap(),
                "-f",
                "s16le",
                "-ar",
                "8000",
                "pipe:1",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            None,
            Duration::from_secs(10),
            64_000,
            app.cancel.child_token(),
        )
        .await
        .unwrap();
        assert!(
            (11_000..=14_000).contains(&decoded.len()),
            "unexpected seeked audio length: {}",
            decoded.len()
        );
        assert!(
            decoded
                .as_chunks::<2>()
                .0
                .iter()
                .any(|b| i16::from_le_bytes(*b).unsigned_abs() > 1000)
        );
        if transport == "fmp4" {
            for file in ["v0-init.mp4", "v0-0.m4s"] {
                let url = format!("{base}/{file}");
                assert_eq!(
                    request(&router, "GET", &url, Some(&token), None).await.0,
                    404
                );
            }
            assert_eq!(
                request(
                    &router,
                    "PUT",
                    &format!("/api/v1/users/{}/access", viewer["id"]),
                    Some(&token),
                    Some(json!({"Libraries":[]}))
                )
                .await
                .0,
                200
            );
            for file in ["v0-init.mp4", "v0-0.m4s"] {
                let url = format!("{base}/{file}");
                assert_eq!(
                    request(&router, "GET", &url, Some(&listener), None).await.0,
                    404
                );
            }
        }
        assert_eq!(
            request(&router, "DELETE", &base, Some(&listener), None)
                .await
                .0,
            if transport == "fmp4" { 404 } else { 200 }
        );
    }
    assert!(app.streams.lock().await.is_empty());
    for url in ["/api/v1/music/artists", artist_tracks.as_str()] {
        let (status, rows) = request(&router, "GET", url, Some(&listener), None).await;
        assert_eq!(status, 200);
        assert_eq!(rows, json!([]));
    }
    assert_eq!(
        request(&router, "GET", &group_url, Some(&listener), None)
            .await
            .1,
        json!([])
    );
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/music/albums",
            Some(&listener),
            None
        )
        .await
        .1,
        json!([])
    );
    let id = items[0]["id"].as_i64().unwrap();
    for (method, suffix) in [
        ("GET", "probe"),
        ("GET", "file"),
        ("POST", "playback"),
        ("GET", "artwork"),
    ] {
        assert_eq!(
            request(
                &router,
                method,
                &format!("/api/v1/items/{id}/{suffix}"),
                Some(&listener),
                (method == "POST").then(|| json!({"Mode":"auto"}))
            )
            .await
            .0,
            404
        );
    }
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn local_lyrics_are_bounded_and_follow_current_music_grants() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let canonical = std::fs::canonicalize(root.path()).unwrap();
    let id = add_media(&app, &canonical).await;
    let url = format!("/api/v1/items/{id}/lyrics");
    let lrc = root.path().join("media/Example.S01E01.lrc");
    let txt = root.path().join("media/Example.S01E01.txt");
    std::fs::write(
        &lrc,
        "\u{feff}[ar:Metadata]\n[00:02.5][00:01.025]Second and first\n[00:03]Third\n",
    )
    .unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        404
    );
    app.db
        .call(|c| {
            c.execute(
                "INSERT INTO ovl_music_libraries SELECT id FROM libraries",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, body) = request(&router, "GET", &url, Some(&token), None).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"lines":[{"time_ms":1025,"text":"Second and first"},{"time_ms":2500,"text":"Second and first"},{"time_ms":3000,"text":"Third"}]})
    );
    std::fs::remove_file(&lrc).unwrap();
    let outside = root.path().join("outside.lrc");
    std::fs::write(&outside, "secret").unwrap();
    std::os::unix::fs::symlink(&outside, &lrc).unwrap();
    std::fs::write(&txt, "Plain line\n<script>text</script>\n").unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.1,
        json!({"lines":[{"time_ms":null,"text":"Plain line"},{"time_ms":null,"text":"<script>text</script>"}]})
    );
    std::fs::remove_file(&lrc).unwrap();
    std::fs::write(&lrc, vec![b'a'; 128 * 1024 + 1]).unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        422
    );
    std::fs::write(&lrc, format!("{}text", "[00:01]".repeat(4097))).unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        422
    );
    std::fs::write(
        &lrc,
        format!("{}{}", "[00:01]".repeat(300), "x".repeat(512)),
    )
    .unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        422
    );
    let original = canonical.join("original");
    let outside_root = canonical.join("outside");
    std::fs::create_dir(&outside_root).unwrap();
    std::fs::write(outside_root.join("Example.S01E01.mp4"), b"outside track").unwrap();
    std::fs::write(outside_root.join("Example.S01E01.lrc"), b"[00:01]outside").unwrap();
    std::fs::rename(canonical.join("media"), &original).unwrap();
    std::os::unix::fs::symlink(&outside_root, canonical.join("media")).unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&token), None).await.0,
        404
    );
    std::fs::remove_file(canonical.join("media")).unwrap();
    std::fs::rename(original, canonical.join("media")).unwrap();
    let (_, viewer) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"lyric-viewer","Password":"test-password-123","Libraries":[1]})),
    )
    .await;
    let listener = account(&router, "lyric-viewer").await;
    std::fs::remove_file(&lrc).unwrap();
    assert_eq!(
        request(&router, "GET", &url, Some(&listener), None).await.0,
        200
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{}/access", viewer["id"]),
            Some(&token),
            Some(json!({"Libraries":[]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&router, "GET", &url, Some(&listener), None).await.0,
        404
    );
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn replaced_library_root_is_unavailable_without_losing_queue_or_records() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let media = root.path().join("media");
    let original = root.path().join("original");
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("Example.S01E01.mp4"), b"outside bytes").unwrap();
    std::fs::write(outside.join("Outside.mp4"), b"outside title").unwrap();
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&token),
            Some(json!({"Kind":"queue","Name":"Root replacement","ItemIDs":[id]}))
        )
        .await
        .0,
        201
    );
    let queue = "/api/v1/lists/1";
    assert_eq!(
        request(&router, "GET", queue, Some(&token), None).await.1["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    std::fs::rename(&media, &original).unwrap();
    std::os::unix::fs::symlink(&outside, &media).unwrap();
    for (method, suffix) in [
        ("GET", "file"),
        ("GET", "probe"),
        ("GET", "artwork"),
        ("POST", "playback"),
        ("POST", "subtitles"),
    ] {
        assert_eq!(
            request(
                &router,
                method,
                &format!("/api/v1/items/{id}/{suffix}"),
                Some(&token),
                (method == "POST").then(|| json!({"Mode":"direct"}))
            )
            .await
            .0,
            404
        );
    }
    let saved = request(&router, "GET", queue, Some(&token), None).await.1;
    assert_eq!(saved["entry_count"], 1);
    assert_eq!(saved["entries"], json!([]));
    for offline in [true, false] {
        if !offline {
            std::fs::remove_file(&media).unwrap();
            std::fs::rename(&original, &media).unwrap();
        }
        assert_eq!(
            request(&router, "POST", "/api/v1/scan", Some(&token), None)
                .await
                .0,
            202
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while request(&router, "GET", "/api/v1/scan", Some(&token), None)
                .await
                .1["running"]
                == true
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let libs = request(&router, "GET", "/api/v1/libraries", Some(&token), None)
            .await
            .1;
        assert_eq!(libs[0]["offline"], offline);
        let items = request(&router, "GET", "/api/v1/items", Some(&token), None)
            .await
            .1;
        assert_eq!(items.as_array().unwrap().len(), 1);
        assert_eq!(items[0]["id"], id);
    }
    assert_eq!(
        request(&router, "GET", queue, Some(&token), None).await.1["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn music_artwork_prefers_album_cover_and_enforces_grants() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let dir = root.path().join("media");
    std::fs::write(dir.join("folder.jpg"), b"folder fixture").unwrap();
    std::fs::write(dir.join("cover.png"), b"cover fixture").unwrap();
    let url = format!("/api/v1/items/{id}/artwork");
    async fn bytes(router: &Router, token: &str, url: &str) -> (StatusCode, Vec<u8>) {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(url)
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        (
            response.status(),
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
    }
    assert_eq!(
        bytes(&router, &token, &url).await,
        (StatusCode::OK, b"folder fixture".to_vec())
    );
    app.db
        .call(|c| {
            c.execute(
                "INSERT INTO ovl_music_libraries SELECT id FROM libraries",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, viewer) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"Name":"cover-viewer","Password":"test-password-123","Libraries":[1]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer_token = account(&router, "cover-viewer").await;
    assert_eq!(
        bytes(&router, &viewer_token, &url).await,
        (StatusCode::OK, b"cover fixture".to_vec())
    );
    std::fs::remove_file(dir.join("cover.png")).unwrap();
    let nonimage = dir.join("payload.html");
    std::fs::write(&nonimage, b"<script>test</script>").unwrap();
    std::os::unix::fs::symlink(&nonimage, dir.join("cover.png")).unwrap();
    assert_eq!(
        bytes(&router, &viewer_token, &url).await,
        (StatusCode::OK, b"folder fixture".to_vec())
    );
    std::fs::remove_file(dir.join("cover.png")).unwrap();
    let outside = root.path().join("outside.png");
    std::fs::write(&outside, b"outside fixture").unwrap();
    std::os::unix::fs::symlink(outside, dir.join("cover.png")).unwrap();
    assert_eq!(
        bytes(&router, &viewer_token, &url).await,
        (StatusCode::OK, b"folder fixture".to_vec())
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{}/access", viewer["id"]),
            Some(&token),
            Some(json!({"Libraries":[]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(bytes(&router, &viewer_token, &url).await.0, 404);
    app.shutdown().await;
}

/// Decodes the first 416x240 frame presented at or after timestamp `t` of `src`
/// (timestamps preserved) and returns the frame number encoded by the
/// long-seek fixture's sixteen binary bars. Selecting by timestamp avoids
/// FFmpeg's output-seek skew when a stream starts later than another.
async fn coded_frame(app: &Arc<App>, src: &Path, t: f64) -> u32 {
    let args = [
        "-v",
        "error",
        "-copyts",
        "-i",
        src.to_str().unwrap(),
        "-map",
        "0:v:0",
        "-vf",
        &format!("select='gte(t\\,{t:.4})',scale=416:240"),
        "-frames:v",
        "1",
        "-pix_fmt",
        "gray",
        "-f",
        "rawvideo",
        "pipe:1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let gray = media::process(
        app,
        "ffmpeg",
        args,
        None,
        Duration::from_secs(60),
        1 << 20,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    assert_eq!(gray.len(), 416 * 240, "no decoded frame at {t}");
    (0..16)
        .filter(|bit| gray[120 * 416 + bit * 26 + 13] > 128)
        .map(|bit| 1 << bit)
        .sum()
}

/// Returns the delay after timestamp `t` of the next one-second beep onset in
/// `src` (timestamps preserved) and the beep's tone.
async fn beep_onset(app: &Arc<App>, src: &Path, t: f64) -> (f64, f64) {
    let args = [
        "-v",
        "error",
        "-copyts",
        "-i",
        src.to_str().unwrap(),
        "-map",
        "0:a:0",
        "-af",
        &format!("atrim=start={t:.4}:duration=1.3"),
        "-ac",
        "1",
        "-ar",
        "48000",
        "-f",
        "f32le",
        "pipe:1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let pcm = media::process(
        app,
        "ffmpeg",
        args,
        None,
        Duration::from_secs(60),
        1 << 20,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    let samples = pcm
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect::<Vec<_>>();
    assert!(samples.len() > 48_000, "short audio at {t}");
    let mut quiet = 0;
    for (i, sample) in samples.iter().enumerate() {
        if sample.abs() > 0.05 {
            if quiet >= 2_400 {
                let tone = &samples[i..(i + 3_600).min(samples.len())];
                let rises = tone
                    .windows(2)
                    .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
                    .count();
                return (
                    i as f64 / 48_000.0,
                    rises as f64 * 48_000.0 / tone.len() as f64,
                );
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    panic!("no beep onset after {t}");
}

#[tokio::test]
#[ignore = "generated 10-minute B-frame corpus requires FFmpeg libx264, AAC, AC-3, E-AC-3 and lavfi; software acceptance"]
async fn real_long_file_seeks_keep_source_timeline_and_av_sync() {
    const FPS: f64 = 24_000.0 / 1_001.0;
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let media_dir = std::fs::canonicalize(root.path().join("media")).unwrap();
    // Sixteen bars encode the source frame number; audio beeps for 0.1 s at each
    // source second with a tone that steps every minute.
    let bars = (0..16)
        .map(|bit| {
            format!(
                "drawbox=x={}:y=0:w=26:h=240:color=white:t=fill:enable='gt(bitand(n\\,{})\\,0)'",
                bit * 26,
                1 << bit
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    // B-frames make FFmpeg's Matroska/MPEG-TS seeks differ from MP4; 23.976 fps
    // puts keyframes off whole milliseconds. The surround cases use shorter
    // files with enough segments to cross the tone change at 60 seconds.
    type SeekFixture = (
        &'static str,
        &'static str,
        u32,
        u32,
        &'static [f64],
        &'static str,
    );
    let fixtures: [SeekFixture; 6] = [
        (
            "Long.S01E01.mp4",
            "mp4",
            600,
            240,
            &[37.3, 301.7, 580.4],
            "aac",
        ),
        (
            "Long.S01E02.mkv",
            "matroska",
            600,
            240,
            &[37.3, 301.7],
            "aac",
        ),
        ("Long.S01E03.ts", "mpegts", 600, 240, &[37.3, 301.7], "aac"),
        ("Long.S01E04.mp4", "mp4", 180, 1080, &[134.0], "aac"),
        (
            "Surround.S01E01.mkv",
            "matroska",
            85,
            120,
            &[0.0, 57.3],
            "ac3",
        ),
        (
            "Surround.S01E02.ts",
            "mpegts",
            85,
            120,
            &[0.0, 57.3],
            "eac3",
        ),
    ];
    for (name, container, seconds, gop, starts, codec) in fixtures {
        let surround = codec != "aac";
        let beep = r"0.3*lt(mod(t\,1)\,0.1)*sin(2*PI*(200+100*floor(t/60))*t)";
        let audio = if surround {
            format!("aevalsrc='{beep}|{beep}|0|0|0|0':s=48000:c=5.1(side)")
        } else {
            format!("aevalsrc='{beep}':s=48000")
        };
        let path = media_dir.join(name);
        let status = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=black:size=416x240:rate=24000/1001,{bars}"))
            .args([
                "-f",
                "lavfi",
                "-i",
                &audio,
                "-t",
                &seconds.to_string(),
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-bf",
                "3",
                "-threads",
                "2",
                "-g",
                &gop.to_string(),
                "-keyint_min",
                &gop.to_string(),
                "-sc_threshold",
                "0",
                "-c:a",
                codec,
                "-b:a",
                if surround { "448k" } else { "64k" },
                "-f",
                container,
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let stored = path.to_string_lossy().into_owned();
        app.db
            .call(move |c| {
                c.execute(
                    "UPDATE media_files SET path=? WHERE item_id=?",
                    rusqlite::params![stored, item],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let gop_seconds = f64::from(gop) / FPS;
        for &requested in starts {
            let modes: &[(&str, bool)] = if surround && requested > 0.0 {
                &[("remux", false), ("remux", true)]
            } else if surround {
                &[("remux", false)]
            } else if requested == starts[0] {
                &[
                    ("remux", false),
                    ("transcode", false),
                    ("transcode", true),
                    ("remux", true),
                ]
            } else {
                &[("remux", false), ("transcode", false)]
            };
            for &(mode, fmp4) in modes {
                let mut body = json!({"Mode":mode,"Start":requested});
                if surround {
                    body["Capabilities"] = json!({
                        "containers":[], "video_codecs":["h264"], "audio_codecs":["aac"],
                        "hls_audio_passthrough":[codec], "max_audio_channels":6,
                    });
                }
                if fmp4 {
                    if !surround {
                        body["Capabilities"] = json!({
                        "containers":[], "video_codecs":["h264"], "audio_codecs":["aac"],
                        });
                    }
                    body["Capabilities"]["hls_transports"] = json!(["fmp4"]);
                }
                let (status, session) = request(
                    &router,
                    "POST",
                    &format!("/api/v1/items/{item}/playback"),
                    Some(&token),
                    Some(body),
                )
                .await;
                assert_eq!(status, 201, "{session}");
                let start = session["start"].as_f64().unwrap();
                let transport = if fmp4 { "fmp4" } else { "mpegts" };
                let case =
                    format!("{name} {mode} {transport} requested {requested} reported {start}");
                if mode == "remux" {
                    // Copied video begins on a keyframe at or before the request.
                    assert!(
                        start <= requested + 0.002 && start > requested - gop_seconds - 0.2,
                        "{case}"
                    );
                } else {
                    assert!((start - requested).abs() < 0.001, "{case}");
                }
                if surround || fmp4 {
                    let url = session["url"].as_str().unwrap();
                    assert_eq!(
                        request(&router, "GET", url, Some(&token), None).await.0,
                        200,
                        "{case}"
                    );
                }
                let id = session["id"].as_str().unwrap().to_owned();
                if fmp4 {
                    assert_fmp4_assets(
                        &router,
                        &format!("/api/v1/playback/{id}"),
                        &token,
                        "video/mp4",
                    )
                    .await;
                    if mode == "remux" && requested > 0.0 {
                        // The source-timeline delay shared by every track is
                        // removed before the session is returned, while a
                        // track that starts later keeps its relative offset.
                        let delays =
                            served_init_delays(&router, &format!("/api/v1/playback/{id}"), &token)
                                .await;
                        assert!(delays.len() >= 2, "{case}: {delays:?}");
                        assert_eq!(delays.iter().min(), Some(&0), "{case}: {delays:?}");
                        // Audio pre-roll keeps a small relative offset; zeroing
                        // every track would shift A/V sync by that much.
                        let spread = *delays.iter().max().unwrap();
                        assert!(
                            spread > 0 && (spread as f64) < gop_seconds * 1000.0,
                            "{case}: {delays:?}"
                        );
                    }
                }
                let stream = app.streams.lock().await.get(&id).unwrap().clone();
                let output = stream.dir.join("v0.m3u8");
                // The client skips any remux lead-in to land on the requested start.
                let skip = requested - start;
                let needed = skip + 25.0;
                tokio::time::timeout(Duration::from_secs(180), async {
                    loop {
                        let listed = tokio::fs::read_to_string(&output)
                            .await
                            .unwrap_or_default()
                            .lines()
                            .filter_map(|l| l.strip_prefix("#EXTINF:"))
                            .filter_map(|l| l.trim_end_matches(',').parse::<f64>().ok())
                            .sum::<f64>();
                        if listed >= needed
                            || stream.finished.load(std::sync::atomic::Ordering::Acquire)
                        {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
                .unwrap_or_else(|_| panic!("{case}: output not published"));
                let failure = stream.error.lock().await.clone();
                assert!(failure.is_none(), "{case}: {failure:?}");
                // Decode a closed snapshot of the published segments; FFmpeg treats
                // a growing event playlist as live, which skews seek timestamps.
                let listed = tokio::fs::read_to_string(&output).await.unwrap();
                if surround {
                    assert!(
                        listed
                            .lines()
                            .filter(|line| line.ends_with(if fmp4 { ".m4s" } else { ".ts" }))
                            .count()
                            > 1,
                        "{case}"
                    );
                }
                let mut snapshot = listed
                    .lines()
                    .filter(|l| *l != "#EXT-X-ENDLIST")
                    .collect::<Vec<_>>()
                    .join("\n");
                snapshot.push_str("\n#EXT-X-ENDLIST\n");
                // Relative segment and initialization URIs resolve alongside the snapshot.
                let output = stream.dir.join("snapshot.m3u8");
                tokio::fs::write(&output, snapshot).await.unwrap();
                if surround {
                    let info = media::inspect(&app, &output).await.unwrap();
                    let audio = info.tracks("audio")[0];
                    assert_eq!(audio.codec_name, if fmp4 { "aac" } else { codec }, "{case}");
                    assert_eq!(audio.channels, if fmp4 { 2 } else { 6 }, "{case}");
                }
                let remaining = f64::from(seconds) - start;
                // Stream time zero is the earliest presented timestamp.
                let probe = media::process(
                    &app,
                    "ffprobe",
                    [
                        "-v",
                        "error",
                        "-show_entries",
                        "format=start_time",
                        "-of",
                        "csv=p=0",
                        output.to_str().unwrap(),
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                    None,
                    Duration::from_secs(30),
                    4096,
                    app.cancel.child_token(),
                )
                .await
                .unwrap();
                let zero = String::from_utf8_lossy(&probe)
                    .trim()
                    .parse::<f64>()
                    .unwrap();
                // The audio may start before the first keyframe. Compare the
                // first picture at its actual timestamp on the common timeline.
                let lead = if surround {
                    let raw = media::process(
                        &app,
                        "ffprobe",
                        [
                            "-v",
                            "error",
                            "-select_streams",
                            "v:0",
                            "-show_entries",
                            "stream=start_time",
                            "-of",
                            "csv=p=0",
                            output.to_str().unwrap(),
                        ]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                        None,
                        Duration::from_secs(30),
                        4096,
                        app.cancel.child_token(),
                    )
                    .await
                    .unwrap();
                    let video_start = String::from_utf8_lossy(&raw)
                        .lines()
                        .find_map(|line| line.trim().trim_end_matches(',').parse::<f64>().ok())
                        .unwrap();
                    (video_start - zero).max(0.0)
                } else {
                    0.0
                };
                let first = coded_frame(&app, &output, zero).await;
                assert!(
                    (f64::from(first) / FPS - (start + lead)).abs() <= 2.0 / FPS + 0.05,
                    "{case}: stream begins at frame {first} with video lead-in {lead:.3}s"
                );
                let mut samples = if surround || fmp4 {
                    vec![skip + 0.2, skip + 3.2, skip + 20.2]
                } else {
                    vec![skip + 0.2, skip + 3.0, skip + 20.0]
                };
                if surround && requested > 0.0 {
                    samples.push(59.7 - start);
                }
                for at in samples.into_iter().filter(|at| at + 2.0 < remaining) {
                    // The picture at stream time `at` is the source at reported start + at.
                    let frame = coded_frame(&app, &output, zero + at).await;
                    let error = f64::from(frame) / FPS - (start + at);
                    assert!(
                        error.abs() <= 2.0 / FPS + 0.05,
                        "{case}: at {at} frame {frame} error {error:+.3}s"
                    );
                    // Audio and video agree: a beep starts on a whole source second.
                    let (onset, tone) = beep_onset(&app, &output, zero + at).await;
                    let beep = f64::from(coded_frame(&app, &output, zero + at + onset).await) / FPS;
                    let expected_second = if surround || fmp4 {
                        (start + at).ceil()
                    } else {
                        beep.round()
                    };
                    let drift = beep - expected_second;
                    assert!(
                        drift.abs() <= 2.0 / FPS + 0.01,
                        "{case}: at {at} beep at source {beep:.3} drift {drift:+.3}s"
                    );
                    let expected = 200.0 + 100.0 * (expected_second / 60.0).floor();
                    assert!(
                        (tone - expected).abs() < expected * 0.04 + 10.0,
                        "{case}: at {at} tone {tone} expected {expected}"
                    );
                }
                assert_eq!(
                    request(
                        &router,
                        "DELETE",
                        &format!("/api/v1/playback/{id}"),
                        Some(&token),
                        None
                    )
                    .await
                    .0,
                    200
                );
                assert!(
                    !app.config.data.join("transcodes").join(&id).exists(),
                    "{case}"
                );
            }
        }
    }
    app.shutdown().await;
}

#[test]
fn keyframe_selection_and_seek_arguments_keep_requested_start() {
    // ffprobe packet CSV: pts_time,flags; non-key, N/A and later keys are ignored.
    let rows = "29.958333,__\n30.021333,K_\nN/A,K_\n35.000000,__\n40.021333,K_\n";
    assert_eq!(media::latest_keyframe(rows, 38.7), Some(30.021333));
    assert_eq!(media::latest_keyframe(rows, 30.021333), Some(30.021333));
    assert_eq!(media::latest_keyframe(rows, 30.0), None);
    assert_eq!(media::latest_keyframe("", 10.0), None);
    let info: media::Info = serde_json::from_value(json!({"streams":[{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p","width":416,"height":240},{"codec_type":"audio","codec_name":"aac","channels":2}],"format":{"format_name":"mpegts","duration":"1200","start_time":"1.400000"}})).unwrap();
    let variants = playback::ladder(416, 240, false);
    let seeks = |b: &Playback| {
        let args = playback::encoding_args(Path::new("media.ts"), b, &info, &variants);
        args.windows(2)
            .filter(|w| w[0] == "-ss")
            .map(|w| w[1].clone())
            .collect::<Vec<_>>()
    };
    // Transcode: decode from the keyframe, then trim to the requested start.
    let transcode = Playback {
        mode: "transcode".into(),
        start: 37.3,
        keyframe: Some(30.022),
        ..Default::default()
    };
    assert_eq!(seeks(&transcode), ["30.022", "7.278"]);
    // Text subtitles render on the decoded (keyframe) timeline.
    let args = playback::encoding_args(
        Path::new("media.ts"),
        &Playback {
            subtitle: Some(0),
            ..transcode.clone()
        },
        &info,
        &variants,
    );
    assert!(
        args.iter().any(|a| a.contains("setpts=PTS+(31.422000)/TB")),
        "{args:?}"
    );
    // Remux seeks onto the keyframe, keeps source timestamps for start
    // measurement and never trims copied video.
    let remux = Playback {
        mode: "remux".into(),
        start: 37.3,
        keyframe: Some(30.022),
        ..Default::default()
    };
    assert_eq!(seeks(&remux), ["30.022"]);
    let args = playback::encoding_args(Path::new("media.ts"), &remux, &info, &variants);
    assert!(args.contains(&"-copyts".to_owned()));
    assert!(args.windows(2).any(|w| w[0] == "-muxdelay" && w[1] == "0"));
    let args = playback::encoding_args(Path::new("media.ts"), &transcode, &info, &variants);
    assert!(!args.contains(&"-copyts".to_owned()));
    // Only a nonzero fMP4 remux keeps audio pre-roll back to the copied
    // video keyframe. MPEG-TS remux, transcodes and starts at 0 seek accurately.
    let fmp4 = |b: &Playback| Playback {
        capabilities: Some(ClientCapabilities {
            hls_transports: Some(vec![playback::HlsTransport::Fmp4]),
            ..Default::default()
        }),
        ..b.clone()
    };
    let inaccurate = |b: &Playback| {
        playback::encoding_args(Path::new("media.ts"), b, &info, &variants)
            .contains(&"-noaccurate_seek".to_owned())
    };
    assert!(inaccurate(&fmp4(&remux)));
    assert!(!inaccurate(&remux));
    assert!(!inaccurate(&fmp4(&transcode)));
    assert!(!inaccurate(&fmp4(&Playback {
        start: 0.0,
        keyframe: None,
        ..remux.clone()
    })));
    // Without a resolved keyframe the original single input seek is kept,
    // rounded up so it can never fall before a keyframe.
    let unresolved = Playback {
        mode: "transcode".into(),
        start: 37.3,
        ..Default::default()
    };
    assert_eq!(seeks(&unresolved), ["37.300"]);
    assert_eq!(
        seeks(&Playback {
            start: 8.3412,
            ..unresolved.clone()
        }),
        ["8.342"]
    );
    // A keyframe after the start is never used.
    assert_eq!(
        seeks(&Playback {
            keyframe: Some(40.0),
            ..unresolved.clone()
        }),
        ["37.300"]
    );
    // Starting at 0 adds no input seek (it fails on unindexed FLV), and
    // hardware decode options still precede the input.
    let at_zero = Playback {
        mode: "transcode".into(),
        ..Default::default()
    };
    assert!(seeks(&at_zero).is_empty());
    let args = playback::hardware_args(
        playback::encoding_args(Path::new("media.ts"), &at_zero, &info, &variants),
        "vaapi",
        &variants,
    );
    let hwaccel = args.iter().position(|a| a == "-hwaccel").unwrap();
    let input = args.iter().position(|a| a == "-i").unwrap();
    assert!(hwaccel < input, "{args:?}");
    // Measured remux starts are accepted only between 0 and the request + 0.1 s.
    assert_eq!(playback::remux_start(37.3, None, Some(30.0304)), 30.03);
    assert_eq!(playback::remux_start(37.3, None, Some(37.39)), 37.39);
    // Wrapped or shifted timestamps fall back to the keyframe or the request.
    assert_eq!(playback::remux_start(20.0, None, Some(42.34)), 20.0);
    assert_eq!(
        playback::remux_start(37.3, Some(30.022), Some(80.0)),
        30.022
    );
    assert_eq!(
        playback::remux_start(37.3, Some(30.022), Some(-1.0)),
        30.022
    );
    assert_eq!(playback::remux_start(37.3, Some(40.0), None), 37.3);
    assert_eq!(playback::remux_start(37.3, None, Some(f64::NAN)), 37.3);
    // Clients cannot supply the server-resolved keyframe.
    assert!(
        serde_json::from_value::<Playback>(json!({"Mode":"remux","Start":5,"Keyframe":0})).is_err()
    );
}

#[tokio::test]
#[ignore = "requires FFmpeg libx264 and AAC; software acceptance"]
async fn abandoned_remux_start_cancels_the_session() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = std::fs::canonicalize(root.path().join("media/Example.S01E01.mp4")).unwrap();
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "120",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "240",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    // Drop the start request at increasing delays. Whenever a session already
    // existed, it must be cancelled promptly rather than linger until the idle
    // reaper (5 s here), holding a stream slot.
    let mut abandoned_mid_wait = 0;
    for delay in (0..60).map(|step| Duration::from_millis(step * 5)) {
        let body = json!({"Mode":"remux","Start":37.3});
        let started = tokio::time::timeout(
            delay,
            request(
                &router,
                "POST",
                &format!("/api/v1/items/{item}/playback"),
                Some(&token),
                Some(body),
            ),
        )
        .await;
        match started {
            Ok((status, session)) => {
                assert_eq!(status, 201, "{session}");
                let id = session["id"].as_str().unwrap();
                request(
                    &router,
                    "DELETE",
                    &format!("/api/v1/playback/{id}"),
                    Some(&token),
                    None,
                )
                .await;
            }
            Err(_) => {
                if !app.streams.lock().await.is_empty() {
                    abandoned_mid_wait += 1;
                }
            }
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            while !app.streams.lock().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("session left running after a {delay:?} disconnect"));
    }
    assert!(
        abandoned_mid_wait > 0,
        "no request was dropped while waiting"
    );
    assert!(
        std::fs::read_dir(app.config.data.join("transcodes"))
            .map(|d| d.count())
            .unwrap_or(0)
            == 0
    );
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg/FFprobe with MPEG-4 Part 2 and AAC; software acceptance"]
async fn dropped_start_never_leaves_an_unowned_workspace() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = std::fs::canonicalize(root.path().join("media/Example.S01E01.mp4")).unwrap();
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "10",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let transcodes = app.config.data.join("transcodes");
    let workspaces = || {
        std::fs::read_dir(&transcodes)
            .map(|d| d.count())
            .unwrap_or(0)
    };
    // Poll the start request by hand and drop it after `polls` polls, or as
    // soon as it is parked while holding the stream admission lock. Whatever
    // the drop point, no session may outlive it and no workspace directory may
    // be left behind without a session to own and remove it. The number of
    // polls a start needs depends on host speed, so keep raising it until one
    // start completes: every drop point before completion has then been tried.
    let mut parked_holding_lock = 0;
    let mut completed = false;
    for polls in 1.. {
        assert!(polls <= 5000, "no start completed within {polls} polls");
        let uri = format!("/api/v1/items/{item}/playback");
        let mut start = Box::pin(request(
            &router,
            "POST",
            &uri,
            Some(&token),
            Some(json!({"Mode":"remux","Start":0})),
        ));
        let mut cx = Context::from_waker(Waker::noop());
        let mut created = None;
        for _ in 0..polls {
            if let Poll::Ready(response) = start.as_mut().poll(&mut cx) {
                created = Some(response);
                break;
            }
            if app.streams.try_lock().is_err() {
                parked_holding_lock += 1;
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        drop(start);
        if let Some((status, session)) = created {
            assert_eq!(status, 201, "{session}");
            completed = true;
            let id = session["id"].as_str().unwrap();
            assert_eq!(
                request(
                    &router,
                    "DELETE",
                    &format!("/api/v1/playback/{id}"),
                    Some(&token),
                    None,
                )
                .await
                .0,
                200
            );
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while !app.streams.lock().await.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("session left running after {polls} polls"));
        // Let any filesystem work the dropped request started finish.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            workspaces(),
            0,
            "unowned workspace left after dropping the start at {polls} polls"
        );
        if completed {
            break;
        }
    }
    assert_eq!(
        parked_holding_lock, 0,
        "starting a session waited while holding the stream admission lock"
    );
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg/FFprobe with MPEG-4 Part 2 and AAC; software acceptance"]
async fn unclaimed_playback_releases_slot_and_workspace() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let path = root.path().join("media/Example.S01E01.mp4");
    ffmpeg(&[
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=24",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440",
        "-t",
        "2",
        "-c:v",
        "mpeg4",
        "-c:a",
        "aac",
        path.to_str().unwrap(),
    ]);
    let start = || async {
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"remux"})),
        )
        .await;
        assert_eq!(status, 201, "{session}");
        session
    };
    let unclaimed = start().await;
    let claimed = start().await;
    let unclaimed_id = unclaimed["id"].as_str().unwrap();
    let claimed_id = claimed["id"].as_str().unwrap();
    let (status, _) = request(
        &router,
        "GET",
        unclaimed["url"].as_str().unwrap(),
        None,
        None,
    )
    .await;
    assert_eq!(status, 401);
    let (status, _) = request(
        &router,
        "GET",
        claimed["url"].as_str().unwrap(),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(app.streams.lock().await.len(), 2);

    // The ordinary idle period is ten minutes. Only the stream that received
    // no authorized request is eligible after the thirty-second claim period.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    tokio::time::timeout(Duration::from_secs(3), async {
        while app.streams.lock().await.contains_key(unclaimed_id) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("unclaimed stream still holds its slot");
    assert!(
        !app.config
            .data
            .join("transcodes")
            .join(unclaimed_id)
            .exists()
    );
    assert!(app.streams.lock().await.contains_key(claimed_id));
    let replacement = start().await;
    assert_ne!(replacement["id"], unclaimed["id"]);
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "generated surround corpus requires FFmpeg AC-3/E-AC-3/DTS/TrueHD/FLAC/PCM/Opus/AAC encoders and libx264; software acceptance"]
async fn real_surround_codec_corpus_downmixes_with_correct_channel_routing() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let media_dir = std::fs::canonicalize(root.path().join("media")).unwrap();
    // Each source channel carries its own tone; a stereo downmix must keep left
    // channels left, right channels right, centre in both and drop the LFE.
    let tone = |c: &str| match c {
        "FL" => 400.0,
        "FR" => 600.0,
        "FC" => 800.0,
        "LFE" => 60.0,
        "BL" => 1000.0,
        "BR" => 1200.0,
        "SL" => 1400.0,
        _ => 1600.0,
    };
    let layouts = |layout: &str| match layout {
        "5.1" => vec!["FL", "FR", "FC", "LFE", "BL", "BR"],
        "5.1(side)" => vec!["FL", "FR", "FC", "LFE", "SL", "SR"],
        _ => vec!["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"],
    };
    let cases: [(&str, &str, &str, &[&str]); 8] = [
        ("ac3", "5.1", "ac3", &["-c:a", "ac3", "-b:a", "448k"]),
        (
            "eac3",
            "5.1(side)",
            "eac3",
            &["-c:a", "eac3", "-b:a", "640k"],
        ),
        (
            "dts",
            "5.1",
            "dts",
            &["-c:a", "dca", "-strict", "-2", "-b:a", "1509k"],
        ),
        (
            "truehd",
            "5.1",
            "truehd",
            &["-c:a", "truehd", "-strict", "-2"],
        ),
        ("flac", "7.1", "flac", &["-c:a", "flac"]),
        ("pcm", "7.1", "pcm_s24le", &["-c:a", "pcm_s24le"]),
        ("opus", "7.1", "opus", &["-c:a", "libopus", "-b:a", "448k"]),
        ("aac", "7.1", "aac", &["-c:a", "aac", "-b:a", "512k"]),
    ];
    for (name, layout, codec, encode) in cases {
        let channels = layouts(layout);
        let expr = channels
            .iter()
            .map(|c| format!("0.1*sin(2*PI*{}*t)", tone(c)))
            .collect::<Vec<_>>()
            .join("|");
        let path = media_dir.join(format!("Surround.{name}.mkv"));
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=12",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg(format!("aevalsrc={expr}:s=48000:c={layout}"))
            .args([
                "-t",
                "3",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-threads",
                "2",
                "-g",
                "12",
            ])
            .args(encode)
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "{name}: fixture encode failed");
        let stored = path.to_string_lossy().into_owned();
        app.db
            .call(move |c| {
                c.execute(
                    "UPDATE media_files SET path=? WHERE item_id=?",
                    rusqlite::params![stored, item],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let (status, probe) = request(
            &router,
            "GET",
            &format!("/api/v1/items/{item}/probe"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{probe}");
        let info: media::Info = serde_json::from_value(probe).unwrap();
        let source = info.tracks("audio")[0];
        assert_eq!(source.codec_name, codec, "{name}");
        if codec == "aac" {
            assert_eq!(
                source.profile, "LC",
                "real AAC probe must expose its profile"
            );
            let (status, direct) = request(
                &router,
                "POST",
                &format!("/api/v1/items/{item}/playback"),
                Some(&token),
                Some(json!({"Mode":"auto","Capabilities":{
                    "containers":["matroska","webm"], "video_codecs":["h264"],
                    "audio_codecs":["aac"], "max_audio_channels":8,
                    "source_audio_profiles":{"aac":["LC"]},
                }})),
            )
            .await;
            assert_eq!(status, 200, "{direct}");
            assert_eq!(direct["mode"], "direct");
        }
        assert_eq!(source.channels as usize, channels.len(), "{name}");
        if matches!(codec, "ac3" | "eac3") {
            let body = |limit, rate, reported: &str, layout: &str| {
                json!({"Mode":"auto","Capabilities":{
                    "containers":[], "video_codecs":["h264"], "audio_codecs":[],
                    "hls_audio_passthrough":[reported], "max_audio_channels":limit,
                    "max_audio_sample_rate":rate, "source_audio_layouts":[layout],
                }})
            };
            let endpoint = format!("/api/v1/items/{item}/playback");
            for (capabilities, expected) in [
                (body(2, 48000, codec, &source.channel_layout), 422),
                (body(6, 44100, codec, &source.channel_layout), 422),
                (body(6, 48000, "unsupported", &source.channel_layout), 400),
                (body(6, 48000, codec, "stereo"), 422),
                (body(6, 48000, codec, " "), 400),
            ] {
                let (status, reply) =
                    request(&router, "POST", &endpoint, Some(&token), Some(capabilities)).await;
                assert_eq!(status, expected, "{codec}: {reply}");
                assert!(app.streams.lock().await.is_empty());
            }
            let (status, session) = request(
                &router,
                "POST",
                &endpoint,
                Some(&token),
                Some(body(6, 48000, codec, &source.channel_layout)),
            )
            .await;
            assert_eq!(status, 201, "{codec}: {session}");
            assert_eq!(session["mode"], "remux");
            let playlist = session["url"].as_str().unwrap();
            assert_eq!(
                request(&router, "GET", playlist, Some(&token), None)
                    .await
                    .0,
                200
            );
            let id = session["id"].as_str().unwrap();
            let stream = app.streams.lock().await.get(id).unwrap().clone();
            tokio::time::timeout(Duration::from_secs(10), async {
                while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            assert!(stream.error.lock().await.is_none());
            let copied = stream.dir.join("v0.m3u8");
            let probed = media::inspect(&app, &copied).await.unwrap();
            assert_eq!(probed.tracks("audio")[0].codec_name, codec);
            assert_eq!(probed.tracks("audio")[0].channels, 6);
            // Decode every channel and compare against the original samples.
            let decoded = |input: &Path| {
                let output = std::process::Command::new("ffmpeg")
                    .args(["-v", "error", "-i"])
                    .arg(input)
                    .args(["-map", "0:a:0", "-c:a", "pcm_s24le", "-f", "md5", "-"])
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{codec}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(output.stdout.starts_with(b"MD5="));
                output.stdout
            };
            assert_eq!(
                decoded(&copied),
                decoded(&path),
                "{codec}: decoded surround changed"
            );
            assert_eq!(
                request(
                    &router,
                    "DELETE",
                    &format!("/api/v1/playback/{id}"),
                    Some(&token),
                    None
                )
                .await
                .0,
                200
            );
        }
        // Stereo and mono AAC-only browsers; DTS also proves the mono fold-down.
        let limits: &[u32] = if name == "dts" { &[2, 1] } else { &[2] };
        for &limit in limits {
            let mut body = json!({"Mode":"auto","Capabilities":{
                "containers":["mov","mp4","m4a","3gp","3g2","mj2"],
                "video_codecs":["h264"], "audio_codecs":["aac"], "hdr":false,
                "max_audio_channels":limit,
            }});
            if matches!(codec, "ac3" | "eac3") {
                // Advertise surround transport but reject this source layout.
                // A six-channel limit leaves the layout as the deciding factor.
                body["Capabilities"]["hls_audio_passthrough"] = json!([codec]);
                body["Capabilities"]["max_audio_channels"] = json!(6);
                body["Capabilities"]["source_audio_layouts"] = json!(["stereo"]);
            }
            if codec == "aac" {
                body["Capabilities"]["containers"] = json!(["matroska", "webm"]);
                body["Capabilities"]["max_audio_channels"] = json!(8);
                body["Capabilities"]["source_audio_profiles"] = json!({"aac":["HE-AAC"]});
            }
            let (status, session) = request(
                &router,
                "POST",
                &format!("/api/v1/items/{item}/playback"),
                Some(&token),
                Some(body),
            )
            .await;
            assert_eq!(status, 201, "{name}: {session}");
            assert_eq!(session["mode"], "remux", "{name}: {session}");
            let id = session["id"].as_str().unwrap().to_owned();
            let stream = app.streams.lock().await.get(&id).unwrap().clone();
            tokio::time::timeout(Duration::from_secs(60), async {
                while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            let failure = stream.error.lock().await.clone();
            assert!(failure.is_none(), "{name}: {failure:?}");
            let output = stream.dir.join("v0.m3u8");
            let converted = media::inspect(&app, &output).await.unwrap();
            assert_eq!(converted.tracks("audio")[0].codec_name, "aac");
            if codec == "aac" {
                assert_eq!(converted.tracks("audio")[0].profile, "LC");
            }
            assert_eq!(converted.tracks("audio")[0].channels, limit, "{name}");
            let args = [
                "-v",
                "error",
                "-i",
                output.to_str().unwrap(),
                "-map",
                "0:a:0",
                "-af",
                "atrim=start=1:duration=0.5",
                "-ar",
                "48000",
                "-f",
                "f32le",
                "pipe:1",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            let pcm = media::process(
                &app,
                "ffmpeg",
                args,
                None,
                Duration::from_secs(30),
                1 << 20,
                app.cancel.child_token(),
            )
            .await
            .unwrap();
            let samples: Vec<f64> = pcm
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f64::from(f32::from_le_bytes(*b)))
                .collect();
            let width = limit as usize;
            assert!(samples.len() >= 23_000 * width, "{name}: short audio");
            assert!(
                samples.iter().all(|s| s.is_finite() && s.abs() < 0.98),
                "{name}: nonfinite or clipped audio"
            );
            let amplitude = |channel: usize, hz: f64| {
                let signal: Vec<_> = samples.iter().skip(channel).step_by(width).collect();
                let (mut re, mut im) = (0.0, 0.0);
                for (n, sample) in signal.iter().enumerate() {
                    let phase = std::f64::consts::TAU * hz * n as f64 / 48_000.0;
                    re += *sample * phase.cos();
                    im += *sample * phase.sin();
                }
                2.0 * f64::hypot(re, im) / signal.len() as f64
            };
            for channel in &channels {
                let hz = tone(channel);
                if width == 1 {
                    let level = amplitude(0, hz);
                    if *channel == "LFE" {
                        assert!(level < 0.01, "{name} mono: LFE {level:.3}");
                    } else {
                        assert!(level > 0.01, "{name} mono: {channel} missing {level:.3}");
                    }
                    continue;
                }
                let (left, right) = (amplitude(0, hz), amplitude(1, hz));
                let detail = format!("{name}: {channel} L={left:.3} R={right:.3}");
                match *channel {
                    "FL" | "BL" | "SL" => assert!(left > 0.02 && right < 0.005, "{detail}"),
                    "FR" | "BR" | "SR" => assert!(right > 0.02 && left < 0.005, "{detail}"),
                    "FC" => assert!(
                        left > 0.02 && right > 0.02 && (left - right).abs() < 0.2 * left.max(right),
                        "{detail}"
                    ),
                    _ => assert!(left < 0.01 && right < 0.01, "{detail}"),
                }
            }
            assert_eq!(
                request(
                    &router,
                    "DELETE",
                    &format!("/api/v1/playback/{id}"),
                    Some(&token),
                    None
                )
                .await
                .0,
                200
            );
        }
    }
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "generated legacy container corpus requires FFmpeg MPEG-1/2, WMV2, FLV, Theora, AV1 (SVT), HEVC and their audio encoders; software acceptance"]
async fn real_legacy_container_corpus_converts_with_exact_timeline_and_sync() {
    const FPS: f64 = 24.0;
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    let media_dir = std::fs::canonicalize(root.path().join("media")).unwrap();
    let bars = (0..16)
        .map(|bit| {
            format!(
                "drawbox=x={}:y=0:w=26:h=240:color=white:t=fill:enable='gt(bitand(n\\,{})\\,0)'",
                bit * 26,
                1 << bit
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    // (file, muxer, video encoder args, audio encoder args, expected mode)
    type Case<'a> = (&'a str, &'a str, &'a [&'a str], &'a [&'a str], &'a str);
    let cases: [Case; 9] = [
        (
            "Legacy.mpeg1.mpg",
            "mpeg",
            &["-c:v", "mpeg1video", "-b:v", "2M"],
            &["-c:a", "mp2"],
            "transcode",
        ),
        (
            "Legacy.mpeg2.mpg",
            "vob",
            &["-c:v", "mpeg2video", "-b:v", "3M", "-g", "60"],
            &["-c:a", "ac3"],
            "transcode",
        ),
        (
            "Legacy.mpeg2.ts",
            "mpegts",
            &["-c:v", "mpeg2video", "-b:v", "3M", "-g", "60"],
            &["-c:a", "ac3"],
            "transcode",
        ),
        (
            "Legacy.wmv2.wmv",
            "asf",
            &["-c:v", "wmv2", "-b:v", "2M"],
            &["-c:a", "wmav2"],
            "transcode",
        ),
        (
            "Legacy.sorenson.flv",
            "flv",
            &["-c:v", "flv", "-b:v", "2M"],
            &["-c:a", "libmp3lame", "-ar", "44100"],
            "transcode",
        ),
        (
            "Legacy.h264.flv",
            "flv",
            &["-c:v", "libx264", "-preset", "ultrafast", "-g", "24"],
            &["-c:a", "aac"],
            "remux",
        ),
        (
            "Legacy.theora.ogv",
            "ogg",
            &["-c:v", "libtheora", "-q:v", "7"],
            &["-c:a", "libvorbis"],
            "transcode",
        ),
        (
            "Legacy.av1.mkv",
            "matroska",
            &["-c:v", "libsvtav1", "-preset", "12", "-g", "48"],
            &["-c:a", "libopus"],
            "transcode",
        ),
        (
            "Legacy.hevc.mp4",
            "mp4",
            &[
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error",
            ],
            &["-c:a", "aac"],
            "transcode",
        ),
    ];
    for (name, muxer, video, audio, expected_mode) in cases {
        let path = media_dir.join(name);
        let status = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "color=black:size=416x240:rate=24,{bars},format=yuv420p"
            ))
            .args([
                "-f",
                "lavfi",
                "-i",
                "aevalsrc='0.3*lt(mod(t\\,1)\\,0.1)*sin(2*PI*800*t)':s=48000:c=stereo",
                "-t",
                "10",
                "-threads",
                "2",
            ])
            .args(video)
            .args(audio)
            .args(["-f", muxer])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "{name}: fixture encode failed");
        let stored = path.to_string_lossy().into_owned();
        app.db
            .call(move |c| {
                c.execute(
                    "UPDATE media_files SET path=? WHERE item_id=?",
                    rusqlite::params![stored, item],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        // Mid-GOP and just past a keyframe (MPEG-2 fixtures use a 2.5 s GOP).
        for requested in [0.0, 4.3, 5.02] {
            let (status, session) = request(
                &router,
                "POST",
                &format!("/api/v1/items/{item}/playback"),
                Some(&token),
                Some(json!({"Mode":"auto","Start":requested,"Capabilities":{"containers":["mov","mp4","m4a","3gp","3g2","mj2","hls"],"video_codecs":["h264"],"audio_codecs":["aac"],"hdr":false,"max_audio_channels":2}})),
            )
            .await;
            assert_eq!(status, 201, "{name}: {session}");
            assert_eq!(session["mode"], expected_mode, "{name}: {session}");
            let start = session["start"].as_f64().unwrap();
            let case = format!("{name} requested {requested} reported {start}");
            assert!(
                start <= requested + 0.002 && start > requested - 2.2,
                "{case}"
            );
            let id = session["id"].as_str().unwrap().to_owned();
            let stream = app.streams.lock().await.get(&id).unwrap().clone();
            tokio::time::timeout(Duration::from_secs(120), async {
                while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{case}: conversion did not finish"));
            let failure = stream.error.lock().await.clone();
            assert!(failure.is_none(), "{case}: {failure:?}");
            let output = stream.dir.join("v0.m3u8");
            let converted = media::inspect(&app, &output).await.unwrap();
            assert_eq!(converted.video().unwrap().codec_name, "h264", "{case}");
            assert_eq!(converted.tracks("audio")[0].codec_name, "aac", "{case}");
            let probe = media::process(
                &app,
                "ffprobe",
                [
                    "-v",
                    "error",
                    "-show_entries",
                    "format=start_time",
                    "-of",
                    "csv=p=0",
                    output.to_str().unwrap(),
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
                None,
                Duration::from_secs(30),
                4096,
                app.cancel.child_token(),
            )
            .await
            .unwrap();
            let zero = String::from_utf8_lossy(&probe)
                .trim()
                .parse::<f64>()
                .unwrap();
            let first = coded_frame(&app, &output, zero).await;
            assert!(
                (f64::from(first) / FPS - start).abs() <= 2.0 / FPS + 0.05,
                "{case}: stream begins at frame {first}"
            );
            if expected_mode == "transcode" {
                // Converted audio and video begin together (no dropped lead-in).
                let starts = media::process(
                    &app,
                    "ffprobe",
                    [
                        "-v",
                        "error",
                        "-show_entries",
                        "stream=start_time",
                        "-of",
                        "csv=p=0",
                        stream.dir.join("v0-0.ts").to_str().unwrap(),
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                    None,
                    Duration::from_secs(30),
                    4096,
                    app.cancel.child_token(),
                )
                .await
                .unwrap();
                let starts = String::from_utf8_lossy(&starts)
                    .lines()
                    .filter_map(|l| l.trim().trim_end_matches(',').parse::<f64>().ok())
                    .collect::<Vec<_>>();
                // Program and stream sections both list each stream's start.
                let spread = starts.iter().copied().fold(f64::MIN, f64::max)
                    - starts.iter().copied().fold(f64::MAX, f64::min);
                assert!(
                    starts.len() >= 2 && spread < 0.1,
                    "{case}: stream starts {starts:?}"
                );
            }
            let skip = requested - start;
            for at in [skip + 0.4, skip + 2.4] {
                let frame = coded_frame(&app, &output, zero + at).await;
                let error = f64::from(frame) / FPS - (start + at);
                assert!(
                    error.abs() <= 2.0 / FPS + 0.05,
                    "{case}: at {at} frame {frame} error {error:+.3}s"
                );
                let (onset, tone) = beep_onset(&app, &output, zero + at).await;
                let beep = f64::from(coded_frame(&app, &output, zero + at + onset).await) / FPS;
                let drift = beep - beep.round();
                assert!(
                    drift.abs() <= 2.0 / FPS + 0.01,
                    "{case}: at {at} beep at source {beep:.3} drift {drift:+.3}s"
                );
                assert!((tone - 800.0).abs() < 50.0, "{case}: tone {tone}");
            }
            assert_eq!(
                request(
                    &router,
                    "DELETE",
                    &format!("/api/v1/playback/{id}"),
                    Some(&token),
                    None
                )
                .await
                .0,
                200
            );
        }
    }
    app.shutdown().await;
}

#[tokio::test]
async fn library_roots_cannot_nest_in_either_direction() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let media = std::fs::canonicalize(root.path()).unwrap().join("media");
    for dir in ["shows/kids", "films"] {
        std::fs::create_dir_all(media.join(dir)).unwrap();
    }
    let add = |path: std::path::PathBuf| {
        let router = router.clone();
        let token = token.clone();
        async move {
            request(
                &router,
                "POST",
                "/api/v1/libraries",
                Some(&token),
                Some(json!({"Name":"lib","Kind":"tv","Path":path})),
            )
            .await
            .0
        }
    };
    assert_eq!(add(media.join("shows")).await, 201);
    // Child, parent and the same root all overlap the existing library.
    assert_eq!(add(media.join("shows/kids")).await, 409);
    assert_eq!(add(media.clone()).await, 409);
    assert_eq!(add(media.join("shows")).await, 409);
    // A sibling, including one sharing a name prefix, does not.
    assert_eq!(add(media.join("films")).await, 201);
    std::fs::create_dir_all(media.join("shows-extra")).unwrap();
    assert_eq!(add(media.join("shows-extra")).await, 201);
    app.shutdown().await;
}

#[tokio::test]
async fn configured_setup_is_rejected_before_body_validation() {
    let root = TempDir::new().unwrap();
    let (app, router, _) = setup(&root).await;
    // An invalid password would be 400 if setup still reached account creation.
    for body in [
        json!({"Name":"second","Password":"short"}),
        json!({"Name":"second","Password":"test-password-123"}),
    ] {
        assert_eq!(
            request(&router, "POST", "/api/v1/setup", None, Some(body))
                .await
                .0,
            409
        );
    }
    app.shutdown().await;
}

#[tokio::test]
async fn list_names_are_limited_by_characters_not_bytes() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    for (count, status) in [(200, 201), (201, 400)] {
        assert_eq!(
            request(
                &router,
                "POST",
                "/api/v1/lists",
                Some(&token),
                Some(json!({"Kind":"playlist","Name":"é".repeat(count),"ItemIDs":[]}))
            )
            .await
            .0,
            status,
            "{count} two-byte characters"
        );
    }
    app.shutdown().await;
}

#[tokio::test]
async fn music_search_folds_unicode_case() {
    let root = TempDir::new().unwrap();
    let (app, _, _) = setup(&root).await;
    let (found, missing, null): (bool, bool, Option<String>) = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT instr(ovl_lower('Ébène ÑANDÚ Straße'),ovl_lower('ébène ñandú')) > 0,
                        instr(ovl_lower('Ébène'),ovl_lower('ebene')) > 0,
                        ovl_lower(NULL)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .await
        .unwrap();
    assert!(found, "non-ASCII letters must match across case");
    assert!(!missing, "case folding must not strip accents");
    assert_eq!(null, None);
    app.shutdown().await;
}

#[tokio::test]
async fn trickled_request_body_hits_the_total_deadline() {
    let root = TempDir::new().unwrap();
    let app = App::open(config(root.path())).unwrap();
    let router = app.router();
    // One byte per second never trips an idle timeout; the total deadline must.
    let trickle = futures_util::stream::unfold((), |()| async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        Some((
            Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b" ")),
            (),
        ))
    });
    let started = std::time::Instant::now();
    let response = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/setup")
                .header("X-OVL-Request", "1")
                .header("Content-Type", "application/json")
                .body(Body::from_stream(trickle))
                .unwrap(),
        )
        .await
        .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert!(
        elapsed >= ovl_server::api::BODY_DEADLINE
            && elapsed < ovl_server::api::BODY_DEADLINE + Duration::from_secs(5),
        "{elapsed:?}"
    );
    assert_eq!(
        app.db
            .call(|c| Ok(c.query_row("SELECT count(*) FROM users", [], |r| r.get::<_, i64>(0))?))
            .await
            .unwrap(),
        0
    );
    app.shutdown().await;
}

fn ffmpeg(args: &[&str]) {
    let status = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y"])
        .args(args)
        .status()
        .expect("ffmpeg is required");
    assert!(status.success(), "ffmpeg {args:?}");
}

/// Registers one file as the only item of a new library and returns its id.
async fn add_file(app: &Arc<App>, dir: &Path, file: &Path, music: bool) -> i64 {
    let (dir, file) = (
        dir.to_string_lossy().into_owned(),
        file.to_string_lossy().into_owned(),
    );
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('Library',?,'movie')",
                [dir],
            )?;
            let lib = c.last_insert_rowid();
            if music {
                c.execute(
                    "INSERT INTO ovl_music_libraries(library_id) VALUES(?)",
                    [lib],
                )?;
            }
            c.execute(
                "INSERT INTO items(title,series,season,episode) VALUES('Track','',0,0)",
                [],
            )?;
            let item = c.last_insert_rowid();
            c.execute(
                "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,1)",
                rusqlite::params![item, lib, file],
            )?;
            Ok(item)
        })
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires FFmpeg/FFprobe; software acceptance"]
async fn real_id3_uslt_lyrics_are_read_without_a_sidecar() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("music");
    std::fs::create_dir(&dir).unwrap();
    let bare = root.path().join("bare.mp3");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=1",
        "-c:a",
        "libmp3lame",
        "-id3v2_version",
        "0",
        bare.to_str().unwrap(),
    ]);
    // ID3v2.3 with one USLT frame: Latin-1, language "eng", descriptor "Verse".
    let mut frame = vec![0u8];
    frame.extend(b"engVerse\0Embedded line one\nEmbedded line two");
    let mut tag = b"ID3\x03\x00\x00".to_vec();
    let size = 10 + frame.len();
    tag.extend([
        (size >> 21) as u8 & 0x7f,
        (size >> 14) as u8 & 0x7f,
        (size >> 7) as u8 & 0x7f,
        size as u8 & 0x7f,
    ]);
    tag.extend(b"USLT");
    tag.extend((frame.len() as u32).to_be_bytes());
    tag.extend([0, 0]);
    tag.extend(frame);
    tag.extend(std::fs::read(&bare).unwrap());
    let track = dir.join("Track.mp3");
    std::fs::write(&track, tag).unwrap();
    let id = add_file(&app, &dir, &track, true).await;
    let (status, body) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{id}/lyrics"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        json!({"lines":[{"time_ms":null,"text":"Embedded line one"},{"time_ms":null,"text":"Embedded line two"}]})
    );
    assert!(!dir.join("Track.lrc").exists() && !dir.join("Track.txt").exists());
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg/FFprobe; software acceptance"]
async fn real_playlist_disguised_as_media_cannot_read_outside_the_library() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let canonical = std::fs::canonicalize(root.path()).unwrap();
    let (dir, outside) = (canonical.join("library"), canonical.join("outside"));
    std::fs::create_dir(&dir).unwrap();
    std::fs::create_dir(&outside).unwrap();
    let secret = outside.join("secret.ts");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=64x64:rate=10",
        "-t",
        "2",
        "-c:v",
        "libx264",
        "-f",
        "mpegts",
        secret.to_str().unwrap(),
    ]);
    // Unconfined FFprobe detects this as HLS and opens the outside segment.
    let evil = dir.join("Evil.mkv");
    std::fs::write(
        &evil,
        format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\n{}\n#EXT-X-ENDLIST\n",
            secret.display()
        ),
    )
    .unwrap();
    let id = add_file(&app, &dir, &evil, false).await;
    let (status, body) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{id}/probe"),
        Some(&token),
        None,
    )
    .await;
    assert_ne!(status, 200, "probe followed the playlist: {body}");
    for mode in ["remux", "transcode"] {
        let (status, body) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{id}/playback"),
            Some(&token),
            Some(json!({"Mode":mode})),
        )
        .await;
        assert!(
            !status.is_success(),
            "{mode} started from the playlist: {body}"
        );
    }
    app.shutdown().await;
}

#[test]
fn every_encode_input_is_rebound_to_its_own_inherited_handle() {
    let source = Path::new("/library/Movie.mkv");
    let info = |subtitle: &str| -> media::Info {
        serde_json::from_value(json!({"streams":[
            {"index":0,"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p","width":1920,"height":1080},
            {"index":1,"codec_type":"audio","codec_name":"aac","channels":2},
            {"index":2,"codec_type":"subtitle","codec_name":subtitle}],
            "format":{"format_name":"matroska","duration":"600","start_time":"0"}}))
        .unwrap()
    };
    let cases = [
        ("remux", None, false, "subrip", 1),
        ("transcode", None, false, "subrip", 1),
        ("transcode", Some(0), false, "hdmv_pgs_subtitle", 2),
        ("transcode", Some(0), true, "subrip", 0),
    ];
    for (mode, subtitle, adaptive, codec, inputs) in cases {
        let info = info(codec);
        let b = Playback {
            mode: mode.into(),
            subtitle,
            adaptive,
            start: 30.0,
            ..Default::default()
        };
        let variants = playback::ladder(1920, 1080, adaptive && mode == "transcode");
        let args = playback::encoding_args(source, &b, &info, &variants);
        let (bound, handles) = playback::bind_input_args(args, source).unwrap();
        let source = source.to_string_lossy();
        assert!(
            !bound.iter().any(|a| a.contains(source.as_ref())),
            "{bound:?}"
        );
        assert!(
            !bound.iter().any(|a| a.contains("filename=source")),
            "{bound:?}"
        );
        let named: Vec<String> = bound
            .iter()
            .flat_map(|a| a.split(['=', ':', ' ', ';', ',', '[', ']']))
            .filter(|p| p.starts_with("/dev/fd/"))
            .map(str::to_owned)
            .collect();
        let expected: Vec<String> = (3..3 + handles.len())
            .map(|fd| format!("/dev/fd/{fd}"))
            .collect();
        let mut seen = named.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), named.len(), "a handle is shared: {named:?}");
        assert_eq!(seen, expected, "{mode} {codec} adaptive={adaptive}");
        let rebound_inputs = bound.windows(2).filter(|w| w[0] == "-i").count();
        if inputs > 0 {
            assert_eq!(rebound_inputs, inputs, "{bound:?}");
        } else {
            // One input plus one text-subtitle filter per rendition, each on
            // the extracted subtitle file rather than library media.
            assert_eq!(rebound_inputs, 1);
            let mut kinds = vec![playback::Handle::Media];
            kinds.extend(std::iter::repeat_n(
                playback::Handle::Subtitle,
                variants.len(),
            ));
            assert_eq!(handles, kinds, "{bound:?}");
        }
        // Library media is only ever named by a confined `-i`; libass's
        // unconfined `subtitles` filter names only extracted subtitle files.
        for (slot, kind) in handles.iter().enumerate() {
            let fd = format!("/dev/fd/{}", 3 + slot);
            let by_input = bound.windows(2).any(|w| w[0] == "-i" && w[1] == fd);
            let by_filter = bound
                .iter()
                .any(|a| a.contains(&format!("subtitles=filename={fd}:")));
            assert_eq!(
                (by_input, by_filter),
                (
                    *kind == playback::Handle::Media,
                    *kind == playback::Handle::Subtitle
                ),
                "{fd} {kind:?}: {bound:?}"
            );
        }
        for w in bound.windows(2).filter(|w| w[0] == "-i") {
            assert!(w[1].starts_with("/dev/fd/"), "{w:?}");
        }
        for (i, w) in bound.iter().enumerate().filter(|(_, a)| *a == "-i") {
            assert_eq!(
                bound[i - 4..i],
                [
                    "-protocol_whitelist".to_string(),
                    "file".into(),
                    "-format_whitelist".into(),
                    "mov,matroska,avi,mpegts,mpeg,mpegvideo,flv,asf,ogg,mp3,flac,wav,aac".into()
                ],
                "{w}"
            );
        }
    }
    // Fails closed on any input other than the authorized media.
    let foreign = vec!["-i".into(), "/elsewhere.mkv".into()];
    assert!(playback::bind_input_args(foreign, source).is_err());
}

/// Writes a 6 s 640x360 black MP4 with a 440 Hz tone and one text cue
/// ("HELLO", 1–3 s) in the given subtitle codec, plus optional extra inputs.
fn write_captioned_mp4(root: &Path, codec: &str, extra: &[&str]) -> std::path::PathBuf {
    let srt = root.join("cue.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,000\nHELLO\n").unwrap();
    let path = std::fs::canonicalize(root.join("media/Example.S01E01.mp4")).unwrap();
    let mut command = std::process::Command::new("ffmpeg");
    command.args([
        "-nostdin",
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=black:size=640x360:rate=12",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440",
    ]);
    command.arg("-i").arg(&srt).args(extra).args([
        "-t", "6", "-map", "0:v", "-map", "1:a", "-map", "2:s", "-c:v", "libx264", "-c:a", "aac",
        "-c:s", codec,
    ]);
    assert!(command.arg(&path).status().unwrap().success());
    path
}
/// Bright pixels in the lower third of the decoded frame at `at` seconds.
async fn caption_pixels(app: &Arc<App>, output: &Path, at: f64) -> usize {
    let rgb = media::process(
        app,
        "ffmpeg",
        [
            "-v",
            "error",
            "-i",
            output.to_str().unwrap(),
            "-ss",
            &at.to_string(),
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        None,
        Duration::from_secs(15),
        1 << 20,
        app.cancel.child_token(),
    )
    .await
    .unwrap();
    assert_eq!(rgb.len(), 640 * 360 * 3);
    rgb[240 * 640 * 3..]
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| p.iter().all(|v| *v > 200))
        .count()
}

#[tokio::test]
#[ignore = "requires FFmpeg with libx264, libass, AAC and mov_text, and a system sans font (MP4 carries no font attachment); software acceptance"]
async fn mp4_text_burn_in_converts_through_confined_extraction() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup_retained(&root).await;
    let item = add_media(&app, root.path()).await;
    write_captioned_mp4(root.path(), "mov_text", &[]);
    for start in [0.0, 1.5] {
        let (status, session) = request(
            &router,
            "POST",
            &format!("/api/v1/items/{item}/playback"),
            Some(&token),
            Some(json!({"Mode":"transcode","Subtitle":0,"Start":start})),
        )
        .await;
        assert_eq!(status, 201, "{session}");
        let id = session["id"].as_str().unwrap();
        let stream = app.streams.lock().await.get(id).unwrap().clone();
        tokio::time::timeout(Duration::from_secs(60), async {
            while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let failure = stream.error.lock().await.clone();
        assert!(failure.is_none(), "{failure:?}");
        // MP4 text cannot be stored in Matroska as is; it was converted to ASS.
        let extracted = media::inspect(&app, &stream.dir.join("subtitle.mkv"))
            .await
            .unwrap();
        assert_eq!(extracted.tracks("subtitle").len(), 1);
        assert_eq!(extracted.tracks("subtitle")[0].codec_name, "ass");
        assert!(extracted.video().is_none());
        let output = stream.dir.join("v0.m3u8");
        let (shown, hidden) = if start == 0.0 { (1.5, 4.0) } else { (0.5, 2.5) };
        let lit = caption_pixels(&app, &output, shown).await;
        assert!(lit > 100, "start {start}: caption missing ({lit} px)");
        let dark = caption_pixels(&app, &output, hidden).await;
        assert!(
            dark < 10,
            "start {start}: caption outside its cue ({dark} px)"
        );
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
    }
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg with libx264 and SubRip; software acceptance"]
async fn text_burn_in_fails_closed_when_extraction_exceeds_the_quota() {
    let root = TempDir::new().unwrap();
    // Smaller than the font attachment, so the extraction cannot fit.
    let (app, router, token) = setup_with(
        &root,
        Config {
            transcode_bytes: 600,
            stream_idle: Duration::from_secs(600),
            watch: None,
            recordings: None,
            max_recordings: 2,
            recording_keep: None,
            ..config(root.path())
        },
    )
    .await;
    let item = add_media(&app, root.path()).await;
    std::fs::rename(
        root.path().join("media/Example.S01E01.mp4"),
        root.path().join("media/Example.S01E01.mkv.tmp"),
    )
    .unwrap();
    let font = root.path().join("font.ttf");
    std::fs::write(&font, include_bytes!("fixtures/OVLFixtureBars.ttf")).unwrap();
    // A Matroska source carrying the font; keep the registered .mp4 name.
    let mkv = root.path().join("captioned.mkv");
    let srt = root.path().join("cue.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,000\nHELLO\n").unwrap();
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=black:size=640x360:rate=12",
        ])
        .arg("-i")
        .arg(&srt)
        .args([
            "-t", "6", "-map", "0:v", "-map", "1:s", "-c:v", "libx264", "-c:s", "srt",
        ])
        .arg("-attach")
        .arg(&font)
        .args(["-metadata:s:t", "mimetype=font/ttf"])
        .arg(&mkv)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::remove_file(root.path().join("media/Example.S01E01.mkv.tmp")).unwrap();
    std::fs::rename(&mkv, root.path().join("media/Example.S01E01.mp4")).unwrap();
    let (status, session) = request(
        &router,
        "POST",
        &format!("/api/v1/items/{item}/playback"),
        Some(&token),
        Some(json!({"Mode":"transcode","Subtitle":0})),
    )
    .await;
    assert_eq!(status, 201, "{session}");
    let id = session["id"].as_str().unwrap();
    let stream = app.streams.lock().await.get(id).unwrap().clone();
    tokio::time::timeout(Duration::from_secs(30), async {
        while !stream.finished.load(std::sync::atomic::Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // FFmpeg's `-fs` stop or the 1 s workspace sampler, whichever sees the
    // oversized output first, records the failure. The extraction precedes
    // the conversion, so no playlist or segment is ever written.
    let failure = stream.error.lock().await.clone();
    assert!(
        failure.as_deref().is_some_and(|e| [
            "extracted subtitle exceeds the workspace quota",
            "transcoding stopped: storage or idle limit reached"
        ]
        .contains(&e)),
        "{failure:?}"
    );
    if !stream.cancel.is_cancelled() {
        let (status, body) = request(
            &router,
            "GET",
            session["url"].as_str().unwrap(),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, 502, "{body}");
        assert_eq!(
            request(
                &router,
                "DELETE",
                &format!("/api/v1/playback/{id}"),
                Some(&token),
                None
            )
            .await
            .0,
            200
        );
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        while !app.streams.lock().await.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(!stream.dir.exists());
    app.shutdown().await
}

#[test]
fn text_subtitle_extraction_reads_only_a_confined_input() {
    let info: media::Info = serde_json::from_value(json!({"streams":[
        {"index":0,"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p","width":640,"height":360},
        {"index":1,"codec_type":"subtitle","codec_name":"subrip"},
        {"index":2,"codec_type":"subtitle","codec_name":"mov_text"},
        {"index":3,"codec_type":"subtitle","codec_name":"ass"}],
        "format":{"format_name":"matroska","duration":"60","start_time":"0"}}))
    .unwrap();
    for (index, codec) in [(0, "copy"), (1, "ass"), (2, "copy"), (9, "ass")] {
        let args = playback::subtitle_extraction_args(&info, index, 4096, true);
        let inputs: Vec<usize> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == "-i")
            .map(|(i, _)| i)
            .collect();
        assert_eq!(inputs.len(), 1, "{args:?}");
        let i = inputs[0];
        assert_eq!(args[i + 1], "/dev/fd/3");
        assert_eq!(
            args[i - 4..i],
            [
                "-protocol_whitelist".to_string(),
                "file".into(),
                "-format_whitelist".into(),
                "mov,matroska,avi,mpegts,mpeg,mpegvideo,flv,asf,ogg,mp3,flac,wav,aac".into()
            ]
        );
        let after = |flag: &str| {
            args.windows(2)
                .filter(|w| w[0] == flag)
                .map(|w| w[1].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(after("-map"), [format!("0:s:{index}"), "0:t?".into()]);
        assert_eq!(after("-c:s"), [codec]);
        assert_eq!(after("-c:t"), ["copy"]);
        assert_eq!(after("-fs"), ["4096"]);
        assert_eq!(after("-f"), ["matroska"]);
        assert!(args.contains(&"-copyts".into()));
        // Written relative to the session directory, never to a library path.
        assert_eq!(args.last().unwrap(), "subtitle.mkv");
        // The retry without attachments maps and copies only the track.
        let bare = playback::subtitle_extraction_args(&info, index, 4096, false);
        assert!(!bare.iter().any(|a| a.starts_with("0:t") || a == "-c:t"));
        assert!(bare.contains(&format!("0:s:{index}")));
    }
}

async fn scan_and_wait(app: &Arc<App>) {
    ovl_server::scan::start(app.clone()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while app.scans.available_permits() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn nfo_sidecars_are_read_only_from_regular_files_inside_the_root() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    add_media(&app, root.path()).await;
    let media = root.path().join("media");
    let outside = root.path().join("outside.nfo");
    std::fs::write(
        &outside,
        "<episodedetails><title>Leaked title</title></episodedetails>",
    )
    .unwrap();
    std::fs::write(media.join("Linked.S01E02.mkv"), b"linked").unwrap();
    std::os::unix::fs::symlink(&outside, media.join("Linked.S01E02.nfo")).unwrap();
    // A FIFO must neither block the scan nor be read as metadata.
    std::fs::write(media.join("Fifo.S01E03.mkv"), b"fifo").unwrap();
    let fifo = std::ffi::CString::new(media.join("Fifo.S01E03.nfo").to_string_lossy().into_owned())
        .unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
    std::fs::write(media.join("Plain.S01E04.mkv"), b"plain").unwrap();
    std::fs::write(
        media.join("Plain.S01E04.nfo"),
        "<episodedetails><title>Inside title</title></episodedetails>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&token), None).await;
    let titles: Vec<_> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(titles.len(), 4, "{titles:?}");
    assert!(titles.iter().any(|t| t == "Inside title"), "{titles:?}");
    assert!(!titles.iter().any(|t| t == "Leaked title"), "{titles:?}");
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn failed_music_probes_do_not_starve_later_tracks() {
    use std::os::unix::fs::PermissionsExt;
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("music");
    std::fs::create_dir(&dir).unwrap();
    // More unreadable tracks than one scan's probe budget of 256.
    for n in 0..300 {
        let track = dir.join(format!("{n:03}.mp3"));
        std::fs::write(&track, b"unreadable").unwrap();
        std::fs::set_permissions(&track, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    if std::fs::File::open(dir.join("000.mp3")).is_ok() {
        eprintln!("skipped: permissions do not block this user (root?)");
        return;
    }
    let (status, library) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&token),
        Some(json!({"Name":"Music","Path":dir,"Kind":"music"})),
    )
    .await;
    assert_eq!(status, 201, "{library}");
    let failures = |app: Arc<App>| async move {
        app.db
            .call(|c| {
                Ok(
                    c.query_row("SELECT count(*) FROM ovl_music_probe_failures", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .await
            .unwrap()
    };
    scan_and_wait(&app).await;
    assert_eq!(failures(app.clone()).await, 256);
    // The next scan skips recorded failures and reaches the remaining tracks.
    scan_and_wait(&app).await;
    assert_eq!(failures(app.clone()).await, 300);
    // A changed file is probed again.
    let first = dir.join("000.mp3");
    std::fs::set_permissions(&first, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::write(&first, b"changed and still not audio").unwrap();
    std::fs::set_permissions(&first, std::fs::Permissions::from_mode(0o000)).unwrap();
    let stale = |app: Arc<App>| async move {
        app.db
            .call(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM ovl_music_probe_failures p JOIN media_files f ON f.id=p.file_id
                      WHERE p.mtime<>f.mtime OR p.size<>f.size",
                    [],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap()
    };
    scan_and_wait(&app).await;
    assert_eq!(stale(app.clone()).await, 0);
    // Unreadable tracks are skipped for the long delay.
    let soonest = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT min(retry_at) FROM ovl_music_probe_failures",
                [],
                |r| r.get::<_, i64>(0),
            )?)
        })
        .await
        .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(soonest > now + 23 * 3600, "{soonest} vs {now}");
    for n in 0..300 {
        let _ = std::fs::set_permissions(
            dir.join(format!("{n:03}.mp3")),
            std::fs::Permissions::from_mode(0o644),
        );
    }
    app.shutdown().await;
}

/// Registers a session that owns `transcodes/<id>` without running FFmpeg.
async fn register_session(app: &Arc<App>, id: &str) -> std::path::PathBuf {
    let dir = app.config.data.join("transcodes").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let (_, done) = tokio::sync::watch::channel(false);
    let stream = Arc::new(playback::Stream {
        owner: 1,
        library: 1,
        item: 1,
        live: false,
        started: 0,
        mode: "auto".into(),
        dir: dir.clone(),
        cancel: app.cancel.child_token(),
        done,
        first_request: tokio_util::sync::CancellationToken::new(),
        fmp4: false,
        audio_only: false,
        touched: std::sync::atomic::AtomicI64::new(auth::now()),
        finished: std::sync::atomic::AtomicBool::new(false),
        error: tokio::sync::Mutex::new(None),
        accelerator: tokio::sync::Mutex::new(None),
    });
    app.streams.lock().await.insert(id.to_owned(), stream);
    dir
}

fn age(path: &Path, by: Duration) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - by)
        .unwrap();
}

#[tokio::test]
async fn sweep_removes_only_unowned_workspaces_and_stale_downloads() {
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let transcodes = app.config.data.join("transcodes");
    let artwork = app.config.data.join("artwork");
    std::fs::create_dir_all(&transcodes).unwrap();
    std::fs::create_dir_all(&artwork).unwrap();
    let hex = |c: char| c.to_string().repeat(64);
    // An unowned workspace, a live session's workspace and a foreign name.
    let orphan = transcodes.join(hex('a'));
    std::fs::create_dir(&orphan).unwrap();
    std::fs::write(orphan.join("v0-0.ts"), b"segment").unwrap();
    let live = register_session(&app, &hex('b')).await;
    std::fs::write(live.join("v0-0.ts"), b"segment").unwrap();
    std::fs::create_dir(transcodes.join("keep-me")).unwrap();
    // A server-named symlink must not be followed into its target.
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("precious"), b"data").unwrap();
    std::os::unix::fs::symlink(&outside, transcodes.join(hex('c'))).unwrap();
    // Artwork: a stale and a fresh download, a foreign name and a saved poster.
    let stale = artwork.join(format!("poster-{}", hex('d')));
    let fresh = artwork.join(format!("poster-{}", hex('e')));
    let foreign = artwork.join("poster-notatoken");
    let saved = artwork.join("7.jpg");
    for path in [&stale, &fresh, &foreign, &saved] {
        std::fs::write(path, b"jpeg").unwrap();
    }
    for path in [&stale, &foreign, &saved] {
        age(path, Duration::from_secs(3600));
    }
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(
        swept,
        ovl_server::Swept {
            removed: 2,
            failed: 0,
            uninspected: 0
        }
    );
    assert!(!orphan.exists());
    assert!(!stale.exists());
    assert!(live.join("v0-0.ts").exists(), "live workspace removed");
    assert!(transcodes.join("keep-me").exists());
    assert!(transcodes.join(hex('c')).symlink_metadata().is_ok());
    assert!(outside.join("precious").exists(), "symlink followed");
    for path in [&fresh, &foreign, &saved] {
        assert!(path.exists(), "{}", path.display());
    }
    // Once its session is gone, the workspace is the next sweep's to remove.
    app.streams.lock().await.clear();
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept.removed, 1);
    assert!(!live.exists());
    app.shutdown().await;
}

#[tokio::test]
async fn an_unremovable_workspace_is_retried_and_does_not_block_startup() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: permission bits do not stop root");
        return;
    }
    /// Restores write permission even if an assertion fails first.
    struct Writable(std::path::PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
        }
    }
    let root = TempDir::new().unwrap();
    let (app, router, _token) = setup(&root).await;
    let orphan = app.config.data.join("transcodes").join("f".repeat(64));
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("v0-0.ts"), b"segment").unwrap();
    let _restore = Writable(orphan.clone());
    std::fs::set_permissions(&orphan, std::fs::Permissions::from_mode(0o500)).unwrap();
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(
        swept,
        ovl_server::Swept {
            removed: 0,
            failed: 1,
            uninspected: 0
        }
    );
    assert!(orphan.join("v0-0.ts").exists());
    // A download dated in the future (the clock stepped back) is not stale to
    // maintenance, but a restart removes every abandoned download whatever its
    // time. The restart logs the unremovable leftover instead of refusing to
    // start.
    let download = app
        .config
        .data
        .join("artwork")
        .join(format!("poster-{}", "1".repeat(64)));
    std::fs::create_dir_all(download.parent().unwrap()).unwrap();
    std::fs::write(&download, b"jpeg").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&download)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept.removed, 0);
    assert!(download.exists());
    app.shutdown().await;
    drop((app, router));
    let app = App::open(config(root.path())).unwrap();
    assert!(orphan.exists());
    assert!(!download.exists());
    std::fs::set_permissions(&orphan, std::fs::Permissions::from_mode(0o700)).unwrap();
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept.removed, 1);
    assert!(!orphan.exists());
    app.shutdown().await;
}

#[tokio::test]
async fn uninspectable_cleanup_locations_are_counted_once_per_sweep() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: permission bits do not stop root");
        return;
    }
    /// Restores access even if an assertion fails first.
    struct Readable(Vec<std::path::PathBuf>);
    impl Drop for Readable {
        fn drop(&mut self) {
            for path in &self.0 {
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let transcodes = app.config.data.join("transcodes");
    let artwork = app.config.data.join("artwork");
    let orphan = transcodes.join("7".repeat(64));
    let download = artwork.join(format!("poster-{}", "6".repeat(64)));
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::create_dir_all(&artwork).unwrap();
    std::fs::write(&download, b"jpeg").unwrap();
    age(&download, Duration::from_secs(3600));
    let _restore = Readable(vec![transcodes.clone(), artwork.clone()]);
    for dir in [&transcodes, &artwork] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    // Each unreadable directory is one uninspected location: the transcodes
    // listing failure is not counted again when removal re-checks it.
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(
        swept,
        ovl_server::Swept {
            removed: 0,
            failed: 0,
            uninspected: 2
        }
    );
    for dir in [&transcodes, &artwork] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(orphan.exists() && download.exists());
    // A file where a directory belongs is also uninspected, not an error.
    std::fs::remove_dir_all(&transcodes).unwrap();
    std::fs::write(&transcodes, b"not a directory").unwrap();
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(
        swept,
        ovl_server::Swept {
            removed: 1,
            failed: 0,
            uninspected: 1
        }
    );
    assert!(!download.exists());
    app.shutdown().await;
}

#[tokio::test]
async fn artwork_saves_finish_or_leave_nothing_behind() {
    use std::{
        future::Future,
        task::{Context, Waker},
    };
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let artwork = app.config.data.join("artwork");
    let leftovers = || {
        std::fs::read_dir(&artwork)
            .map(|d| {
                d.flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("poster-"))
                    .count()
            })
            .unwrap_or(0)
    };
    // A failed rename (the destination is a non-empty directory) removes the
    // temporary file and reports the failure.
    std::fs::create_dir_all(artwork.join("5.jpg")).unwrap();
    std::fs::write(artwork.join("5.jpg").join("x"), b"x").unwrap();
    // The save holds the caller's metadata permit until it ends.
    let slots = Arc::new(tokio::sync::Semaphore::new(1));
    let error = media::save_artwork(
        &app,
        5,
        b"jpeg".to_vec(),
        slots.clone().try_acquire_owned().unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        slots.available_permits(),
        1,
        "permit kept after a failed save"
    );
    assert_eq!(error.0, 500);
    assert_eq!(leftovers(), 0);
    assert_eq!(
        std::fs::read(artwork.join("5.jpg").join("x")).unwrap(),
        b"x"
    );
    // A save whose caller goes away right after starting it still completes.
    // Its permit stays taken until the save ends, so abandoned requests cannot
    // pile up unfinished saves beyond the metadata limit.
    let mut save = Box::pin(media::save_artwork(
        &app,
        6,
        b"poster".to_vec(),
        slots.clone().try_acquire_owned().unwrap(),
    ));
    let _ = save.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    drop(save);
    assert_eq!(
        slots.available_permits(),
        0,
        "permit released when the caller went away"
    );
    let saved = artwork.join("6.jpg");
    tokio::time::timeout(Duration::from_secs(5), async {
        while std::fs::read(&saved).ok().as_deref() != Some(b"poster".as_slice())
            || slots.available_permits() == 0
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("abandoned save did not finish and release its permit");
    assert_eq!(leftovers(), 0);
    app.shutdown().await;
}

#[tokio::test]
async fn a_sweep_is_skipped_while_earlier_sweep_work_is_still_running() {
    use std::sync::atomic::Ordering;
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let orphan = app.config.data.join("transcodes").join("9".repeat(64));
    std::fs::create_dir_all(&orphan).unwrap();
    // Stands in for blocking work an earlier sweep abandoned at its bound.
    app.sweeping.store(true, Ordering::Release);
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept, ovl_server::Swept::default());
    assert!(orphan.exists(), "a second sweep ran alongside the first");
    app.sweeping.store(false, Ordering::Release);
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept.removed, 1);
    assert!(!orphan.exists());
    // A completed sweep releases the flag.
    assert!(!app.sweeping.load(Ordering::Acquire));
    app.shutdown().await;
}

/// Holds the stalled listing in the test below until released.
static LISTING_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn stalled_listing(data: &Path) -> ovl_server::Workspaces {
    drop(LISTING_GATE.lock());
    ovl_server::workspace_names(data)
}

#[tokio::test]
// The held guard is the gate that keeps the blocking listing stalled.
#[allow(clippy::await_holding_lock)]
async fn sweep_work_stuck_past_its_bound_keeps_later_sweeps_out() {
    use std::sync::atomic::Ordering;
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let orphan = app.config.data.join("transcodes").join("8".repeat(64));
    std::fs::create_dir_all(&orphan).unwrap();
    let gate = LISTING_GATE.lock().unwrap();
    let error = app
        .sweep_with(
            Duration::from_secs(600),
            Duration::from_millis(50),
            stalled_listing,
        )
        .await
        .unwrap_err();
    assert_eq!(
        (error.0.as_u16(), error.1.as_str()),
        (504, "leftover listing timed out")
    );
    // The stalled listing still runs, so the flag stays set and the next sweep
    // skips instead of stranding another blocking thread.
    assert!(
        app.sweeping.load(Ordering::Acquire),
        "flag cleared at the bound"
    );
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept, ovl_server::Swept::default());
    assert!(orphan.exists());
    // Once the stalled call returns, the flag clears and sweeping resumes.
    drop(gate);
    tokio::time::timeout(Duration::from_secs(5), async {
        while app.sweeping.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("flag not released after the stalled listing returned");
    let swept = app.sweep_orphans(Duration::from_secs(600)).await.unwrap();
    assert_eq!(swept.removed, 1);
    assert!(!orphan.exists());
    app.shutdown().await;
}

/// A listing that names a path outside the workspace directory. Its target
/// lies inside the test's temporary data directory, so if the name filter
/// regresses this deletes only a test file. Never list "..", "/", absolute
/// paths or anything else that could reach outside the temporary directory.
fn hostile_listing(_: &Path) -> ovl_server::Workspaces {
    ovl_server::Workspaces {
        names: vec!["../decoy".into(), "a".repeat(63)],
        uninspected: 0,
    }
}

#[tokio::test]
async fn a_sweep_removes_only_server_generated_workspace_names() {
    let root = TempDir::new().unwrap();
    let (app, _router, _token) = setup(&root).await;
    let transcodes = app.config.data.join("transcodes");
    std::fs::create_dir_all(&transcodes).unwrap();
    // Both inside the temporary data directory.
    let decoy = app.config.data.join("decoy");
    std::fs::create_dir_all(&decoy).unwrap();
    std::fs::write(decoy.join("keep"), b"keep").unwrap();
    let short = transcodes.join("a".repeat(63));
    std::fs::create_dir_all(&short).unwrap();
    let swept = app
        .sweep_with(
            Duration::from_secs(600),
            Duration::from_secs(5),
            hostile_listing,
        )
        .await
        .unwrap();
    assert_eq!(swept, ovl_server::Swept::default());
    assert!(decoy.join("keep").exists(), "swept outside transcodes/");
    assert!(short.exists(), "swept a name that is not server-generated");
    app.shutdown().await;
}

/// IDs of the items a request lists, in order.
async fn listed(router: &Router, path: &str, token: &str) -> Vec<i64> {
    let (status, v) = request(router, "GET", path, Some(token), None).await;
    assert_eq!(status, 200, "{path}: {v}");
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn parental_limits_apply_to_every_item_endpoint_and_existing_sessions() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("films");
    std::fs::create_dir_all(&media).unwrap();
    for name in ["Kids.Show.S01E01.mkv", "Kids.Show.S01E02.mkv", "Plain.mkv"] {
        std::fs::write(media.join(name), b"0123456789").unwrap();
    }
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Films","Path":media,"Kind":"tv"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let library = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    let id_of = async |title: &str| -> i64 {
        let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap_or_else(|| panic!("{title} not indexed: {items}"))["id"]
            .as_i64()
            .unwrap()
    };
    let (kids, grown, plain) = (
        id_of("Kids Show S01E01").await,
        id_of("Kids Show S01E02").await,
        id_of("Plain").await,
    );
    for (item, rating) in [(kids, "TV-G"), (grown, "Rated R")] {
        let (status, v) = request(
            &router,
            "PATCH",
            &format!("/api/v1/items/{item}"),
            Some(&admin),
            Some(json!({"Title":"Rated","Overview":"","OfficialRating":rating})),
        )
        .await;
        assert_eq!(status, 200, "{v}");
    }
    // Music browse applies the same limit; synthetic tags need no media.
    app.db.call(|c| {
        c.execute("INSERT INTO libraries(id,name,path,kind) VALUES(90,'Music','/synthetic-music','movie')", [])?;
        c.execute("INSERT INTO ovl_music_libraries(library_id) VALUES(90)", [])?;
        c.execute("INSERT INTO items(id,title) VALUES(900,'Explicit')", [])?;
        c.execute("INSERT INTO media_files(id,item_id,library_id,path,mtime,size) VALUES(900,900,90,'/synthetic-music/a.mp3',1,1)", [])?;
        c.execute("INSERT INTO ovl_music_tags(file_id,mtime,size,title,artist,album,disc,track) VALUES(900,1,1,'Explicit','Artist','Album',1,1)", [])?;
        c.execute("INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(900,'18',18,'manual')", [])?;
        Ok(())
    }).await.unwrap();
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"child","Password":"test-password-123","Libraries":[library, 90]})),
    )
    .await;
    assert_eq!(status, 201);
    let child = account(&router, "child").await;
    let child_id = request(&router, "GET", "/api/v1/me", Some(&child), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    // Before any limit: everything, with labels.
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&child), None).await;
    assert_eq!(items.as_array().unwrap().len(), 4, "{items}");
    let rated = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == grown)
        .unwrap();
    assert_eq!(rated["official_rating"], "Rated R");
    let (status, list) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&child),
        Some(json!({"Kind":"playlist","Name":"Mine","ItemIDs":[grown, kids]})),
    )
    .await;
    assert_eq!(status, 201, "{list}");
    let list = list["id"].as_i64().unwrap();
    // An existing playback session for the R-rated title.
    let session = "c".repeat(64);
    let dir = app.config.data.join("transcodes").join(&session);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("v0-0.ts"), b"segment").unwrap();
    let (_, done) = tokio::sync::watch::channel(false);
    app.streams.lock().await.insert(
        session.clone(),
        Arc::new(playback::Stream {
            owner: child_id,
            library,
            item: grown,
            live: false,
            started: 0,
            mode: "auto".into(),
            dir: dir.clone(),
            cancel: app.cancel.child_token(),
            done,
            first_request: tokio_util::sync::CancellationToken::new(),
            fmp4: false,
            audio_only: false,
            touched: std::sync::atomic::AtomicI64::new(auth::now()),
            finished: std::sync::atomic::AtomicBool::new(true),
            error: tokio::sync::Mutex::new(None),
            accelerator: tokio::sync::Mutex::new(None),
        }),
    );
    let segment = format!("/api/v1/playback/{session}/v0-0.ts");
    let fetch = async |path: &str, token: &str| {
        router
            .clone()
            .oneshot(
                Request::get(path)
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    };
    assert_eq!(fetch(&segment, &child).await, 200);
    // Baselines: each of these succeeds, or fails for another reason, before
    // the limit; afterwards all report the item as unavailable.
    let telemetry = json!({"Event":"first_frame","DurationMs":10.0,"Mode":"direct"});
    let (status, v) = request(
        &router,
        "POST",
        &format!("/api/v1/items/{grown}/telemetry"),
        Some(&child),
        Some(telemetry.clone()),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let (status, v) = request(
        &router,
        "PUT",
        &format!("/api/v1/items/{grown}/progress"),
        Some(&child),
        Some(json!({"Position":5.0,"Watched":false})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        listed(&router, "/api/v1/items?continue=true", &child).await,
        vec![grown]
    );
    let item_paths = [
        format!("/api/v1/items/{grown}/file"),
        format!("/api/v1/items/{grown}/probe"),
        format!("/api/v1/items/{grown}/artwork"),
        format!("/api/v1/items/{grown}/lyrics"),
        segment.clone(),
    ];
    for path in &item_paths {
        let (_, v) = request(&router, "GET", path, Some(&child), None).await;
        assert_ne!(v["error"], "media unavailable", "{path} before the limit");
    }
    for path in [
        "/api/v1/music/albums",
        "/api/v1/music/artists",
        "/api/v1/music/tracks?library=90&artist=Artist",
    ] {
        let (status, v) = request(&router, "GET", path, Some(&child), None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(v.as_array().map(Vec::len), Some(1), "{path}: {v}");
    }

    // Limit the viewer to age 13.
    let limit = async |body: Value| {
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{child_id}/parental"),
            Some(&admin),
            Some(body),
        )
        .await
    };
    assert_eq!(
        limit(json!({"MaxAge":13,"BlockUnrated":false})).await.0,
        200
    );
    let (_, users) = request(&router, "GET", "/api/v1/users", Some(&admin), None).await;
    let entry = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == child_id)
        .unwrap();
    assert_eq!(
        entry["parental"],
        json!({"max_age":13,"block_unrated":false})
    );
    let mut visible = [kids, plain];
    visible.sort();
    for path in [
        "/api/v1/items".to_owned(),
        format!("/api/v1/items?library={library}"),
        "/api/v1/items?q=Kids".to_owned(),
        "/api/v1/items?q=Rated".to_owned(),
        "/api/v1/items?series=Kids%20Show".to_owned(),
    ] {
        let mut ids = listed(&router, &path, &child).await;
        ids.sort();
        assert!(!ids.contains(&grown), "{path} listed the R-rated title");
        assert!(ids.iter().all(|id| visible.contains(id)), "{path}: {ids:?}");
    }
    assert_eq!(
        listed(&router, &format!("/api/v1/items?library={library}"), &child)
            .await
            .len(),
        2
    );
    let (_, series) = request(&router, "GET", "/api/v1/series", Some(&child), None).await;
    assert_eq!(series[0]["episodes"], 1, "{series}");
    for path in [
        "/api/v1/music/albums",
        "/api/v1/music/artists",
        "/api/v1/music/tracks?library=90&artist=Artist",
    ] {
        let (status, v) = request(&router, "GET", path, Some(&child), None).await;
        assert_eq!((status, v.clone()), (StatusCode::OK, json!([])), "{path}");
    }
    for path in &item_paths {
        let (status, v) = request(&router, "GET", path, Some(&child), None).await;
        assert_eq!(
            (status, v["error"].clone()),
            (StatusCode::NOT_FOUND, json!("media unavailable")),
            "{path}"
        );
    }
    // The segment request ended the session for the now-hidden title.
    assert!(app.streams.lock().await[&session].cancel.is_cancelled());
    assert!(
        listed(&router, "/api/v1/items?continue=true", &child)
            .await
            .is_empty()
    );
    for (method, path, body) in [
        (
            "PUT",
            format!("/api/v1/items/{grown}/progress"),
            json!({"Position":1.0,"Watched":false}),
        ),
        ("POST", format!("/api/v1/items/{grown}/playback"), json!({})),
        (
            "POST",
            format!("/api/v1/items/{grown}/subtitles"),
            json!({"Index":0}),
        ),
        (
            "POST",
            "/api/v1/lists".to_owned(),
            json!({"Kind":"playlist","Name":"New","ItemIDs":[grown]}),
        ),
        (
            "POST",
            format!("/api/v1/items/{grown}/telemetry"),
            telemetry.clone(),
        ),
    ] {
        let (status, v) = request(&router, method, &path, Some(&child), Some(body)).await;
        assert_eq!(status, 404, "{method} {path}: {v}");
    }
    let (_, saved) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{list}"),
        Some(&child),
        None,
    )
    .await;
    let entries: Vec<i64> = saved["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"]["id"].as_i64().unwrap())
        .collect();
    assert_eq!(entries, vec![kids], "{saved}");
    // The administrator is never limited.
    assert_eq!(listed(&router, "/api/v1/items", &admin).await.len(), 4);
    assert_eq!(
        fetch(&format!("/api/v1/items/{grown}/file"), &admin).await,
        200
    );

    // Blocking unrated titles hides the unlabelled one too.
    assert_eq!(limit(json!({"MaxAge":13,"BlockUnrated":true})).await.0, 200);
    assert_eq!(listed(&router, "/api/v1/items", &child).await, vec![kids]);
    assert_eq!(
        fetch(&format!("/api/v1/items/{plain}/file"), &child).await,
        404
    );
    // Only unrated blocked: every rated title is visible.
    assert_eq!(
        limit(json!({"MaxAge":null,"BlockUnrated":true})).await.0,
        200
    );
    let mut ids = listed(&router, "/api/v1/items", &child).await;
    ids.sort();
    let mut expected = vec![kids, grown, 900];
    expected.sort();
    assert_eq!(ids, expected);
    // Clearing the limit restores everything.
    assert_eq!(
        limit(json!({"MaxAge":null,"BlockUnrated":false})).await.0,
        200
    );
    assert_eq!(listed(&router, "/api/v1/items", &child).await.len(), 4);
    let (_, users) = request(&router, "GET", "/api/v1/users", Some(&admin), None).await;
    let entry = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == child_id)
        .unwrap();
    assert_eq!(
        entry["parental"],
        json!({"max_age":null,"block_unrated":false})
    );

    // Bad requests.
    assert_eq!(
        limit(json!({"MaxAge":22,"BlockUnrated":false})).await.0,
        400
    );
    assert_eq!(
        limit(json!({"MaxAge":-1,"BlockUnrated":false})).await.0,
        400
    );
    assert_eq!(limit(json!({"MaxAge":10})).await.0, 400);
    let admin_id = request(&router, "GET", "/api/v1/me", Some(&admin), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{admin_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":10,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 400);
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{child_id}/parental"),
        Some(&child),
        Some(json!({"MaxAge":null,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(
        request(
            &router,
            "PUT",
            "/api/v1/users/99999/parental",
            Some(&admin),
            Some(json!({"MaxAge":1,"BlockUnrated":false}))
        )
        .await
        .0,
        404
    );
    let long = "x".repeat(33);
    let (status, _) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{kids}"),
        Some(&admin),
        Some(json!({"Title":"Rated","Overview":"","OfficialRating":long})),
    )
    .await;
    assert_eq!(status, 400);
    for label in ["\u{0}R", "R\u{7}X"] {
        let (status, v) = request(
            &router,
            "PATCH",
            &format!("/api/v1/items/{kids}"),
            Some(&admin),
            Some(json!({"Title":"Rated","Overview":"","OfficialRating":label})),
        )
        .await;
        assert_eq!(status, 400, "{label:?}: {v}");
    }
    // A label the server does not recognise is never assumed safe.
    let (status, v) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{plain}"),
        Some(&admin),
        Some(json!({"Title":"Plain","Overview":"","OfficialRating":"Restricted (XYZ)"})),
    )
    .await;
    assert_eq!(
        (status, v),
        (
            StatusCode::OK,
            json!({"ok":true,"official_rating":"Restricted (XYZ)","official_rating_source":"manual"})
        )
    );
    assert_eq!(
        limit(json!({"MaxAge":17,"BlockUnrated":false})).await.0,
        200
    );
    let mut ids = listed(&router, "/api/v1/items", &child).await;
    ids.sort();
    let mut expected = vec![kids, grown];
    expected.sort();
    assert_eq!(ids, expected, "an unrecognised label must be hidden");
    assert_eq!(
        fetch(&format!("/api/v1/items/{plain}/file"), &child).await,
        404
    );
    // An empty label clears the manual rating.
    let (status, _) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{grown}"),
        Some(&admin),
        Some(json!({"Title":"Rated","Overview":"","OfficialRating":""})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let cleared = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == grown)
        .unwrap();
    assert_eq!(cleared["official_rating"], Value::Null);
    app.shutdown().await;
}

#[tokio::test]
async fn nfo_ratings_follow_the_nfo_but_never_replace_a_manual_rating() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("rated");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("Film.mkv"), b"film").unwrap();
    let nfo = |rating: &str| {
        std::fs::write(
            media.join("Film.nfo"),
            format!("<movie><title>Film</title><mpaa>{rating}</mpaa></movie>"),
        )
        .unwrap()
    };
    nfo("Rated PG-13");
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Rated","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201);
    let rating = async || {
        scan_and_wait(&app).await;
        let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
        assert_eq!(items.as_array().unwrap().len(), 1, "{items}");
        (
            items[0]["id"].as_i64().unwrap(),
            items[0]["official_rating"].clone(),
        )
    };
    let (id, label) = rating().await;
    assert_eq!(label, "Rated PG-13");
    let stored: (Option<i64>, String) = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT age,source FROM ovl_item_ratings WHERE item_id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(stored, (Some(13), "nfo".to_owned()));
    // A changed NFO rating is followed.
    nfo("R");
    assert_eq!(rating().await.1, "R");
    // A manual rating wins over the NFO across scans.
    let edit = async |label: &str| {
        request(
            &router,
            "PATCH",
            &format!("/api/v1/items/{id}"),
            Some(&admin),
            Some(json!({"Title":"Film","Overview":"","OfficialRating":label})),
        )
        .await
        .0
    };
    assert_eq!(edit("G").await, 200);
    assert_eq!(rating().await.1, "G");
    nfo("NC-17");
    assert_eq!(rating().await.1, "G");
    // Clearing it applies the NFO's at once, before any scan.
    let (status, v) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{id}"),
        Some(&admin),
        Some(json!({"Title":"Film","Overview":"","OfficialRating":""})),
    )
    .await;
    assert_eq!(
        (status, v),
        (
            StatusCode::OK,
            json!({"ok":true,"official_rating":"NC-17","official_rating_source":"nfo"})
        )
    );
    assert_eq!(rating().await.1, "NC-17");
    // Editing only the title leaves the NFO's rating the NFO's.
    let (status, v) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{id}"),
        Some(&admin),
        Some(json!({"Title":"Film","Overview":"Fixed"})),
    )
    .await;
    assert_eq!(v["official_rating_source"], "nfo", "{status} {v}");
    nfo("PG");
    assert_eq!(rating().await.1, "PG");
    // An NFO that cannot be used keeps the last rating rather than exposing
    // the title: broken XML, a label SQLite would refuse, a symlink.
    for broken in [
        "<movie><mpaa>R</movie>".to_owned(),
        "<movie><title>Film</title><mpaa>\0R</mpaa></movie>".to_owned(),
    ] {
        std::fs::write(media.join("Film.nfo"), broken).unwrap();
        assert_eq!(rating().await.1, "PG");
    }
    #[cfg(unix)]
    {
        let real = root.path().join("elsewhere.nfo");
        std::fs::write(&real, "<movie><mpaa>G</mpaa></movie>").unwrap();
        std::fs::remove_file(media.join("Film.nfo")).unwrap();
        std::os::unix::fs::symlink(&real, media.join("Film.nfo")).unwrap();
        assert_eq!(rating().await.1, "PG");
        std::fs::remove_file(media.join("Film.nfo")).unwrap();
    }
    // A repeated <mpaa> keeps the first.
    std::fs::write(
        media.join("Film.nfo"),
        "<movie><title>Film</title><mpaa>R</mpaa><mpaa>G</mpaa></movie>",
    )
    .unwrap();
    assert_eq!(rating().await.1, "R");
    // An NFO without a rating removes the NFO's rating; an unknown label is
    // stored with no age.
    std::fs::write(media.join("Film.nfo"), "<movie><title>Film</title></movie>").unwrap();
    assert_eq!(rating().await.1, Value::Null);
    nfo("Restricted (XYZ)");
    assert_eq!(rating().await.1, "Restricted (XYZ)");
    let age: Option<i64> = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT age FROM ovl_item_ratings WHERE item_id=?",
                [id],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(age, None);
    app.shutdown().await;
}

#[tokio::test]
async fn new_titles_with_unusable_nfo_ratings_are_hidden_from_limited_viewers() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("new");
    std::fs::create_dir_all(&media).unwrap();
    for (name, nfo) in [
        (
            "Reasoned",
            "<movie><mpaa>Rated PG-13 for intense sequences of action violence</mpaa></movie>"
                .to_owned(),
        ),
        ("Nul", "<movie><mpaa>\0R</mpaa></movie>".to_owned()),
        ("Cut", "<movie><title>Cut</title><mpaa>R".to_owned()),
        ("Empty", String::new()),
        (
            "Repeated",
            "<movie><title>Repeated Title</title><mpaa>R</mpaa><mpaa>G</mpaa></movie>".to_owned(),
        ),
        ("Plain", "<movie><title>Plain</title></movie>".to_owned()),
    ] {
        std::fs::write(media.join(format!("{name}.mkv")), b"film").unwrap();
        std::fs::write(media.join(format!("{name}.nfo")), nfo).unwrap();
    }
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"New","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let library = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let rating = |title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap_or_else(|| panic!("{title}: {items}"))["official_rating"]
            .clone()
    };
    assert_eq!(rating("Reasoned"), "Rated PG-13 for intense sequence");
    for title in ["Nul", "Cut", "Empty"] {
        assert_eq!(rating(title), "Unrecognised", "{title}");
    }
    assert_eq!(rating("Repeated Title"), "R");
    assert_eq!(rating("Plain"), Value::Null);
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"teen","Password":"test-password-123","Libraries":[library]})),
    )
    .await;
    assert_eq!(status, 201);
    let teen = account(&router, "teen").await;
    let teen_id = request(&router, "GET", "/api/v1/me", Some(&teen), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{teen_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, visible) = request(&router, "GET", "/api/v1/items", Some(&teen), None).await;
    let mut titles: Vec<&str> = visible
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    titles.sort();
    assert_eq!(titles, ["Plain", "Reasoned"]);
    // A usable NFO later replaces the placeholder.
    std::fs::write(media.join("Cut.nfo"), "<movie><mpaa>PG</mpaa></movie>").unwrap();
    scan_and_wait(&app).await;
    let (_, visible) = request(&router, "GET", "/api/v1/items", Some(&teen), None).await;
    assert!(visible.to_string().contains("\"Cut\""), "{visible}");
    app.shutdown().await;
}

#[tokio::test]
async fn a_ratings_table_from_the_first_ratings_build_gains_the_nfo_columns() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    // The first build's shape, with a stored rating.
    {
        let app = App::open(config(root.path())).unwrap();
        app.shutdown().await;
        drop(app);
    }
    {
        let c = rusqlite::Connection::open(data.join("library.db")).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys=OFF;
             DROP TABLE ovl_item_ratings;
             CREATE TABLE ovl_item_ratings (
              item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
              label TEXT NOT NULL CHECK(length(label) BETWEEN 1 AND 32),
              age INTEGER CHECK(age BETWEEN 0 AND 21),
              source TEXT NOT NULL CHECK(source IN ('nfo','manual')));
             INSERT INTO items(id,title) VALUES(1,'Old');
             INSERT INTO ovl_item_ratings VALUES(1,'R',17,'nfo');",
        )
        .unwrap();
    }
    let app = App::open(config(root.path())).unwrap();
    let row: (String, Option<String>, i64) = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT label,nfo_label,(SELECT user_version FROM pragma_user_version) FROM ovl_item_ratings WHERE item_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(row, ("R".to_owned(), None, 2));
    app.shutdown().await;
    drop(app);
    // A table that gained only the first column gains the second.
    {
        let c = rusqlite::Connection::open(data.join("library.db")).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys=OFF;
             DROP TABLE ovl_item_ratings;
             CREATE TABLE ovl_item_ratings (
              item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
              label TEXT NOT NULL CHECK(length(label) BETWEEN 1 AND 32),
              age INTEGER CHECK(age BETWEEN 0 AND 21),
              source TEXT NOT NULL CHECK(source IN ('nfo','manual')),
              nfo_label TEXT);",
        )
        .unwrap();
    }
    let app = App::open(config(root.path())).unwrap();
    let columns: i64 = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM pragma_table_info('ovl_item_ratings') WHERE name IN ('nfo_label','nfo_age')",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(columns, 2);
    app.shutdown().await;
    drop(app);
    // Opening again finds the columns and changes nothing.
    let app = App::open(config(root.path())).unwrap();
    app.shutdown().await;
}

#[tokio::test]
async fn favourites_and_stars_are_per_account_and_follow_current_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("fav");
    std::fs::create_dir_all(&media).unwrap();
    for name in ["Alpha.mkv", "Beta.mkv", "Gamma.mkv"] {
        std::fs::write(media.join(name), b"film").unwrap();
    }
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Fav","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let library = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let id = |title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (alpha, beta, gamma) = (id("Alpha"), id("Beta"), id("Gamma"));
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"fan","Password":"test-password-123","Libraries":[library]})),
    )
    .await;
    assert_eq!(status, 201);
    let fan = account(&router, "fan").await;
    let fan_id = request(&router, "GET", "/api/v1/me", Some(&fan), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let set = async |token: &str, item: i64, body: Value| {
        request(
            &router,
            "PUT",
            &format!("/api/v1/items/{item}/user-data"),
            Some(token),
            Some(body),
        )
        .await
    };
    // Defaults, then updates that report the stored state.
    let (status, v) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{alpha}/user-data"),
        Some(&fan),
        None,
    )
    .await;
    assert_eq!(
        (status, v),
        (StatusCode::OK, json!({"favorite":false,"stars":null}))
    );
    assert_eq!(
        set(&fan, alpha, json!({"Favorite":true,"Stars":5})).await,
        (StatusCode::OK, json!({"favorite":true,"stars":5}))
    );
    assert_eq!(
        set(&fan, beta, json!({"Favorite":false,"Stars":2})).await.1,
        json!({"favorite":false,"stars":2})
    );
    assert_eq!(
        set(&fan, gamma, json!({"Favorite":true,"Stars":null}))
            .await
            .0,
        200
    );
    for bad in [
        json!({"Favorite":true,"Stars":0}),
        json!({"Favorite":true,"Stars":6}),
        json!({"Stars":"3"}),
        json!({"Stars":2.5}),
        json!({"Favorite":null}),
        json!({"Favorite":"yes"}),
        json!({"Favorite":true,"Stars":3,"Extra":1}),
    ] {
        assert_eq!(set(&fan, alpha, bad.clone()).await.0, 400, "{bad}");
    }
    // Absent fields stay as they are; null clears stars.
    assert_eq!(
        set(&fan, beta, json!({"Favorite":true})).await.1,
        json!({"favorite":true,"stars":2})
    );
    assert_eq!(
        set(&fan, beta, json!({"Favorite":false})).await.1,
        json!({"favorite":false,"stars":2})
    );
    assert_eq!(
        set(&fan, beta, json!({"Stars":null,"Favorite":false}))
            .await
            .1,
        json!({"favorite":false,"stars":null})
    );
    assert_eq!(
        set(&fan, beta, json!({"Stars":2})).await.1,
        json!({"favorite":false,"stars":2})
    );
    let mut favourites = listed(&router, "/api/v1/items?favorites=true", &fan).await;
    favourites.sort();
    let mut expected = vec![alpha, gamma];
    expected.sort();
    assert_eq!(favourites, expected);
    // Searches and library filters combine with it.
    assert_eq!(
        listed(&router, "/api/v1/items?favorites=true&q=Alpha", &fan).await,
        vec![alpha]
    );
    assert_eq!(
        listed(
            &router,
            &format!("/api/v1/items?favorites=true&library={library}"),
            &fan
        )
        .await
        .len(),
        2
    );
    // Another account's favourites are its own.
    assert!(
        listed(&router, "/api/v1/items?favorites=true", &admin)
            .await
            .is_empty()
    );
    let (_, v) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{alpha}/user-data"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(v, json!({"favorite":false,"stars":null}));
    // A parental limit hides a favourite, and its data, like any item.
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')",
                [gamma],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{fan_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        listed(&router, "/api/v1/items?favorites=true", &fan).await,
        vec![alpha]
    );
    let (status, _) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{gamma}/user-data"),
        Some(&fan),
        None,
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(
        set(&fan, gamma, json!({"Favorite":false,"Stars":null}))
            .await
            .0,
        404
    );
    // Revoking the library grant hides everything.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{fan_id}/access"),
        Some(&admin),
        Some(json!({"Libraries":[]})),
    )
    .await;
    assert_eq!(status, 200);
    assert!(
        listed(&router, "/api/v1/items?favorites=true", &fan)
            .await
            .is_empty()
    );
    assert_eq!(
        set(&fan, alpha, json!({"Favorite":false,"Stars":null}))
            .await
            .0,
        404
    );
    // Clearing both removes the row.
    assert_eq!(
        set(&admin, beta, json!({"Favorite":true,"Stars":1}))
            .await
            .0,
        200
    );
    assert_eq!(
        set(&admin, beta, json!({"Favorite":false,"Stars":null}))
            .await
            .0,
        200
    );
    let rows: i64 = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM ovl_user_items WHERE user_id=1",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(rows, 0);
    app.shutdown().await;
}

#[tokio::test]
async fn preferences_are_a_bounded_object_per_account() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let (status, v) = request(&router, "GET", "/api/v1/me/preferences", Some(&admin), None).await;
    assert_eq!((status, v), (StatusCode::OK, json!({})));
    let prefs = json!({"playbackMode":"transcode","adaptive":true,"nested":{"a":[1,2]}});
    let (status, v) = request(
        &router,
        "PUT",
        "/api/v1/me/preferences",
        Some(&admin),
        Some(prefs.clone()),
    )
    .await;
    assert_eq!((status, v), (StatusCode::OK, prefs.clone()));
    assert_eq!(
        request(&router, "GET", "/api/v1/me/preferences", Some(&admin), None)
            .await
            .1,
        prefs
    );
    for bad in [json!([1]), json!("x"), json!(null)] {
        assert_eq!(
            request(
                &router,
                "PUT",
                "/api/v1/me/preferences",
                Some(&admin),
                Some(bad.clone())
            )
            .await
            .0,
            400,
            "{bad}"
        );
    }
    // Under 8 KiB as sent, over it once stored: 1E2 is kept as 100.0.
    let numbers = vec!["1E2"; 2000].join(",");
    let body = format!("{{\"n\":[{numbers}]}}");
    assert!(body.len() < 8192);
    let response = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("PUT")
                .uri("/api/v1/me/preferences")
                .header("authorization", format!("Bearer {admin}"))
                .header("content-type", "application/json")
                .header("x-ovl-request", "1")
                .body(axum::body::Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 413);
    let large = json!({"x":"y".repeat(9000)});
    assert_eq!(
        request(
            &router,
            "PUT",
            "/api/v1/me/preferences",
            Some(&admin),
            Some(large)
        )
        .await
        .0,
        413
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me/preferences", Some(&admin), None)
            .await
            .1,
        prefs
    );
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"other","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let other = account(&router, "other").await;
    assert_eq!(
        request(&router, "GET", "/api/v1/me/preferences", Some(&other), None)
            .await
            .1,
        json!({})
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me/preferences", None, None)
            .await
            .0,
        401
    );
    app.shutdown().await;
}

#[tokio::test]
async fn shared_and_smart_collections_follow_each_readers_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let mut libraries = Vec::new();
    for (name, titles) in [
        ("Films", &["Alpha", "Beta", "Gamma"][..]),
        ("Private", &["Delta"][..]),
    ] {
        let media = root.path().join(name);
        std::fs::create_dir_all(&media).unwrap();
        for title in titles {
            std::fs::write(media.join(format!("{title}.mkv")), b"film").unwrap();
        }
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":media,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        libraries.push(v["id"].as_i64().unwrap());
    }
    let (films, private) = (libraries[0], libraries[1]);
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let id = |title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (alpha, beta, gamma, delta) = (id("Alpha"), id("Beta"), id("Gamma"), id("Delta"));
    let (status, v) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{beta}"),
        Some(&admin),
        Some(json!({"Title":"Beta","Overview":"","OfficialRating":"Rated R"})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"fan","Password":"test-password-123","Libraries":[films]})),
    )
    .await;
    assert_eq!(status, 201);
    let fan = account(&router, "fan").await;
    let fan_id = request(&router, "GET", "/api/v1/me", Some(&fan), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{fan_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let titles = |list: &Value| -> Vec<String> {
        list["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["item"]["title"].as_str().unwrap().to_owned())
            .collect()
    };

    // A shared collection shows each reader only what they may see.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(
            json!({"Kind":"collection","Name":"Picks","ItemIDs":[alpha,beta,delta],"Shared":true}),
        ),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let picks = v["id"].as_i64().unwrap();
    let (_, lists) = request(&router, "GET", "/api/v1/lists", Some(&fan), None).await;
    let summary = lists
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == picks)
        .unwrap()
        .clone();
    assert_eq!(
        (&summary["mine"], &summary["shared"], &summary["smart"]),
        (&json!(false), &json!(true), &json!(false))
    );
    let (status, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{picks}"),
        Some(&fan),
        None,
    )
    .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(titles(&list), ["Alpha"]);
    assert_eq!(list["rule"], Value::Null);
    // Nothing reveals how many titles the reader cannot see.
    assert_eq!(list["entry_count"], 1);
    assert_eq!(list["owner"], "admin");
    assert_eq!(summary["owner"], "admin");
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{picks}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(titles(&list), ["Alpha", "Beta", "Delta"]);
    assert_eq!(list["mine"], true);
    // Only the owner changes it.
    let write = json!({"Kind":"collection","Name":"Mine now","ItemIDs":[alpha],"Revision":1});
    for (method, path, body) in [
        ("PUT", format!("/api/v1/lists/{picks}"), Some(write.clone())),
        ("DELETE", format!("/api/v1/lists/{picks}"), None),
        (
            "PUT",
            format!("/api/v1/lists/{picks}/cursor"),
            Some(json!({"Revision":1,"Cursor":0})),
        ),
    ] {
        let (status, _) = request(&router, method, &path, Some(&fan), body).await;
        assert_eq!(status, 404, "{method} {path}");
    }
    // Unsharing hides it again.
    let (status, v) = request(
        &router,
        "PUT",
        &format!("/api/v1/lists/{picks}"),
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"Picks","ItemIDs":[alpha,beta,delta],"Revision":1})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        request(
            &router,
            "GET",
            &format!("/api/v1/lists/{picks}"),
            Some(&fan),
            None
        )
        .await
        .0,
        404
    );
    let (_, lists) = request(&router, "GET", "/api/v1/lists", Some(&fan), None).await;
    assert!(lists.as_array().unwrap().iter().all(|l| l["id"] != picks));

    // Invalid options.
    for body in [
        json!({"Kind":"collection","Name":"x","ItemIDs":[alpha],"Rule":{"Favorites":true}}),
        json!({"Kind":"playlist","Name":"x","ItemIDs":[],"Rule":{"Favorites":true}}),
        json!({"Kind":"collection","Name":"x","ItemIDs":[],"Rule":{"Order":"title"}}),
        json!({"Kind":"collection","Name":"x","ItemIDs":[],"Rule":{"Sort":"newest"}}),
        json!({"Kind":"collection","Name":"x","ItemIDs":[],"Rule":{"Query":"x".repeat(201)}}),
        json!({"Kind":"queue","Name":"x","ItemIDs":[],"Shared":true}),
    ] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&fan),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 400, "{body} {v}");
    }
    // A smart collection's library must be readable by its owner.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&fan),
        Some(json!({"Kind":"collection","Name":"x","ItemIDs":[],"Rule":{"Library":private}})),
    )
    .await;
    assert_eq!(status, 404);

    // A smart collection runs its filters for whoever reads it.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/items/{gamma}/user-data"),
        Some(&fan),
        Some(json!({"Favorite":true})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&fan),
        Some(json!({"Kind":"collection","Name":"Loved","ItemIDs":[],"Shared":true,"Rule":{"Library":films,"Favorites":true}})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let loved = v["id"].as_i64().unwrap();
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{loved}"),
        Some(&fan),
        None,
    )
    .await;
    assert_eq!(titles(&list), ["Gamma"]);
    assert_eq!(list["rule"], json!({"Library":films,"Favorites":true}));
    assert_eq!(list["smart"], true);
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{loved}"),
        Some(&admin),
        None,
    )
    .await;
    assert!(titles(&list).is_empty(), "the reader's own favourites");
    // Only the owner sees the filters.
    assert_eq!(list["rule"], Value::Null);
    assert_eq!(
        (list["smart"].clone(), list["entry_count"].clone()),
        (json!(true), json!(0))
    );
    // A library-wide smart collection hides what the reader may not see.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"Everything","ItemIDs":[],"Shared":true,"Rule":{}})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let everything = v["id"].as_i64().unwrap();
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{everything}"),
        Some(&fan),
        None,
    )
    .await;
    let mut seen = titles(&list);
    seen.sort();
    assert_eq!(seen, ["Alpha", "Gamma"]);
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{everything}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(titles(&list).len(), 4);
    // Turning it into an ordinary collection drops the filters.
    let (status, v) = request(
        &router,
        "PUT",
        &format!("/api/v1/lists/{everything}"),
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"Everything","ItemIDs":[gamma],"Revision":1})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{everything}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        (titles(&list), list["rule"].clone(), list["smart"].clone()),
        (vec!["Gamma".to_owned()], Value::Null, json!(false))
    );
    // A share left on a queue, as an older build changing a list's kind
    // could leave, does not expose it.
    app.db
        .call(move |c| {
            c.execute("UPDATE ovl_lists SET kind='queue' WHERE id=?", [picks])?;
            Ok(c.execute("INSERT INTO ovl_list_shares(list_id) VALUES(?)", [picks])?)
        })
        .await
        .unwrap();
    assert_eq!(
        request(
            &router,
            "GET",
            &format!("/api/v1/lists/{picks}"),
            Some(&fan),
            None
        )
        .await
        .0,
        404
    );
    let (_, lists) = request(&router, "GET", "/api/v1/lists", Some(&fan), None).await;
    assert!(lists.as_array().unwrap().iter().all(|l| l["id"] != picks));
    // Revoking the grant hides shared lists' titles.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{fan_id}/access"),
        Some(&admin),
        Some(json!({"Libraries":[]})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, list) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{loved}"),
        Some(&fan),
        None,
    )
    .await;
    assert!(titles(&list).is_empty());
    app.shutdown().await;
}

#[tokio::test]
async fn a_smart_collection_can_follow_one_season_including_specials() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("tv");
    std::fs::create_dir_all(&media).unwrap();
    for name in [
        "Show.S00E01.mkv",
        "Show.S01E01.mkv",
        "Show.S01E02.mkv",
        "Show.S02E01.mkv",
    ] {
        std::fs::write(media.join(name), b"episode").unwrap();
    }
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"TV","Path":media,"Kind":"tv"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    scan_and_wait(&app).await;
    let (_, items) = request(
        &router,
        "GET",
        "/api/v1/items?series=Show",
        Some(&admin),
        None,
    )
    .await;
    let series = items[0]["series"].as_str().unwrap().to_owned();
    for (season, expected) in [(0, 1), (1, 2), (2, 1)] {
        let rule = json!({"Series":series,"Season":season});
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&admin),
            Some(json!({"Kind":"collection","Name":format!("Season {season}"),"ItemIDs":[],"Rule":rule})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        let (_, list) = request(
            &router,
            "GET",
            &format!("/api/v1/lists/{}", v["id"]),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(
            list["rule"], rule,
            "the rule round-trips, season 0 included"
        );
        let entries = list["entries"].as_array().unwrap();
        assert_eq!(entries.len(), expected, "season {season}: {list}");
        assert!(entries.iter().all(|e| e["item"]["season"] == season));
    }
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"x","ItemIDs":[],"Rule":{"Series":series,"Season":-1}})),
    )
    .await;
    assert_eq!(status, 400);
    app.shutdown().await;
}

#[tokio::test]
async fn administrators_see_and_stop_sessions_and_history_is_bounded() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let stream_id = "b".repeat(64);
    let (done_tx, done) = tokio::sync::watch::channel(false);
    let cancel = app.cancel.child_token();
    let stream = Arc::new(playback::Stream {
        owner: 1,
        library: 1,
        item: id,
        live: false,
        started: auth::now(),
        mode: "remux".into(),
        dir: app.config.data.join("transcodes").join(&stream_id),
        cancel: cancel.clone(),
        done,
        first_request: tokio_util::sync::CancellationToken::new(),
        fmp4: false,
        audio_only: false,
        touched: std::sync::atomic::AtomicI64::new(auth::now()),
        finished: std::sync::atomic::AtomicBool::new(false),
        error: tokio::sync::Mutex::new(None),
        accelerator: tokio::sync::Mutex::new(None),
    });
    app.streams
        .lock()
        .await
        .insert(stream_id.clone(), stream.clone());
    let now = stream.started;
    let repeat = ovl_server::activity::REPEAT_WINDOW;
    ovl_server::activity::record(&app, 1, id, false, "remux", now).await;
    // A restart of the same title soon after (a seek) is the same play; an
    // earlier one is another. Another account's plays are its own.
    ovl_server::activity::record(&app, 1, id, false, "transcode", now + 60).await;
    ovl_server::activity::record(&app, 1, id, false, "remux", now - 2 * repeat).await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    for _ in 0..3 {
        ovl_server::activity::record(&app, viewer_id, id, false, "direct", now - 3 * repeat).await;
    }
    // Outside the 30-day totals, inside the 90-day history.
    ovl_server::activity::record(&app, viewer_id, id, false, "direct", now - 31 * 86400).await;
    // Recording never waits for a busy database: it returns at once and the
    // play lands once the database is free.
    let (hold, release) = std::sync::mpsc::channel::<()>();
    let db = app.clone();
    let busy = tokio::spawn(async move {
        db.db
            .call(move |_| {
                let _ = release.recv();
                Ok(())
            })
            .await
    });
    ovl_server::activity::record_play(&app, viewer_id, id, false, "direct");
    hold.send(()).unwrap();
    busy.await.unwrap().unwrap();
    let plays = async || {
        app.db
            .call(|c| {
                Ok(
                    c.query_row("SELECT count(*) FROM ovl_playback_history", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .await
            .unwrap()
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        while plays().await < 5 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the background play is recorded");
    assert_eq!(plays().await, 5, "repeats within the window are merged");
    app.tasks.spawn({
        let app = app.clone();
        let stream_id = stream_id.clone();
        async move {
            cancel.cancelled().await;
            app.streams.lock().await.remove(&stream_id);
            done_tx.send(true).unwrap();
        }
    });
    // Administrators only.
    let session = format!("/api/v1/admin/sessions/{stream_id}");
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/admin/activity",
            Some(&viewer),
            None
        )
        .await
        .0,
        403
    );
    assert_eq!(
        request(&router, "DELETE", &session, Some(&viewer), None)
            .await
            .0,
        403
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/admin/activity", None, None)
            .await
            .0,
        401
    );
    assert!(app.streams.lock().await.contains_key(&stream_id));
    scan_and_wait(&app).await;
    // The session, its history and the scheduled work.
    let (status, v) = request(&router, "GET", "/api/v1/admin/activity", Some(&admin), None).await;
    assert_eq!(status, 200, "{v}");
    let current = &v["sessions"][0];
    assert_eq!(
        (
            &current["id"],
            &current["user"],
            &current["mode"],
            &current["live"]
        ),
        (
            &json!(stream_id),
            &json!("admin"),
            &json!("remux"),
            &json!(false)
        )
    );
    assert_eq!(current["title"], "Example S01E01 · Example");
    let history: Vec<(String, String)> = v["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            (
                h["user"].as_str().unwrap().into(),
                h["mode"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(history.len(), 5, "{history:?}");
    assert_eq!(history[0], ("viewer".into(), "direct".into()));
    assert_eq!(history[4], ("admin".into(), "remux".into()));
    assert_eq!(v["history"][4]["title"], "Example S01E01 · Example");
    // Most plays first, ties by name; the 31-day-old play is not counted.
    assert_eq!(v["totals"][0], json!({"user":"admin","plays":2,"last":now}));
    assert_eq!(
        (&v["totals"][1]["user"], &v["totals"][1]["plays"]),
        (&json!("viewer"), &json!(2))
    );
    assert_eq!(v["totals"].as_array().unwrap().len(), 2);
    let tasks: Vec<&str> = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tasks, ["library-scan", "live-tv-refresh", "maintenance"]);
    assert!(
        v["tasks"][0]["last_finished"].is_i64(),
        "the fixture scan finished"
    );
    // A long session restarted every 500 s, each within the window of the
    // latest restart, stays one play.
    let before = plays().await;
    for n in 0..4 {
        ovl_server::activity::record(&app, 1, 77, true, "transcode", now - 5000 + n * 500).await;
    }
    assert_eq!(plays().await, before + 1);
    // Stopping ends the session and waits for it to be reaped.
    assert_eq!(
        request(&router, "DELETE", &session, Some(&admin), None)
            .await
            .0,
        200
    );
    assert!(!app.streams.lock().await.contains_key(&stream_id));
    assert_eq!(
        request(&router, "DELETE", &session, Some(&admin), None)
            .await
            .0,
        404
    );
    // Retention: old rows go, and at most 100,000 rows are kept, newest first.
    app.db
        .call(|c| {
            let tx = c.transaction()?;
            tx.execute(
                "INSERT INTO ovl_playback_history(user_id,title,live,mode,started,last_seen) VALUES(1,'old',0,'auto',0,0)",
                [],
            )?;
            let mut insert = tx.prepare(
                "INSERT INTO ovl_playback_history(user_id,title,live,mode,started,last_seen) VALUES(1,'bulk',0,'auto',?1,?1)",
            )?;
            for n in 0..ovl_server::activity::HISTORY_ROWS + 10 {
                insert.execute([auth::now() - 1000 + n % 1000])?;
            }
            drop(insert);
            tx.commit()?;
            Ok(())
        })
        .await
        .unwrap();
    let (before, count, old, newest, oldest) = app
        .db
        .call(|c| {
            let before: i64 =
                c.query_row("SELECT max(id) FROM ovl_playback_history", [], |r| r.get(0))?;
            ovl_server::activity::prune(c)?;
            Ok(c.query_row(
                "SELECT ?,count(*),sum(title='old'),max(id),min(id) FROM ovl_playback_history",
                [before],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                },
            )?)
        })
        .await
        .unwrap();
    let cap = ovl_server::activity::HISTORY_ROWS;
    assert_eq!((count, old), (cap, 0));
    // Exactly the newest rows survive.
    assert_eq!((newest, oldest), (before, before - cap + 1));
    app.shutdown().await;
}

#[tokio::test]
async fn administrators_set_schedules_that_apply_at_once_and_survive_a_restart() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    add_media(&app, root.path()).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let url = "/api/v1/admin/schedules/library-scan";
    let set = |seconds: Value| json!({ "interval_seconds": seconds });
    assert_eq!(
        request(&router, "PUT", url, Some(&viewer), Some(set(json!(120))))
            .await
            .0,
        403
    );
    assert_eq!(
        request(&router, "PUT", url, None, Some(set(json!(120))))
            .await
            .0,
        401
    );
    for (path, body, status) in [
        (url, set(json!(59)), 400),
        (url, set(json!(30 * 86400 + 1)), 400),
        (url, set(json!(-1)), 400),
        (url, json!({"interval_seconds":120,"extra":1}), 400),
        // An empty body must not clear an override.
        (url, json!({}), 400),
        (url, json!("120"), 400),
        ("/api/v1/admin/schedules/maintenance", set(json!(120)), 404),
        (
            "/api/v1/admin/schedules/live-tv-refresh",
            set(json!(3599)),
            400,
        ),
    ] {
        assert_eq!(
            request(&router, "PUT", path, Some(&admin), Some(body.clone()))
                .await
                .0,
            status,
            "{path} {body}"
        );
    }
    let tasks = |router: Router, admin: String| async move {
        request(&router, "GET", "/api/v1/admin/activity", Some(&admin), None)
            .await
            .1["tasks"]
            .clone()
    };
    let before = tasks(router.clone(), admin.clone()).await;
    assert_eq!(before[0]["name"], "library-scan");
    assert_eq!(before[0]["interval_seconds"], 3600);
    assert_eq!(before[0]["default_seconds"], 3600);
    assert_eq!(before[0]["min_seconds"], 60);
    assert_eq!(before[1]["interval_seconds"], 12 * 3600);
    assert_eq!(before[1]["min_seconds"], 3600);
    assert_eq!(before[0]["overridden"], false);
    assert!(
        before[2].get("default_seconds").is_none(),
        "maintenance is not configurable"
    );
    // Malformed JSON is the same 400.
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(url)
                .header("Authorization", format!("Bearer {admin}"))
                .header("X-OVL-Request", "1")
                .body(Body::from("{"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 400);

    // An hour-long interval: no interval scan in the first minute.
    tokio::time::pause();
    app.background();
    tokio::time::sleep(Duration::from_secs(61)).await;
    tokio::time::resume();
    assert_eq!(app.last_scan.load(std::sync::atomic::Ordering::Relaxed), 0);
    // Shortened to a minute, the scan is overdue and runs at once.
    let (status, body) = request(&router, "PUT", url, Some(&admin), Some(set(json!(60)))).await;
    assert_eq!(
        (
            status,
            body["interval_seconds"].clone(),
            body["default_seconds"].clone(),
            body["overridden"].clone()
        ),
        (StatusCode::OK, json!(60), json!(3600), json!(true))
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while app.last_scan.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the shortened interval did not start a scan");

    let (status, body) = request(
        &router,
        "PUT",
        "/api/v1/admin/schedules/live-tv-refresh",
        Some(&admin),
        Some(set(json!(7200))),
    )
    .await;
    assert_eq!(
        (status, body["interval_seconds"].clone()),
        (StatusCode::OK, json!(7200))
    );
    let (status, body) = request(&router, "PUT", url, Some(&admin), Some(set(json!(900)))).await;
    assert_eq!(
        (status, body["interval_seconds"].clone()),
        (StatusCode::OK, json!(900))
    );
    app.shutdown().await;
    drop(router);
    drop(app);

    // Stored overrides apply after a restart; clearing one restores the
    // default, which follows the server's configuration.
    let app = App::open(Config {
        scan_interval: Duration::from_secs(7 * 3600),
        ..config(root.path())
    })
    .unwrap();
    let router = app.router();
    let admin = account(&router, "admin").await;
    let after = tasks(router.clone(), admin.clone()).await;
    assert_eq!(
        (
            after[0]["interval_seconds"].clone(),
            after[0]["default_seconds"].clone()
        ),
        (json!(900), json!(7 * 3600))
    );
    assert_eq!(after[1]["interval_seconds"], 7200);
    let (status, body) = request(&router, "PUT", url, Some(&admin), Some(set(Value::Null))).await;
    assert_eq!(
        (
            status,
            body["interval_seconds"].clone(),
            body["overridden"].clone()
        ),
        (StatusCode::OK, json!(7 * 3600), json!(false))
    );
    assert_eq!(
        tasks(router.clone(), admin.clone()).await[0]["interval_seconds"],
        7 * 3600
    );
    // An override equal to the default is still an override.
    let (_, body) = request(
        &router,
        "PUT",
        url,
        Some(&admin),
        Some(set(json!(7 * 3600))),
    )
    .await;
    assert_eq!(body["overridden"], true);
    let (_, body) = request(&router, "PUT", url, Some(&admin), Some(set(Value::Null))).await;
    assert_eq!(body["overridden"], false);
    let stored: i64 = app
        .db
        .call(|c| Ok(c.query_row("SELECT count(*) FROM ovl_schedules", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(stored, 1, "only the Live TV override remains");
    // Rows the server would not accept are ignored at startup, leaving the
    // defaults; a default beyond a month raises the maximum to match.
    app.db
        .call(|c| {
            c.execute("INSERT INTO ovl_schedules(name,interval_seconds) VALUES('library-scan',10),('future-task',600)", [])?;
            c.execute("UPDATE ovl_schedules SET interval_seconds=60 WHERE name='live-tv-refresh'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    app.shutdown().await;
    drop(router);
    drop(app);
    let app = App::open(Config {
        scan_interval: Duration::from_secs(40 * 86400),
        ..config(root.path())
    })
    .unwrap();
    let router = app.router();
    let admin = account(&router, "admin").await;
    let after = tasks(router.clone(), admin.clone()).await;
    assert_eq!(
        (
            after[0]["interval_seconds"].clone(),
            after[0]["overridden"].clone(),
            after[0]["max_seconds"].clone()
        ),
        (json!(40 * 86400), json!(false), json!(40 * 86400))
    );
    assert_eq!(
        (
            after[1]["interval_seconds"].clone(),
            after[1]["overridden"].clone()
        ),
        (json!(12 * 3600), json!(false))
    );
    app.shutdown().await;
}

#[tokio::test]
async fn administrators_export_play_history_as_csv() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let id = add_media(&app, root.path()).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"=viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "=viewer").await;
    let url = "/api/v1/admin/activity/history.csv";
    assert_eq!(
        request(&router, "GET", url, Some(&viewer), None).await.0,
        403
    );
    assert_eq!(request(&router, "GET", url, None, None).await.0, 401);
    // A header-only export with no plays.
    let (status, body) = request(&router, "GET", url, Some(&admin), None).await;
    assert_eq!(
        (status, body["text"].as_str().unwrap()),
        (StatusCode::OK, "started_utc,account,title,mode,live\r\n")
    );

    // A title with a quote, a comma and a formula prefix; more rows than one
    // database read.
    app.db
        .call(move |c| {
            c.execute("UPDATE items SET series='',title='=HYPERLINK(\"x\"), part 1' WHERE id=?", [id])?;
            // The oldest row: an oversized title, cut on export.
            c.execute("INSERT INTO ovl_playback_history(user_id,title,live,mode,started,last_seen) VALUES(1,?1,1,'auto',1600000000,1600000000)", ["é".repeat(2000)])?;
            let tx = c.transaction()?;
            for n in 0..12_001_i64 {
                tx.execute(
                    "INSERT INTO ovl_playback_history(user_id,title,live,mode,started,last_seen) VALUES(1,'bulk',0,'remux',?1,?1)",
                    [1_700_000_000 + n],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
        .unwrap();
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    ovl_server::activity::record(&app, viewer_id, id, false, "direct", 1_800_000_000).await;

    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(url)
                .header("Authorization", format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()["content-type"],
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename=\"play-history.csv\""
    );
    let text = String::from_utf8(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(
        lines.len(),
        1 + 12_003 + 1,
        "header, every row, trailing break"
    );
    assert_eq!(lines[0], "started_utc,account,title,mode,live");
    // Newest first; spreadsheet formulas made literal; quotes doubled.
    assert_eq!(
        lines[1],
        "2027-01-15T08:00:00Z,\"'=viewer\",\"'=HYPERLINK(\"\"x\"\"), part 1\",\"direct\",no"
    );
    assert_eq!(
        lines[2],
        format!("{},\"admin\",\"bulk\",\"remux\",no", rfc3339(1_700_012_000))
    );
    assert_eq!(
        lines[12_002],
        "2023-11-14T22:13:20Z,\"admin\",\"bulk\",\"remux\",no"
    );
    assert_eq!(
        lines[12_003],
        format!(
            "2020-09-13T12:26:40Z,\"admin\",\"{}\",\"auto\",yes",
            "é".repeat(500)
        )
    );
    assert_eq!(lines[12_004], "");

    // One export at a time: a body not yet read holds the slot, and a client
    // that goes away releases it.
    let unread = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(url)
                .header("Authorization", format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unread.status(), 200);
    assert_eq!(
        request(&router, "GET", url, Some(&admin), None).await.0,
        429
    );
    drop(unread);
    assert_eq!(
        request(&router, "GET", url, Some(&admin), None).await.0,
        200
    );
}

fn rfc3339(seconds: u64) -> String {
    humantime::format_rfc3339_seconds(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
        .to_string()
}

#[tokio::test]
async fn an_export_cut_short_fails_instead_of_ending_cleanly() {
    for cause in ["shutdown", "database"] {
        let root = TempDir::new().unwrap();
        let (app, router, admin) = setup(&root).await;
        app.db
            .call(|c| {
                let tx = c.transaction()?;
                for n in 0..6_000_i64 {
                    tx.execute(
                        "INSERT INTO ovl_playback_history(user_id,title,live,mode,started,last_seen) VALUES(1,'bulk',0,'remux',?1,?1)",
                        [1_700_000_000 + n],
                    )?;
                }
                tx.commit()?;
                Ok(())
            })
            .await
            .unwrap();
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/activity/history.csv")
                    .header("Authorization", format!("Bearer {admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let mut body = response.into_body();
        let header = body.frame().await.unwrap().unwrap().into_data().unwrap();
        assert_eq!(&header[..], b"started_utc,account,title,mode,live\r\n");
        match cause {
            "shutdown" => app.cancel.cancel(),
            _ => app.db.shutdown().await.unwrap(),
        }
        assert!(
            body.collect().await.is_err(),
            "{cause}: a cut-off export must not end cleanly"
        );
    }
}

async fn login_from(router: &Router, name: &str, device: &str) -> String {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/login")
                .header("X-OVL-Request", "1")
                .header("Content-Type", "application/json")
                .header("User-Agent", device)
                .body(Body::from(
                    json!({"Name":name,"Password":"test-password-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    body["token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn accounts_see_and_sign_out_their_own_sessions() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let phone = login_from(&router, "viewer", "Phone browser").await;
    let long = "x".repeat(300);
    let laptop = login_from(&router, "viewer", &long).await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&phone), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    // A session from before details were kept, and an expired one.
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO sessions VALUES('legacy',?,?)",
                rusqlite::params![viewer_id, ovl_server::auth::now() + 3600],
            )?;
            c.execute(
                "INSERT INTO sessions VALUES('expired',?,?)",
                rusqlite::params![viewer_id, ovl_server::auth::now() - 1],
            )?;
            c.execute(
                "INSERT INTO ovl_session_info VALUES('expired','00000000000000000000000000000000',0,'Old')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, list) = request(&router, "GET", "/api/v1/me/sessions", Some(&phone), None).await;
    assert_eq!(status, 200);
    assert_eq!(list["earlier"], 1);
    let sessions = list["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "{list}");
    let by = |device: &str| {
        sessions
            .iter()
            .find(|s| s["device"] == device)
            .unwrap()
            .clone()
    };
    let phone_row = by("Phone browser");
    let laptop_row = by(&"x".repeat(200));
    assert_eq!(
        (phone_row["current"].clone(), laptop_row["current"].clone()),
        (json!(true), json!(false))
    );
    for row in [&phone_row, &laptop_row] {
        let id = row["id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert!(
            id != phone
                && id != laptop
                && !ovl_server::auth::digest(&phone).contains(id)
                && !ovl_server::auth::digest(&laptop).contains(id)
        );
        assert!(row["expires"].as_i64().unwrap() > row["created"].as_i64().unwrap());
    }
    // The administrator's own list does not include the viewer's sessions,
    // and nobody can sign out another account's session by its ID.
    let (_, mine) = request(&router, "GET", "/api/v1/me/sessions", Some(&admin), None).await;
    assert!(
        mine["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["device"] != "Phone browser")
    );
    let laptop_url = format!("/api/v1/me/sessions/{}", laptop_row["id"].as_str().unwrap());
    assert_eq!(
        request(&router, "DELETE", &laptop_url, Some(&admin), None)
            .await
            .0,
        404
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&laptop), None)
            .await
            .0,
        200
    );
    // Signing out one session ends it at once.
    assert_eq!(
        request(&router, "DELETE", &laptop_url, Some(&phone), None)
            .await
            .0,
        200
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&laptop), None)
            .await
            .0,
        401
    );
    assert_eq!(
        request(&router, "DELETE", &laptop_url, Some(&phone), None)
            .await
            .0,
        404
    );
    // Signing out the others keeps this one and ends the rest, including the
    // earlier session.
    let tablet = login_from(&router, "viewer", "Tablet").await;
    let (status, body) = request(
        &router,
        "POST",
        "/api/v1/me/sessions/sign-out-others",
        Some(&phone),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["signed_out"], 3, "tablet, legacy and the expired row");
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&tablet), None)
            .await
            .0,
        401
    );
    let (_, list) = request(&router, "GET", "/api/v1/me/sessions", Some(&phone), None).await;
    assert_eq!(
        (
            list["sessions"].as_array().unwrap().len(),
            list["earlier"].clone()
        ),
        (1, json!(0))
    );
    // Only administrators sign an account out everywhere.
    let url = format!("/api/v1/users/{viewer_id}/sessions");
    assert_eq!(
        request(&router, "DELETE", &url, Some(&phone), None).await.0,
        403
    );
    assert_eq!(
        request(
            &router,
            "DELETE",
            "/api/v1/users/9999/sessions",
            Some(&admin),
            None
        )
        .await
        .0,
        404
    );
    let (status, body) = request(&router, "DELETE", &url, Some(&admin), None).await;
    assert_eq!(
        (status, body["signed_out"].clone()),
        (StatusCode::OK, json!(1))
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&phone), None)
            .await
            .0,
        401
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&admin), None)
            .await
            .0,
        200
    );
    // Details of ended sessions are never listed, and maintenance removes
    // them: here a logout and a deletion made without enforcing keys.
    let leaving = login_from(&router, "viewer", "Leaving").await;
    let staying = login_from(&router, "viewer", "Staying").await;
    assert_eq!(
        request(&router, "POST", "/api/v1/logout", Some(&leaving), None)
            .await
            .0,
        200
    );
    let staying_hash = ovl_server::auth::digest(&staying);
    app.db
        .call(move |c| {
            c.execute_batch("PRAGMA foreign_keys=OFF")?;
            c.execute("DELETE FROM sessions WHERE token<>?", [&staying_hash])?;
            c.execute_batch("PRAGMA foreign_keys=ON")?;
            Ok(())
        })
        .await
        .unwrap();
    let (_, list) = request(&router, "GET", "/api/v1/me/sessions", Some(&staying), None).await;
    assert_eq!(list["sessions"].as_array().unwrap().len(), 1, "{list}");
    let stale: i64 = app
        .db
        .call(|c| Ok(c.query_row("SELECT count(*) FROM ovl_session_info", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert!(stale > 1, "ended sessions leave details until maintenance");
    app.db
        .call(|c| Ok(ovl_server::sessions::prune(c)?))
        .await
        .unwrap();
    let orphans: i64 = app
        .db
        .call(|c| Ok(c.query_row("SELECT count(*) FROM ovl_session_info i WHERE NOT EXISTS(SELECT 1 FROM sessions s WHERE s.token=i.token)", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(orphans, 0);
}

#[tokio::test]
async fn session_listing_edges_and_signing_yourself_out_everywhere() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    // No User-Agent: an empty label.
    let bare = account(&router, "admin").await;
    // Cookie authentication marks the current session too.
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/me/sessions")
                .header("Cookie", format!("ovl_session={bare}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let list: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let current: Vec<&Value> = list["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["current"] == true)
        .collect();
    assert_eq!(current.len(), 1, "{list}");
    assert_eq!(current[0]["device"], "");
    assert_eq!(list["unlisted"], 0);
    // Beyond 200 recorded sign-ins the rest are counted, not listed.
    app.db
        .call(|c| {
            let tx = c.transaction()?;
            for n in 0..205 {
                tx.execute(
                    "INSERT INTO sessions VALUES(?,1,?)",
                    rusqlite::params![format!("bulk{n}"), ovl_server::auth::now() + 3600],
                )?;
                tx.execute(
                    "INSERT INTO ovl_session_info VALUES(?,?,0,'Bulk')",
                    rusqlite::params![format!("bulk{n}"), format!("{n:032}")],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
        .unwrap();
    let (_, list) = request(&router, "GET", "/api/v1/me/sessions", Some(&bare), None).await;
    let total = 205 + 2; // the setup and helper sign-ins
    assert_eq!(list["sessions"].as_array().unwrap().len(), 200);
    assert_eq!(list["unlisted"], total - 200);
    // An administrator signing themselves out everywhere ends this request's
    // session as well.
    let (status, body) = request(
        &router,
        "DELETE",
        "/api/v1/users/1/sessions",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        (status, body["signed_out"].clone()),
        (StatusCode::OK, json!(total))
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&admin), None)
            .await
            .0,
        401
    );
    assert_eq!(
        request(&router, "GET", "/api/v1/me", Some(&bare), None)
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn versions_and_extras_come_from_a_films_folder_under_each_readers_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let movies = root.path().join("movies");
    let files = [
        "Film (2020)/Film (2020).mkv",
        "Film (2020)/Film (2020) - Director's Cut.mkv",
        "Film (2020)/Trailers/Teaser.mp4",
        "Film (2020)/Behind The Scenes/Making of.mkv",
        "Film (2020)/Notes.mkv",
        "Film (2020)/Trailers/Old/Deep.mkv",
        "Film (2020) Remastered/Film (2020) Remastered.mkv",
        "Loose.mkv",
    ];
    for f in files {
        let path = movies.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
    }
    let movies = std::fs::canonicalize(&movies).unwrap();
    let tv = root.path().join("tv").join("Show");
    std::fs::create_dir_all(&tv).unwrap();
    std::fs::write(tv.join("Show.mkv"), b"x").unwrap();
    std::fs::write(tv.join("Show - S01E01.mkv"), b"x").unwrap();
    let tv = std::fs::canonicalize(root.path().join("tv")).unwrap();
    let ids: Vec<i64> = app
        .db
        .call(move |c| {
            let mut ids = Vec::new();
            for (root, kind, names) in [
                (&movies, "movie", files.to_vec()),
                (&tv, "tv", vec!["Show/Show.mkv", "Show/Show - S01E01.mkv"]),
            ] {
                c.execute(
                    "INSERT INTO libraries(name,path,kind) VALUES(?,?,?)",
                    rusqlite::params![kind, root.to_string_lossy(), kind],
                )?;
                let library = c.last_insert_rowid();
                for name in names {
                    let path = root.join(name);
                    let title = path.file_stem().unwrap().to_string_lossy().into_owned();
                    c.execute("INSERT INTO items(title) VALUES(?)", [&title])?;
                    let item = c.last_insert_rowid();
                    c.execute(
                        "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,1)",
                        rusqlite::params![item, library, path.to_string_lossy()],
                    )?;
                    ids.push(item);
                }
            }
            Ok(ids)
        })
        .await
        .unwrap();
    let related = |token: String, id: i64| {
        let router = router.clone();
        async move {
            request(
                &router,
                "GET",
                &format!("/api/v1/items/{id}/related"),
                Some(&token),
                None,
            )
            .await
        }
    };
    let (status, body) = related(admin.clone(), ids[0]).await;
    assert_eq!(status, 200, "{body}");
    let summary = |list: &Value, keys: &[&str]| -> Value {
        list.as_array()
            .unwrap()
            .iter()
            .map(|v| {
                keys.iter()
                    .map(|k| (k.to_string(), v[*k].clone()))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            })
            .collect::<Vec<Value>>()
            .into()
    };
    assert_eq!(
        summary(&body["versions"], &["id", "label", "current"]),
        json!([
            {"id": ids[0], "label": "", "current": true},
            {"id": ids[1], "label": "Director's Cut", "current": false},
        ])
    );
    assert_eq!(
        summary(&body["extras"], &["id", "kind"]),
        json!([
            {"id": ids[3], "kind": "Behind The Scenes"},
            {"id": ids[2], "kind": "Trailers"},
        ])
    );
    // Each carries the item as the library lists it, ready to open.
    assert_eq!(body["extras"][0]["item"]["title"], "Making of");
    assert_eq!(body["versions"][1]["item"]["id"], ids[1]);
    assert!(body["versions"][1]["item"].get("position").is_some());
    // From the other version, the same family.
    let (_, body) = related(admin.clone(), ids[1]).await;
    assert_eq!(body["versions"][1]["current"], true);
    assert_eq!(body["extras"].as_array().unwrap().len(), 2);
    // An extra, a stray file, a film with a similar folder name, a loose
    // file and TV episodes have no family.
    for id in [ids[2], ids[4], ids[6], ids[7], ids[8], ids[9]] {
        let (status, body) = related(admin.clone(), id).await;
        assert_eq!(
            (status, body),
            (StatusCode::OK, json!({"versions": [], "extras": []})),
            "item {id}"
        );
    }
    // Readers see only what they may: a viewer without the library gets 404,
    // and a rating limit hides a version (one left is no choice).
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    assert_eq!(related(viewer.clone(), ids[0]).await.0, 404);
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let library: i64 = app
        .db
        .call(|c| {
            Ok(
                c.query_row("SELECT id FROM libraries WHERE kind='movie'", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .await
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/access"),
        Some(&admin),
        Some(json!({"Libraries":[library]})),
    )
    .await;
    assert_eq!(status, 200);
    let cut = ids[1];
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')",
                [cut],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":12,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = related(viewer.clone(), ids[0]).await;
    assert_eq!(status, 200);
    assert_eq!(body["versions"], json!([]));
    assert_eq!(body["extras"].as_array().unwrap().len(), 2);
    // The hidden version itself is not found.
    assert_eq!(related(viewer.clone(), cut).await.0, 404);
}

#[tokio::test]
async fn film_families_skip_other_libraries_deep_files_and_the_library_root() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let sep = std::path::MAIN_SEPARATOR;
    let movies = format!("{}{sep}Movies", root.path().display());
    let deep = ovl_server::related::FOLDER_FILES + 5;
    let movies_db = movies.clone();
    let ids: Vec<i64> = app
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            tx.execute(
                "INSERT INTO libraries(id,name,path,kind) VALUES(10,'Movies',?,'movie')",
                [&movies_db],
            )?;
            // Another library whose files share the folder's path prefix.
            tx.execute(
                "INSERT INTO libraries(id,name,path,kind) VALUES(11,'Other',?,'movie')",
                [format!("{movies_db}{sep}Other")],
            )?;
            let mut ids = Vec::new();
            let add = |library: i64, path: String| -> rusqlite::Result<i64> {
                let title = std::path::Path::new(&path)
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                tx.execute("INSERT INTO items(title) VALUES(?)", [&title])?;
                let item = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,1)",
                    rusqlite::params![item, library, path],
                )?;
                Ok(item)
            };
            let film = format!("{movies_db}{sep}Film (2020)");
            ids.push(add(10, format!("{film}{sep}Film (2020).mkv"))?); // 0
            ids.push(add(10, format!("{film}{sep}Film (2020) - Cut.mkv"))?); // 1
            ids.push(add(10, format!("{film}{sep}Trailers{sep}Teaser.mkv"))?); // 2
            ids.push(add(10, format!("{film}{sep}Trailers{sep}Rated.mkv"))?); // 3
            ids.push(add(11, format!("{film}{sep}Film (2020) - Other.mkv"))?); // 4
            // The library root's own name, and root-level lookalikes.
            ids.push(add(10, format!("{movies_db}{sep}Movies.mkv"))?); // 5
            ids.push(add(10, format!("{movies_db}{sep}Movies - Copy.mkv"))?); // 6
            // An extra named by its ending, beside the film.
            ids.push(add(10, format!("{film}{sep}Film (2020)-trailer.mkv"))?); // 7
            // Deep files sorting before the versions, more than the cap.
            for n in 0..deep {
                add(
                    10,
                    format!("{film}{sep}Behind The Scenes{sep}A{sep}{n:05}.mkv"),
                )?;
            }
            tx.commit()?;
            Ok(ids)
        })
        .await
        .unwrap();
    let related = |token: String, id: i64| {
        let router = router.clone();
        async move {
            request(
                &router,
                "GET",
                &format!("/api/v1/items/{id}/related"),
                Some(&token),
                None,
            )
            .await
        }
    };
    let ids_of = |list: &Value| -> Vec<i64> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_i64().unwrap())
            .collect()
    };
    let (status, body) = related(admin.clone(), ids[0]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        ids_of(&body["versions"]),
        vec![ids[0], ids[1]],
        "other library and deep files excluded"
    );
    assert_eq!(ids_of(&body["extras"]), vec![ids[7], ids[3], ids[2]]);
    assert_eq!(body["extras"][0]["kind"], "Trailers");
    // A file named after the library's own folder is not a film folder, and
    // an extra has no family of its own.
    for id in [ids[5], ids[6], ids[7]] {
        assert_eq!(
            related(admin.clone(), id).await.1,
            json!({"versions": [], "extras": []})
        );
    }
    // A rating limit hides an extra.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"limited","Password":"test-password-123","Libraries":[10]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "limited").await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let rated = ids[3];
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')",
                [rated],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":12,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, body) = related(viewer.clone(), ids[0]).await;
    assert_eq!(ids_of(&body["versions"]), vec![ids[0], ids[1]]);
    assert_eq!(ids_of(&body["extras"]), vec![ids[7], ids[2]]);
    // The lookup is a range on the path index, not a read of the library.
    let plan: Vec<String> = app
        .db
        .call(|c| {
            let mut s = c.prepare(&format!(
                "EXPLAIN QUERY PLAN {}",
                ovl_server::related::sql()
            ))?;
            let mut n = s.parameter_count();
            let args: Vec<rusqlite::types::Value> = std::iter::from_fn(|| {
                (n > 0).then(|| {
                    n -= 1;
                    rusqlite::types::Value::Integer(1)
                })
            })
            .collect();
            Ok(
                s.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))?
                    .collect::<rusqlite::Result<_>>()?,
            )
        })
        .await
        .unwrap();
    let plan = plan.join("\n");
    assert!(plan.contains("path>? AND path<?"), "{plan}");
    assert!(!plan.contains("TEMP B-TREE"), "{plan}");
}

#[tokio::test]
async fn discovery_filters_watched_state_stars_and_newest_first() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("disc");
    std::fs::create_dir_all(&media).unwrap();
    for name in ["Alpha.mkv", "Beta.mkv", "Gamma.mkv"] {
        std::fs::write(media.join(name), b"film").unwrap();
    }
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Disc","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let library = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    // Added later: a new file found by a second scan.
    std::fs::write(media.join("Delta.mkv"), b"film").unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let id = |title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (alpha, beta, gamma, delta) = (id("Alpha"), id("Beta"), id("Gamma"), id("Delta"));
    // Newest first: Delta came in a later scan; the first scan's files are
    // in the order it found them.
    let mut newest = vec![alpha, beta, gamma];
    newest.sort_unstable_by(|a, b| b.cmp(a));
    newest.insert(0, delta);
    let newest_seen = |hidden: i64| {
        newest
            .iter()
            .copied()
            .filter(|i| *i != hidden)
            .collect::<Vec<_>>()
    };
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[library]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    // The viewer watched Alpha and part of Beta, and starred Beta and Gamma.
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO progress(user_id,item_id,position,watched,updated) VALUES(?,?,0,1,1),(?,?,30,0,2)",
                rusqlite::params![viewer_id, alpha, viewer_id, beta],
            )?;
            c.execute(
                "INSERT INTO ovl_user_items(user_id,item_id,favorite,stars,updated) VALUES(?,?,0,4,1),(?,?,0,2,1)",
                rusqlite::params![viewer_id, beta, viewer_id, gamma],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        listed(&router, "/api/v1/items?watched=true", &viewer).await,
        vec![alpha]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?watched=false", &viewer).await,
        vec![beta, delta, gamma]
    );
    assert_eq!(
        listed(
            &router,
            &format!("/api/v1/items?watched=false&library={library}&q=Gamma"),
            &viewer
        )
        .await,
        vec![gamma]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?stars=3", &viewer).await,
        vec![beta]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?stars=1", &viewer).await,
        vec![beta, gamma]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?sort=added", &viewer).await,
        newest
    );
    assert_eq!(
        listed(
            &router,
            &format!("/api/v1/items?sort=added&library={library}&limit=2"),
            &viewer
        )
        .await,
        newest[..2].to_vec()
    );
    assert_eq!(
        listed(&router, "/api/v1/items?sort=added&offset=3", &viewer).await,
        vec![newest[3]]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?sort=title", &viewer).await,
        vec![alpha, beta, delta, gamma]
    );
    // Watched state and stars are each account's own.
    assert_eq!(
        listed(&router, "/api/v1/items?watched=true", &admin).await,
        Vec::<i64>::new()
    );
    assert!(
        listed(&router, "/api/v1/items?stars=1", &admin)
            .await
            .is_empty()
    );
    for bad in [
        "watched=yes",
        "watched=1",
        "stars=0",
        "stars=6",
        "stars=x",
        "sort=random",
        "sort=ADDED",
    ] {
        let (status, _) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{bad}"),
            Some(&viewer),
            None,
        )
        .await;
        assert_eq!(status, 400, "{bad}");
    }
    // A parental limit still hides a title under every filter.
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')",
                [gamma],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        listed(&router, "/api/v1/items?stars=1", &viewer).await,
        vec![beta]
    );
    assert_eq!(
        listed(&router, "/api/v1/items?sort=added", &viewer).await,
        newest_seen(gamma)
    );
    // Smart collections keep the filters and run them for the reader.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&viewer),
        Some(json!({"Kind":"collection","Name":"New to me","ItemIDs":[],"Rule":{"Watched":false,"Sort":"added"}})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let list = v["id"].as_i64().unwrap();
    let (status, v) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{list}"),
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let titles: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles[0], "Delta");
    let mut rest = titles[1..].to_vec();
    rest.sort_unstable();
    assert_eq!(rest, ["Beta"]);
    assert_eq!(v["rule"], json!({"Watched":false,"Sort":"added"}));
    for rule in [
        json!({"Stars":0}),
        json!({"Stars":6}),
        json!({"Sort":"random"}),
        json!({"Watched":"no"}),
    ] {
        let (status, _) = request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&viewer),
            Some(json!({"Kind":"collection","Name":"Bad","ItemIDs":[],"Rule":rule})),
        )
        .await;
        assert_eq!(status, 400, "{rule}");
    }
    app.shutdown().await;
}

#[tokio::test]
async fn discovery_filters_answer_alike_for_few_and_many_matches_and_follow_grants() {
    // Past the census bound (2000) the filters are checked row by row; below
    // it they start from the reader's own rows. Both must give the same
    // titles, confined to the reader's libraries.
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let mut libraries = vec![];
    for name in ["Films", "Other"] {
        let media = root.path().join(name);
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join(format!("{name} Seen.mkv")), b"film").unwrap();
        std::fs::write(media.join(format!("{name} Fresh.mkv")), b"film").unwrap();
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":media,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        libraries.push(v["id"].as_i64().unwrap());
    }
    let (films, other) = (libraries[0], libraries[1]);
    scan_and_wait(&app).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[films]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let titles = async |path: &str, token: &str| -> Vec<String> {
        let (status, v) = request(&router, "GET", path, Some(token), None).await;
        assert_eq!(status, 200, "{path}: {v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_owned())
            .collect()
    };
    // Watched and starred: each library's "Seen" title.
    let mark = |count: i64| {
        app.db.call(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO progress(user_id,item_id,position,watched,updated) SELECT ?,id,0,1,1 FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [viewer_id],
            )?;
            c.execute(
                "INSERT OR REPLACE INTO ovl_user_items(user_id,item_id,favorite,stars,updated) SELECT ?,id,0,5,1 FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [viewer_id],
            )?;
            // The same titles have a genre and a year.
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_genres(item_id,genre) SELECT id,'Noir' FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [],
            )?;
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_studios(item_id,studio) SELECT id,'Noir Co' FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [],
            )?;
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_people(item_id,position,kind,name,role) SELECT id,0,'actor','Noir Star','' FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [],
            )?;
            // And an artist, kept apart from cast and crew.
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_artists(item_id,position,name) SELECT id,0,'Noir Band' FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [],
            )?;
            c.execute(
                "INSERT OR REPLACE INTO ovl_item_details(item_id,year) SELECT id,1950 FROM items WHERE title LIKE '% Seen' OR title LIKE 'Bulk %'",
                [],
            )?;
            Ok(count)
        })
    };
    mark(0).await.unwrap();
    let check = async |label: &str| {
        assert_eq!(
            titles("/api/v1/items?watched=true", &viewer).await,
            ["Films Seen"],
            "{label}"
        );
        assert_eq!(
            titles(
                &format!("/api/v1/items?watched=true&library={films}"),
                &viewer
            )
            .await,
            ["Films Seen"],
            "{label}"
        );
        assert_eq!(
            titles(&format!("/api/v1/items?stars=5&library={other}"), &viewer).await,
            Vec::<String>::new(),
            "{label}"
        );
        assert_eq!(
            titles("/api/v1/items?stars=5&q=Films", &viewer).await,
            ["Films Seen"],
            "{label}"
        );
        assert_eq!(
            titles("/api/v1/items?watched=true&q=Seen", &viewer).await,
            ["Films Seen"],
            "{label}"
        );
        assert_eq!(
            titles("/api/v1/items?stars=5&sort=added", &viewer).await,
            ["Films Seen"],
            "{label}"
        );
        assert_eq!(
            titles("/api/v1/items?watched=false", &viewer).await,
            ["Films Fresh"],
            "{label}"
        );
        for query in [
            "genre=noir".to_owned(),
            format!("genre=Noir&library={films}"),
            "year_from=1950&year_to=1950".to_owned(),
            format!("year_to=1960&library={films}"),
            "genre=Noir&q=Films".to_owned(),
            "year_from=1900&q=Seen".to_owned(),
            "genre=Noir&year_to=1950&sort=added".to_owned(),
            "studio=noir%20co".to_owned(),
            format!("studio=Noir%20Co&library={films}"),
            "studio=Noir%20Co&q=Films".to_owned(),
            "studio=Noir%20Co&genre=Noir&sort=added".to_owned(),
            "person=noir%20star".to_owned(),
            format!("person=Noir%20Star&library={films}"),
            "person=Noir%20Star&q=Films".to_owned(),
            "person=Noir%20Star&studio=Noir%20Co&sort=added".to_owned(),
            "person=noir%20band".to_owned(),
            format!("person=Noir%20Band&library={films}"),
            "person=Noir%20Band&q=Films".to_owned(),
            "person=Noir%20Band&studio=Noir%20Co&sort=added".to_owned(),
        ] {
            assert_eq!(
                titles(&format!("/api/v1/items?{query}"), &viewer).await,
                ["Films Seen"],
                "{label}: {query}"
            );
        }
        assert_eq!(
            titles(
                &format!("/api/v1/items?genre=Noir&library={other}"),
                &viewer
            )
            .await,
            Vec::<String>::new(),
            "{label}"
        );
    };
    check("few").await;
    // Many: 2100 more watched and starred titles in a library the viewer
    // cannot read, so the census passes its bound.
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            for n in 0..2100 {
                tx.execute(
                    "INSERT INTO items(title) VALUES(?)",
                    [format!("Bulk {n:05}")],
                )?;
                let item = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,0)",
                    rusqlite::params![item, other, format!("/nowhere/bulk-{n}.mkv")],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
        .unwrap();
    mark(0).await.unwrap();
    check("many").await;
    // The administrator sees the other library under both plans.
    assert_eq!(
        titles(
            &format!("/api/v1/items?watched=true&library={other}&limit=2"),
            &admin
        )
        .await,
        Vec::<String>::new(),
        "the administrator's own watched state is empty"
    );
    // Removing the grant hides everything under every filter.
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/access"),
        Some(&admin),
        Some(json!({"Libraries":[]})),
    )
    .await;
    assert_eq!(status, 200);
    for path in [
        "/api/v1/items?watched=true",
        "/api/v1/items?stars=5",
        "/api/v1/items?stars=5&sort=added",
        "/api/v1/items?watched=false",
    ] {
        assert!(titles(path, &viewer).await.is_empty(), "{path}");
    }
    app.shutdown().await;
}

#[tokio::test]
async fn administrators_set_a_daily_time_that_survives_a_restart() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let url = "/api/v1/admin/schedules/library-scan";
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    assert_eq!(
        request(
            &router,
            "PUT",
            url,
            Some(&viewer),
            Some(json!({"daily_at":"03:00"}))
        )
        .await
        .0,
        403
    );
    for body in [
        json!({"daily_at":"24:00"}),
        json!({"daily_at":"3:00"}),
        json!({"daily_at":"03:60"}),
        json!({"daily_at":"0300"}),
        json!({"daily_at":""}),
        json!({"daily_at":300}),
        json!({"daily_at":"03:00","extra":1}),
        json!({"daily_at":"03:00","interval_seconds":59}),
        json!({}),
    ] {
        assert_eq!(
            request(&router, "PUT", url, Some(&admin), Some(body.clone()))
                .await
                .0,
            400,
            "{body}"
        );
    }
    // A refused change stores nothing.
    let activity = |router: Router, admin: String| async move {
        request(&router, "GET", "/api/v1/admin/activity", Some(&admin), None)
            .await
            .1
    };
    let before = activity(router.clone(), admin.clone()).await;
    assert_eq!(before["tasks"][0]["daily_at"], Value::Null);
    assert_eq!(before["tasks"][0]["next_run"], Value::Null);
    assert!(before["utc_offset_seconds"].is_i64());
    // Set, with the interval left as it was.
    let (status, body) = request(
        &router,
        "PUT",
        url,
        Some(&admin),
        Some(json!({"daily_at":"03:30"})),
    )
    .await;
    assert_eq!(
        (
            status,
            body["daily_at"].clone(),
            body["interval_seconds"].clone()
        ),
        (StatusCode::OK, json!("03:30"), json!(3600))
    );
    let (status, body) = request(
        &router,
        "PUT",
        "/api/v1/admin/schedules/live-tv-refresh",
        Some(&admin),
        Some(json!({"daily_at":"23:59","interval_seconds":7200})),
    )
    .await;
    assert_eq!(
        (
            status,
            body["daily_at"].clone(),
            body["interval_seconds"].clone()
        ),
        (StatusCode::OK, json!("23:59"), json!(7200))
    );
    let now = ovl_server::auth::now();
    let after = activity(router.clone(), admin.clone()).await;
    let next = after["tasks"][0]["next_run"].as_i64().unwrap();
    assert!(next > now && next <= now + 90_000, "{next} {now}");
    let local: String = rusqlite::Connection::open_in_memory()
        .unwrap()
        .query_row(
            "SELECT strftime('%H:%M',?,'unixepoch','localtime')",
            [next],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(local, "03:30");
    assert!(after["tasks"][1]["next_run"].is_i64());
    // Survives a restart; clearing returns to the interval and keeps it.
    app.shutdown().await;
    drop(router);
    drop(app);
    let app = App::open(config(root.path())).unwrap();
    let router = app.router();
    let admin = account(&router, "admin").await;
    let restarted = activity(router.clone(), admin.clone()).await;
    assert_eq!(restarted["tasks"][0]["daily_at"], "03:30");
    assert_eq!(restarted["tasks"][1]["daily_at"], "23:59");
    assert_eq!(restarted["tasks"][1]["interval_seconds"], 7200);
    let (status, body) = request(
        &router,
        "PUT",
        url,
        Some(&admin),
        Some(json!({"daily_at":null})),
    )
    .await;
    assert_eq!(
        (
            status,
            body["daily_at"].clone(),
            body["interval_seconds"].clone()
        ),
        (StatusCode::OK, Value::Null, json!(3600))
    );
    let cleared = activity(router.clone(), admin.clone()).await;
    assert_eq!(cleared["tasks"][0]["next_run"], Value::Null);
    // Both cleared together.
    let (status, body) = request(
        &router,
        "PUT",
        "/api/v1/admin/schedules/live-tv-refresh",
        Some(&admin),
        Some(json!({"interval_seconds":null,"daily_at":null})),
    )
    .await;
    assert_eq!(
        (
            status,
            body["daily_at"].clone(),
            body["interval_seconds"].clone()
        ),
        (StatusCode::OK, Value::Null, json!(12 * 3600))
    );
    assert_eq!(cleared["tasks"][1]["daily_at"], "23:59");
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "waits up to two minutes of the real clock for a daily scan time"]
async fn a_daily_scan_time_starts_the_scan_at_that_minute() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    add_media(&app, root.path()).await;
    app.background();
    let local = |at: i64| -> (String, i64) {
        rusqlite::Connection::open_in_memory()
            .unwrap()
            .query_row(
                "SELECT strftime('%H:%M',?1,'unixepoch','localtime'),CAST(strftime('%S',?1,'unixepoch','localtime') AS INTEGER)",
                [at],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    // Not in the last seconds of a minute, so "the next minute" is clear.
    while local(ovl_server::auth::now()).1 > 50 {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let next_minute = local(ovl_server::auth::now() + 60).0;
    let (status, body) = request(
        &router,
        "PUT",
        "/api/v1/admin/schedules/library-scan",
        Some(&admin),
        Some(json!({"daily_at":next_minute})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        app.last_scan.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "no scan before the daily time"
    );
    tokio::time::timeout(Duration::from_secs(80), async {
        while app.last_scan.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the daily time did not start a scan");
    let finished = app.last_scan.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        local(finished).0,
        next_minute,
        "the scan ran at the daily time"
    );
    app.shutdown().await;
}

#[tokio::test]
#[ignore = "requires FFmpeg/FFprobe; software acceptance"]
async fn mislabelled_music_has_no_embedded_lyrics_rather_than_an_error() {
    let root = TempDir::new().unwrap();
    let (app, router, token) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("music");
    std::fs::create_dir(&dir).unwrap();
    // FLAC content with lyrics, named as MP3: only the MP3 demuxer may read it.
    let track = dir.join("Mislabelled.mp3");
    let flac = root.path().join("real.flac");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=1",
        "-c:a",
        "flac",
        "-metadata",
        "LYRICS=Hidden line",
        flac.to_str().unwrap(),
    ]);
    std::fs::copy(&flac, &track).unwrap();
    let id = add_file(&app, &dir, &track, true).await;
    let (status, body) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{id}/lyrics"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!((status, body), (StatusCode::OK, json!({"lines":[]})));
    app.shutdown().await;
}

#[tokio::test]
async fn genres_and_years_come_from_nfos_and_file_names_and_follow_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let (open, closed) = (root.path().join("open"), root.path().join("closed"));
    std::fs::create_dir_all(&open).unwrap();
    std::fs::create_dir_all(&closed).unwrap();
    for (dir, name) in [
        (&open, "Alpha.mkv"),
        (&open, "Beta.mkv"),
        (&open, "Heat (1995).mkv"),
        (&closed, "Gamma.mkv"),
    ] {
        std::fs::write(dir.join(name), b"film").unwrap();
    }
    std::fs::write(
        open.join("Alpha.nfo"),
        "<movie><title>Alpha</title><year>2001</year><genre>Drama / Crime</genre><actor><genre>Nope</genre></actor></movie>",
    )
    .unwrap();
    std::fs::write(
        open.join("Beta.nfo"),
        "<movie><title>Beta</title><premiered>2010-04-01</premiered><genre>drama</genre></movie>",
    )
    .unwrap();
    std::fs::write(
        closed.join("Gamma.nfo"),
        "<movie><title>Gamma</title><year>2003</year><genre>Horror</genre><genre>Drama</genre></movie>",
    )
    .unwrap();
    let mut libraries = vec![];
    for (name, path) in [("Open", &open), ("Closed", &closed)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        libraries.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[libraries[0]]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let titles = async |token: &str, query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{query}"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{query}: {v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_owned())
            .collect()
    };
    // Genres match without regard to case, only from the root's children.
    assert_eq!(titles(&viewer, "genre=DRAMA").await, ["Alpha", "Beta"]);
    assert_eq!(
        titles(&admin, "genre=drama").await,
        ["Alpha", "Beta", "Gamma"]
    );
    assert_eq!(
        titles(&viewer, &format!("genre=Drama&library={}", libraries[0])).await,
        ["Alpha", "Beta"]
    );
    assert!(titles(&admin, "genre=Nope").await.is_empty());
    assert!(titles(&viewer, "genre=Horror").await.is_empty());
    // Years: the NFO's <year>, then <premiered>, then "(YYYY)" in the name.
    assert_eq!(
        titles(&viewer, "year_from=2000&year_to=2005").await,
        ["Alpha"]
    );
    assert_eq!(
        titles(&viewer, &format!("year_to=1999&library={}", libraries[0])).await,
        ["Heat (1995)"]
    );
    assert_eq!(titles(&viewer, "year_from=2005").await, ["Beta"]);
    assert_eq!(
        titles(&admin, "year_from=2002&genre=Drama&sort=added").await,
        ["Gamma", "Beta"]
    );
    let (_, rows) = request(
        &router,
        "GET",
        "/api/v1/items?genre=Crime",
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(rows[0]["year"], 2001);
    for query in [
        "year_from=1799",
        "year_to=2201",
        "year_from=x",
        "year_from=2005&year_to=2000",
        &format!("genre={}", "x".repeat(65)),
    ] {
        let (status, _) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{query}"),
            Some(&viewer),
            None,
        )
        .await;
        assert_eq!(status, 400, "{query}");
    }
    // The genre list names only genres of titles the reader may see, each
    // in one visible title's spelling.
    let names = async |token: &str| -> Vec<String> {
        let (status, v) = request(&router, "GET", "/api/v1/genres", Some(token), None).await;
        assert_eq!(status, 200, "{v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|g| g["genre"].as_str().unwrap().to_ascii_lowercase())
            .collect()
    };
    assert_eq!(names(&viewer).await, ["crime", "drama"]);
    assert_eq!(names(&admin).await, ["crime", "drama", "horror"]);
    // A genre of only blanks is no filter.
    assert_eq!(titles(&viewer, "genre=%20%20").await.len(), 3);
    let (_, genres) = request(
        &router,
        "GET",
        &format!("/api/v1/genres?library={}", libraries[1]),
        Some(&viewer),
        None,
    )
    .await;
    assert_eq!(genres, json!([]));
    assert_eq!(
        request(
            &router,
            "GET",
            "/api/v1/genres?library=x",
            Some(&viewer),
            None
        )
        .await
        .0,
        400
    );
    // Parental limits hide rated titles from the counts as from the list.
    let viewer_id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let alpha = request(
        &router,
        "GET",
        "/api/v1/items?genre=Crime",
        Some(&admin),
        None,
    )
    .await
    .1[0]["id"]
        .as_i64()
        .unwrap();
    let (status, v) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{alpha}"),
        Some(&admin),
        Some(json!({"Title":"Alpha","Overview":"","OfficialRating":"Rated R"})),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{viewer_id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, genres) = request(&router, "GET", "/api/v1/genres", Some(&viewer), None).await;
    // Only Beta's spelling is left to show: a hidden title's spelling is not.
    assert_eq!(genres, json!([{"genre":"drama"}]));
    assert_eq!(titles(&viewer, "genre=Drama").await, ["Beta"]);
    // Blocking unrated titles hides Beta from both.
    let parental = async |body: Value| {
        let (status, _) = request(
            &router,
            "PUT",
            &format!("/api/v1/users/{viewer_id}/parental"),
            Some(&admin),
            Some(body),
        )
        .await;
        assert_eq!(status, 200);
    };
    parental(json!({"MaxAge":13,"BlockUnrated":true})).await;
    let (_, genres) = request(&router, "GET", "/api/v1/genres", Some(&viewer), None).await;
    assert_eq!(genres, json!([]));
    assert!(titles(&viewer, "genre=Drama").await.is_empty());
    // A label no age is known for follows the same rule in both.
    parental(json!({"MaxAge":13,"BlockUnrated":false})).await;
    let beta = titles(&admin, "genre=drama").await;
    assert_eq!(beta, ["Alpha", "Beta", "Gamma"]);
    let beta = request(&router, "GET", "/api/v1/items?q=Beta", Some(&admin), None)
        .await
        .1[0]["id"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PATCH",
        &format!("/api/v1/items/{beta}"),
        Some(&admin),
        Some(json!({"Title":"Beta","Overview":"","OfficialRating":"Unheard-of label"})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, genres) = request(&router, "GET", "/api/v1/genres", Some(&viewer), None).await;
    assert_eq!(
        genres.as_array().unwrap().is_empty(),
        titles(&viewer, "genre=Drama").await.is_empty(),
        "{genres}"
    );
    // A smart collection keeps the genre and years.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"Old drama","ItemIDs":[],"Rule":{"Genre":"drama","YearTo":2005}})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let list = v["id"].as_i64().unwrap();
    let (_, v) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{list}"),
        Some(&admin),
        None,
    )
    .await;
    let entries: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(entries, ["Alpha", "Gamma"], "{v}");
    for rule in [
        json!({"YearFrom":2005,"YearTo":2000}),
        json!({"YearFrom":1700}),
        json!({"Genre":"x".repeat(65)}),
    ] {
        let (status, _) = request(
            &router,
            "POST",
            "/api/v1/lists",
            Some(&admin),
            Some(json!({"Kind":"collection","Name":"Bad","ItemIDs":[],"Rule":rule})),
        )
        .await;
        assert_eq!(status, 400, "{rule}");
    }
    // A rescan follows the NFO; a broken NFO keeps what is stored, and one
    // removed leaves the name's year (none here) and no genres.
    std::fs::write(
        open.join("Beta.nfo"),
        "<movie><title>Beta</title><year>1980</year><genre>Comedy</genre></movie>",
    )
    .unwrap();
    std::fs::write(
        open.join("Alpha.nfo"),
        "<movie><title>Alpha</title><genre>Western",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(titles(&admin, "genre=Comedy&year_to=1985").await, ["Beta"]);
    assert_eq!(
        titles(&admin, "genre=Crime&year_from=2001&year_to=2001").await,
        ["Alpha"]
    );
    std::fs::remove_file(open.join("Beta.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert!(titles(&admin, "genre=Comedy").await.is_empty());
    let (_, rows) = request(&router, "GET", "/api/v1/items?q=Beta", Some(&admin), None).await;
    assert_eq!(rows[0]["year"], Value::Null, "{rows}");
    // A new title whose NFO cannot be read still has its name's year.
    std::fs::write(open.join("Old (1970).mkv"), b"film").unwrap();
    std::fs::write(
        open.join("Old (1970).nfo"),
        b"\xff\xfe<movie><year>1</year></movie>",
    )
    .unwrap();
    // Genres differing only outside ASCII case are both kept, and a rescan
    // of an unchanged NFO writes nothing.
    std::fs::write(open.join("Accents.mkv"), b"film").unwrap();
    std::fs::write(
        open.join("Accents.nfo"),
        "<movie><title>Accents</title><genre>Éb</genre><genre>éa</genre><genre>éb</genre></movie>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(
        titles(&admin, "year_from=1970&year_to=1970").await,
        ["Old (1970)"]
    );
    assert_eq!(titles(&admin, "genre=%C3%A9a").await, ["Accents"]);
    app.db
        .call(|c| {
            c.execute_batch(
                "CREATE TEMP TABLE genre_writes(n);
                 CREATE TEMP TRIGGER genre_deletes AFTER DELETE ON main.ovl_item_genres BEGIN INSERT INTO genre_writes VALUES(1); END;
                 CREATE TEMP TRIGGER genre_inserts AFTER INSERT ON main.ovl_item_genres BEGIN INSERT INTO genre_writes VALUES(1); END;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    scan_and_wait(&app).await;
    let writes = app
        .db
        .call(|c| {
            Ok(c.query_row("SELECT count(*) FROM genre_writes", [], |r| {
                r.get::<_, i64>(0)
            })?)
        })
        .await
        .unwrap();
    assert_eq!(writes, 0, "an unchanged rescan rewrote genres");
    app.shutdown().await;
}

#[tokio::test]
async fn a_music_nfo_removed_clears_its_genres() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let music = root.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(music.join("Song (2001).mp3"), b"not audio").unwrap();
    std::fs::write(
        music.join("Song (2001).nfo"),
        "<album><genre>Jazz</genre><year>1960</year></album>",
    )
    .unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Music","Path":music,"Kind":"music"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    scan_and_wait(&app).await;
    let genres = async || {
        request(&router, "GET", "/api/v1/genres", Some(&admin), None)
            .await
            .1
    };
    assert_eq!(genres().await, json!([{"genre":"Jazz"}]));
    let years = async || {
        app.db
            .call(|c| {
                Ok(
                    c.query_row("SELECT count(*) FROM ovl_item_details", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .await
            .unwrap()
    };
    assert_eq!(years().await, 1);
    std::fs::remove_file(music.join("Song (2001).nfo")).unwrap();
    scan_and_wait(&app).await;
    // No genres, and no year from a music file's name.
    assert_eq!(genres().await, json!([]));
    assert_eq!(years().await, 0);
    app.shutdown().await;
}

#[tokio::test]
async fn both_genre_list_plans_name_the_same_visible_genres() {
    let root = TempDir::new().unwrap();
    let (app, _router, _admin) = setup(&root).await;
    // Library 1: 5,000 of 5,100 files, so the list walks names.
    // Library 2: not granted. Some titles in library 1 are rated R.
    let (titles, names) = app
        .db
        .call(|c| {
            let tx = c.transaction()?;
            tx.execute("INSERT INTO libraries(id,name,path,kind) VALUES(1,'Big','/big','movie'),(2,'Other','/other','movie')", [])?;
            tx.execute("INSERT OR IGNORE INTO users(id,name,password,admin) VALUES(7,'reader','x',0),(8,'none','x',0)", [])?;
            tx.execute("INSERT INTO access(user_id,library_id) VALUES(7,1)", [])?;
            tx.execute("INSERT INTO ovl_parental(user_id,max_age,block_unrated) VALUES(7,13,0)", [])?;
            for n in 0..5100i64 {
                let library = if n < 5000 { 1 } else { 2 };
                tx.execute("INSERT INTO items(title) VALUES(?)", [format!("T{n}")])?;
                let item = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,0,0)",
                    rusqlite::params![item, library, format!("/x/{n}.mkv")],
                )?;
                // Common genres; "Secret" only in library 2; "Adult" only
                // on rated titles; "Mixed" on both; spellings differ.
                let genre = match n {
                    n if n >= 5000 => "Secret",
                    n if n % 100 == 1 => "Adult",
                    n if n % 100 == 2 => "MIXED",
                    n if n % 100 == 3 => "mixed",
                    n => ["Drama", "comedy", "Action"][(n % 3) as usize],
                };
                tx.execute("INSERT INTO ovl_item_genres(item_id,genre) VALUES(?,?)", rusqlite::params![item, genre])?;
                // Studios: the same names, so both lists must agree.
                tx.execute("INSERT INTO ovl_item_studios(item_id,studio) VALUES(?,?)", rusqlite::params![item, genre])?;
                if n % 100 == 1 || n % 100 == 2 {
                    tx.execute("INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')", [item])?;
                }
            }
            tx.commit()?;
            let reader = |id| {
                c.query_row(
                    "SELECT id,admin FROM users WHERE id=?",
                    [id],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
                )
            };
            let mut titles = vec![];
            let mut names = vec![];
            for (id, limit, library) in [(7, Some(13), None), (7, Some(13), Some(1)), (7, Some(13), Some(2)), (8, None, None), (1, None, None), (1, None, Some(2))] {
                let (id, admin) = reader(id).unwrap_or((id, id == 1));
                let user = ovl_server::auth::User::new(id, admin || id == 1, limit, false);
                let (found, plan) = ovl_server::api::genre_names(c, user, library)?;
                let [l, unknown, unrated, _] = user.rating_args();
                let by_title: Vec<String> = c
                    .prepare(ovl_server::api::GENRES_BY_TITLE_SQL)?
                    .query_map(rusqlite::params![library, user.admin, user.id, l, unknown, unrated, l], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                let by_name: Vec<String> = c
                    .prepare(ovl_server::api::GENRES_SQL)?
                    .query_map(rusqlite::params![library, user.admin, user.id, l, unknown, unrated, l], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                let fold = |v: &[String]| v.iter().map(|g| g.to_ascii_lowercase()).collect::<Vec<_>>();
                assert_eq!(fold(&by_title), fold(&by_name), "{id} {library:?}");
                assert_eq!(fold(&found), fold(&by_name), "{id} {library:?}");
                // Studios: the same answer from both of their plans, in the
                // same visible spelling, as the genres.
                let (studios, studio_plan) = ovl_server::api::facet_names(c, user, library, ovl_server::api::Facet::Studio)?;
                assert_eq!((&studios, studio_plan), (&found, plan), "{id} {library:?}");
                let (studio_names, studio_titles) = ovl_server::api::studio_plans();
                for sql in [studio_names, studio_titles] {
                    assert!(!sql.contains("genre"), "{sql}");
                    let direct: Vec<String> = c
                        .prepare(sql)?
                        .query_map(rusqlite::params![library, user.admin, user.id, l, unknown, unrated, l], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    assert_eq!(fold(&direct), fold(&by_name), "studios {id} {library:?}");
                }
                titles.push((id, library, plan, fold(&found)));
                // The reader's "Mixed" is the visible (unrated) spelling.
                if id == 7 && library != Some(2) {
                    assert!(by_title.contains(&"mixed".to_owned()) && by_name.contains(&"mixed".to_owned()), "{by_title:?} {by_name:?}");
                }
                names.push(plan);
            }
            Ok((titles, names))
        })
        .await
        .unwrap();
    let expect = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        titles[0].3,
        expect(&["action", "comedy", "drama", "mixed"]),
        "{titles:?}"
    );
    assert_eq!(titles[1].3, titles[0].3);
    assert!(titles[2].3.is_empty(), "{titles:?}");
    assert!(titles[3].3.is_empty(), "{titles:?}");
    assert_eq!(
        titles[4].3,
        expect(&["action", "adult", "comedy", "drama", "mixed", "secret"])
    );
    assert_eq!(titles[5].3, expect(&["secret"]));
    // Most of the files walks names; a small or no grant reads titles.
    assert_eq!(
        names,
        ["names", "names", "titles", "titles", "names", "titles"]
    );
    app.shutdown().await;
}

#[tokio::test]
async fn episodes_take_their_series_genres_from_tvshow_nfo() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    // A tvshow.nfo above the library root is not the library's.
    std::fs::write(
        root.path().join("tvshow.nfo"),
        "<tvshow><genre>Outside</genre></tvshow>",
    )
    .unwrap();
    let tv = root.path().join("tv");
    let season = tv.join("Show").join("Season 1");
    std::fs::create_dir_all(&season).unwrap();
    std::fs::write(
        tv.join("Show").join("tvshow.nfo"),
        "<tvshow><title>Show</title><genre>Sci-Fi / Drama</genre></tvshow>",
    )
    .unwrap();
    std::fs::write(season.join("Show.S01E01.mkv"), b"film").unwrap();
    std::fs::write(season.join("Show.S01E02.mkv"), b"film").unwrap();
    // An episode's own genres win.
    std::fs::write(
        season.join("Show.S01E02.nfo"),
        "<episodedetails><genre>Special</genre></episodedetails>",
    )
    .unwrap();
    std::fs::write(tv.join("Loose.S01E01.mkv"), b"film").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"TV","Path":tv,"Kind":"tv"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    scan_and_wait(&app).await;
    let titles = async |query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{query}"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, 200, "{v}");
        let mut t: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| format!("{} {}", i["series"].as_str().unwrap(), i["episode"]))
            .collect();
        t.sort();
        t
    };
    assert_eq!(titles("genre=sci-fi").await, ["Show 1"]);
    assert_eq!(titles("genre=Drama").await, ["Show 1"]);
    assert_eq!(titles("genre=Special").await, ["Show 2"]);
    assert!(titles("genre=Outside").await.is_empty());
    // A broken tvshow.nfo keeps what is stored; a removed one clears it.
    std::fs::write(tv.join("Show").join("tvshow.nfo"), "<tvshow><genre>Western").unwrap();
    scan_and_wait(&app).await;
    assert_eq!(titles("genre=Drama").await, ["Show 1"]);
    // A series file that cannot be read (here a symlink, which the anchored
    // open refuses) keeps the genres but not the episode's year: a changed
    // and then removed episode year still applies.
    let year = async || {
        let (_, v) = request(
            &router,
            "GET",
            "/api/v1/items?genre=Drama",
            Some(&admin),
            None,
        )
        .await;
        v[0]["year"].clone()
    };
    std::fs::write(
        root.path().join("real.nfo"),
        "<tvshow><genre>Western</genre></tvshow>",
    )
    .unwrap();
    std::fs::remove_file(tv.join("Show").join("tvshow.nfo")).unwrap();
    std::os::unix::fs::symlink(
        root.path().join("real.nfo"),
        tv.join("Show").join("tvshow.nfo"),
    )
    .unwrap();
    std::fs::write(
        season.join("Show.S01E01.nfo"),
        "<episodedetails><year>2019</year></episodedetails>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(titles("genre=Drama").await, ["Show 1"]);
    assert!(titles("genre=Western").await.is_empty());
    assert_eq!(year().await, 2019);
    std::fs::write(
        season.join("Show.S01E01.nfo"),
        "<episodedetails><year>2020</year></episodedetails>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(year().await, 2020);
    std::fs::remove_file(season.join("Show.S01E01.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert_eq!(year().await, Value::Null);
    std::fs::remove_file(tv.join("Show").join("tvshow.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert!(titles("genre=Drama").await.is_empty());
    assert_eq!(titles("genre=Special").await, ["Show 2"]);
    app.shutdown().await;
}

#[tokio::test]
async fn artist_images_come_from_the_artists_own_folder_under_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let music = std::fs::canonicalize(root.path()).unwrap().join("music");
    // Artist/Album/track with Artist/artist.jpg; Solo/track with only
    // folder.jpg; a compilation folder not named as its artist; a symlinked
    // image; a rated artist.
    for dir in [
        "Band/First",
        "Solo",
        "Compilations/Mix",
        "Linked/Album",
        "Rated/Album",
        "Self/Self",
        "Stale/Album",
    ] {
        std::fs::create_dir_all(music.join(dir)).unwrap();
    }
    std::fs::write(music.join("Band/artist.jpg"), b"band-image").unwrap();
    std::fs::write(music.join("Band/folder.jpg"), b"band-folder").unwrap();
    std::fs::write(music.join("Solo/folder.jpg"), b"solo-folder").unwrap();
    std::fs::write(music.join("Compilations/folder.jpg"), b"compilation").unwrap();
    std::fs::write(music.join("Rated/artist.jpg"), b"rated-image").unwrap();
    std::fs::write(root.path().join("outside.jpg"), b"outside").unwrap();
    std::os::unix::fs::symlink(
        root.path().join("outside.jpg"),
        music.join("Linked/artist.jpg"),
    )
    .unwrap();
    std::fs::write(music.join("artist.jpg"), b"root-image").unwrap();
    // Self-titled album: the artist's image, not the album's cover.
    std::fs::write(music.join("Self/folder.jpg"), b"self-artist").unwrap();
    std::fs::write(music.join("Self/Self/folder.jpg"), b"self-album").unwrap();
    std::fs::write(music.join("Stale/artist.jpg"), b"stale-image").unwrap();
    // An artist folder that is a link out of the library.
    std::fs::create_dir_all(root.path().join("elsewhere/Album")).unwrap();
    std::fs::write(root.path().join("elsewhere/artist.jpg"), b"elsewhere").unwrap();
    std::os::unix::fs::symlink(root.path().join("elsewhere"), music.join("Away")).unwrap();
    let tracks = [
        ("Band/First/01.mp3", "Band"),
        ("Solo/01.mp3", "Solo"),
        ("Compilations/Mix/01.mp3", "Guest"),
        ("Linked/Album/01.mp3", "Linked"),
        ("Rated/Album/01.mp3", "Rated"),
        ("Loose.mp3", "music"),
        ("Self/Self/01.mp3", "Self"),
        ("Away/Album/01.mp3", "Away"),
        ("Stale/Album/01.mp3", "Stale"),
    ];
    let music_path = music.to_string_lossy().into_owned();
    let above = music.parent().unwrap().to_string_lossy().into_owned();
    let paths: Vec<(String, String)> = tracks
        .iter()
        .map(|(p, a)| {
            (
                music.join(p).to_string_lossy().into_owned(),
                (*a).to_owned(),
            )
        })
        .collect();
    app.db
        .call(move |c| {
            c.execute("INSERT INTO libraries(id,name,path,kind) VALUES(40,'Music',?,'movie')", [&music_path])?;
            c.execute("INSERT INTO ovl_music_libraries(library_id) VALUES(40)", [])?;
            // Not a music library, over the folder above, with a fresh tag
            // of its own: only the music library check refuses it.
            c.execute("INSERT INTO libraries(id,name,path,kind) VALUES(41,'Films',?,'movie')", [&above])?;
            c.execute("INSERT INTO items(title) VALUES('t')", [])?;
            let item = c.last_insert_rowid();
            c.execute(
                "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,41,?,1,1)",
                rusqlite::params![item, format!("{music_path}/Band/First/02.mp3")],
            )?;
            c.execute(
                "INSERT INTO ovl_music_tags(file_id,mtime,size,title,artist,album,disc,track) VALUES(?,1,1,'t','Band','a',1,1)",
                [c.last_insert_rowid()],
            )?;
            for (path, artist) in &paths {
                c.execute("INSERT INTO items(title) VALUES('t')", [])?;
                let item = c.last_insert_rowid();
                c.execute("INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,40,?,1,1)", rusqlite::params![item, path])?;
                let file = c.last_insert_rowid();
                c.execute(
                    "INSERT INTO ovl_music_tags(file_id,mtime,size,title,artist,album,disc,track) VALUES(?,1,1,'t',?,'a',1,1)",
                    rusqlite::params![file, artist],
                )?;
                if artist == "Stale" {
                    c.execute("UPDATE media_files SET mtime=2 WHERE id=?", [file])?;
                }
                if artist == "Rated" {
                    c.execute("INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,'R',17,'manual')", [item])?;
                }
            }
            Ok(())
        })
        .await
        .unwrap();
    let image = async |token: &str, query: &str| {
        request(
            &router,
            "GET",
            &format!("/api/v1/music/artists/image?{query}"),
            Some(token),
            None,
        )
        .await
    };
    assert_eq!(
        image(&admin, "library=40&artist=Band").await,
        (StatusCode::OK, json!({"text":"band-image"}))
    );
    // The artist is the tag exactly; only the folder ignores case.
    assert_eq!(
        image(&admin, "library=40&artist=band").await.0,
        404,
        "tags are matched exactly"
    );
    assert_eq!(
        image(&admin, "library=40&artist=Solo").await,
        (StatusCode::OK, json!({"text":"solo-folder"}))
    );
    // Not the artist's folder, a symlink, or the library's own folder.
    assert_eq!(image(&admin, "library=40&artist=Guest").await.0, 404);
    assert_eq!(image(&admin, "library=40&artist=Linked").await.0, 404);
    assert_eq!(image(&admin, "library=40&artist=music").await.0, 404);
    assert_eq!(image(&admin, "library=40&artist=Nobody").await.0, 404);
    assert_eq!(
        image(&admin, "library=40&artist=Self").await.1,
        json!({"text":"self-artist"})
    );
    assert_eq!(
        image(&admin, "library=40&artist=Away").await.0,
        404,
        "linked artist folder"
    );
    assert_eq!(
        image(&admin, "library=40&artist=Stale").await.0,
        404,
        "tags older than the file"
    );
    assert_eq!(
        image(&admin, "library=41&artist=Band").await.0,
        404,
        "not a music library"
    );
    for query in [
        "library=40&artist=",
        "library=x&artist=Band",
        "artist=Band",
        "library=40&artist=Band&extra=1",
    ] {
        assert_eq!(image(&admin, query).await.0, 400, "{query}");
    }
    // Readers: no grant, then a grant with a parental limit.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"listener","Password":"test-password-123","Libraries":[]})),
    )
    .await;
    assert_eq!(status, 201);
    let listener = account(&router, "listener").await;
    assert_eq!(image(&listener, "library=40&artist=Band").await.0, 404);
    let id = request(&router, "GET", "/api/v1/me", Some(&listener), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    for (path, body) in [
        (
            format!("/api/v1/users/{id}/access"),
            json!({"Libraries":[40]}),
        ),
        (
            format!("/api/v1/users/{id}/parental"),
            json!({"MaxAge":13,"BlockUnrated":false}),
        ),
    ] {
        assert_eq!(
            request(&router, "PUT", &path, Some(&admin), Some(body))
                .await
                .0,
            200
        );
    }
    assert_eq!(
        image(&listener, "library=40&artist=Band").await,
        (StatusCode::OK, json!({"text":"band-image"}))
    );
    assert_eq!(image(&listener, "library=40&artist=Rated").await.0, 404);
    assert_eq!(
        image(&admin, "library=40&artist=Rated").await.1,
        json!({"text":"rated-image"})
    );
    app.shutdown().await;
}

#[tokio::test]
async fn studios_come_from_nfos_follow_access_and_series() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let films = root.path().join("films");
    let hidden = root.path().join("hidden");
    std::fs::create_dir_all(&films).unwrap();
    std::fs::create_dir_all(&hidden).unwrap();
    for (dir, name, nfo) in [
        (
            &films,
            "Alpha",
            "<movie><title>Alpha</title><studio>Acme Pictures / Bright</studio></movie>",
        ),
        (
            &films,
            "Beta",
            "<movie><title>Beta</title><studio>acme pictures</studio><mpaa>R</mpaa></movie>",
        ),
        (&films, "Gamma", "<movie><title>Gamma</title></movie>"),
        (
            &hidden,
            "Delta",
            "<movie><title>Delta</title><studio>Secret Studio</studio></movie>",
        ),
    ] {
        std::fs::write(dir.join(format!("{name}.mkv")), b"film").unwrap();
        std::fs::write(dir.join(format!("{name}.nfo")), nfo).unwrap();
    }
    // A series: the show names a studio; one episode its own genre only,
    // another its own studio.
    let tv = root.path().join("tv");
    let season = tv.join("Show").join("Season 1");
    std::fs::create_dir_all(&season).unwrap();
    std::fs::write(
        tv.join("Show").join("tvshow.nfo"),
        "<tvshow><studio>Network</studio><genre>Drama</genre></tvshow>",
    )
    .unwrap();
    std::fs::write(season.join("Show.S01E01.mkv"), b"film").unwrap();
    std::fs::write(
        season.join("Show.S01E01.nfo"),
        "<episodedetails><genre>Pilot</genre></episodedetails>",
    )
    .unwrap();
    std::fs::write(season.join("Show.S01E02.mkv"), b"film").unwrap();
    std::fs::write(
        season.join("Show.S01E02.nfo"),
        "<episodedetails><studio>Guest Co</studio></episodedetails>",
    )
    .unwrap();
    let mut ids = Vec::new();
    for (name, path, kind) in [
        ("Films", &films, "movie"),
        ("Hidden", &hidden, "movie"),
        ("TV", &tv, "tv"),
    ] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":kind})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let names = async |token: &str, query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{query}"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{v}");
        let mut t: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| match i["series"].as_str().unwrap() {
                "" => i["title"].as_str().unwrap().to_owned(),
                series => format!("{series} {}", i["episode"]),
            })
            .collect();
        t.sort();
        t
    };
    let studios = async |token: &str, query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/studios{query}"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s["studio"].as_str().unwrap().to_lowercase())
            .collect()
    };
    assert_eq!(
        names(&admin, "studio=ACME%20pictures").await,
        ["Alpha", "Beta"]
    );
    assert_eq!(names(&admin, "studio=Bright").await, ["Alpha"]);
    // Episodes take the series' studio unless they name their own, and
    // take its genre the same way, each list on its own.
    assert_eq!(names(&admin, "studio=Network").await, ["Show 1"]);
    assert_eq!(names(&admin, "studio=Guest%20Co").await, ["Show 2"]);
    assert_eq!(names(&admin, "genre=Pilot").await, ["Show 1"]);
    assert_eq!(names(&admin, "genre=Drama").await, ["Show 2"]);
    assert_eq!(
        studios(&admin, "").await,
        [
            "acme pictures",
            "bright",
            "guest co",
            "network",
            "secret studio"
        ]
    );
    assert_eq!(
        studios(&admin, &format!("?library={}", ids[0])).await,
        ["acme pictures", "bright"]
    );
    for bad in [
        "studio=".to_owned() + &"x".repeat(65),
        "studio=a%07".to_owned(),
    ] {
        let (status, _) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{bad}"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, 400, "{bad}");
    }
    let (status, _) = request(
        &router,
        "GET",
        "/api/v1/studios?library=x",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 400);
    // A reader with the films library only, under a parental limit that
    // hides Beta: Acme stays (Alpha), the hidden library's studio does not.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let id = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{id}/parental"),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(studios(&viewer, "").await, ["acme pictures", "bright"]);
    assert_eq!(names(&viewer, "studio=acme%20pictures").await, ["Alpha"]);
    assert!(names(&viewer, "studio=Secret%20Studio").await.is_empty());
    assert!(
        studios(&viewer, &format!("?library={}", ids[1]))
            .await
            .is_empty()
    );
    // A smart collection keeps the studio.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(json!({"Kind":"collection","Name":"Acme","ItemIDs":[],"Rule":{"Studio":"acme pictures"}})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let (_, v) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{}", v["id"]),
        Some(&admin),
        None,
    )
    .await;
    let entries: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(entries, ["Alpha", "Beta"], "{v}");
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/lists",
        Some(&admin),
        Some(
            json!({"Kind":"collection","Name":"Bad","ItemIDs":[],"Rule":{"Studio":"x".repeat(65)}}),
        ),
    )
    .await;
    assert_eq!(status, 400);
    // An unreadable tvshow.nfo keeps the studio episode 1 took from it,
    // while its own NFO's genre change still applies.
    std::fs::write(tv.join("Show").join("tvshow.nfo"), "<tvshow><studio>Broken").unwrap();
    std::fs::write(
        season.join("Show.S01E01.nfo"),
        "<episodedetails><genre>Finale</genre></episodedetails>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(names(&admin, "studio=Network").await, ["Show 1"]);
    assert_eq!(names(&admin, "genre=Finale").await, ["Show 1"]);
    // A removed tvshow.nfo clears what episode 1 took from it.
    std::fs::remove_file(tv.join("Show").join("tvshow.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert!(names(&admin, "studio=Network").await.is_empty());
    assert_eq!(names(&admin, "studio=Guest%20Co").await, ["Show 2"]);
    // A removed NFO clears the film's studios.
    std::fs::remove_file(films.join("Alpha.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert_eq!(names(&admin, "studio=Bright").await, Vec::<String>::new());
    app.shutdown().await;
}

#[tokio::test]
async fn cast_and_crew_come_from_nfos_under_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let films = root.path().join("films");
    let hidden = root.path().join("hidden");
    std::fs::create_dir_all(&films).unwrap();
    std::fs::create_dir_all(&hidden).unwrap();
    for (dir, name, nfo) in [
        (
            &films,
            "Alpha",
            "<movie><title>Alpha</title><actor><name>Ann Lee</name><role>Hero</role></actor><actor><name>Bo Kim</name></actor><director>Dee Rector</director><credits>Wri Ter</credits></movie>",
        ),
        (
            &films,
            "Beta",
            "<movie><title>Beta</title><mpaa>R</mpaa><actor><name>ann lee</name><role>Villain</role></actor></movie>",
        ),
        (&films, "Gamma", "<movie><title>Gamma</title></movie>"),
        (
            &hidden,
            "Delta",
            "<movie><title>Delta</title><actor><name>Ann Lee</name></actor></movie>",
        ),
    ] {
        std::fs::write(dir.join(format!("{name}.mkv")), b"film").unwrap();
        std::fs::write(dir.join(format!("{name}.nfo")), nfo).unwrap();
    }
    let mut ids = Vec::new();
    for (name, path) in [("Films", &films), ("Hidden", &hidden)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let titles = async |token: &str, query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?{query}"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{v}");
        let mut t: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_owned())
            .collect();
        t.sort();
        t
    };
    let id_of = async |title: &str| -> i64 {
        let (_, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?q={title}"),
            Some(&admin),
            None,
        )
        .await;
        v.as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (alpha, beta, gamma, delta) = (
        id_of("Alpha").await,
        id_of("Beta").await,
        id_of("Gamma").await,
        id_of("Delta").await,
    );
    let people = async |token: &str, id: i64| {
        request(
            &router,
            "GET",
            &format!("/api/v1/items/{id}/people"),
            Some(token),
            None,
        )
        .await
    };
    assert_eq!(
        people(&admin, alpha).await,
        (
            StatusCode::OK,
            json!([
                {"kind":"actor","name":"Ann Lee","role":"Hero"},
                {"kind":"actor","name":"Bo Kim","role":""},
                {"kind":"director","name":"Dee Rector","role":""},
                {"kind":"writer","name":"Wri Ter","role":""},
            ])
        )
    );
    assert_eq!(people(&admin, gamma).await, (StatusCode::OK, json!([])));
    assert_eq!(people(&admin, 999_999).await.0, 404);
    // The filter matches any kind, ignoring ASCII case.
    assert_eq!(
        titles(&admin, "person=ANN%20LEE").await,
        ["Alpha", "Beta", "Delta"]
    );
    assert_eq!(titles(&admin, "person=Dee%20Rector").await, ["Alpha"]);
    assert_eq!(
        titles(&admin, &format!("person=Ann%20Lee&library={}", ids[0])).await,
        ["Alpha", "Beta"]
    );
    for bad in [
        "person=".to_owned() + &"x".repeat(129),
        "person=a%07".to_owned(),
    ] {
        assert_eq!(
            request(
                &router,
                "GET",
                &format!("/api/v1/items?{bad}"),
                Some(&admin),
                None
            )
            .await
            .0,
            400,
            "{bad}"
        );
    }
    // A reader with the films library only, limited to age 13: Beta (R)
    // and Delta (other library) are neither listed nor their people shown.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let me = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{me}/parental"),
            Some(&admin),
            Some(json!({"MaxAge":13,"BlockUnrated":false}))
        )
        .await
        .0,
        200
    );
    assert_eq!(titles(&viewer, "person=Ann%20Lee").await, ["Alpha"]);
    assert_eq!(people(&viewer, alpha).await.0, 200);
    assert_eq!(people(&viewer, beta).await.0, 404);
    assert_eq!(people(&viewer, delta).await.0, 404);
    // A smart collection keeps the person; an overlong one is refused.
    let (status, v) = request(&router, "POST", "/api/v1/lists", Some(&admin), Some(json!({"Kind":"collection","Name":"Ann","ItemIDs":[],"Rule":{"Person":"ann lee","Library":ids[0]}}))).await;
    assert_eq!(status, 201, "{v}");
    let (_, v) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{}", v["id"]),
        Some(&admin),
        None,
    )
    .await;
    let entries: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(entries, ["Alpha", "Beta"], "{v}");
    let (status, _) = request(&router, "POST", "/api/v1/lists", Some(&admin), Some(json!({"Kind":"collection","Name":"Bad","ItemIDs":[],"Rule":{"Person":"x".repeat(129)}}))).await;
    assert_eq!(status, 400);
    // An unchanged rescan writes no people.
    app.db
        .call(|c| {
            c.execute_batch(
                "CREATE TEMP TABLE people_writes(n);
                 CREATE TEMP TRIGGER people_deletes AFTER DELETE ON main.ovl_item_people BEGIN INSERT INTO people_writes VALUES(1); END;
                 CREATE TEMP TRIGGER people_inserts AFTER INSERT ON main.ovl_item_people BEGIN INSERT INTO people_writes VALUES(1); END;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    scan_and_wait(&app).await;
    let writes = app
        .db
        .call(|c| {
            Ok(c.query_row("SELECT count(*) FROM people_writes", [], |r| {
                r.get::<_, i64>(0)
            })?)
        })
        .await
        .unwrap();
    assert_eq!(writes, 0, "an unchanged rescan rewrote people");
    // A change of case alone, or of a role alone, is kept.
    for (nfo, expected) in [
        (
            "<movie><title>Alpha</title><actor><name>ANN LEE</name><role>Hero</role></actor></movie>",
            json!([{"kind":"actor","name":"ANN LEE","role":"Hero"}]),
        ),
        (
            "<movie><title>Alpha</title><actor><name>ANN LEE</name><role>Antihero</role></actor></movie>",
            json!([{"kind":"actor","name":"ANN LEE","role":"Antihero"}]),
        ),
    ] {
        std::fs::write(films.join("Alpha.nfo"), nfo).unwrap();
        scan_and_wait(&app).await;
        assert_eq!(people(&admin, alpha).await.1, expected);
    }
    // The count above was a real check: the changes were seen as writes.
    let writes = app
        .db
        .call(|c| {
            Ok(c.query_row("SELECT count(*) FROM people_writes", [], |r| {
                r.get::<_, i64>(0)
            })?)
        })
        .await
        .unwrap();
    assert!(writes > 0, "changed people were not counted");
    // A rescan follows the NFO's order and changes; broken XML keeps what
    // is stored; a removed NFO clears.
    std::fs::write(
        films.join("Alpha.nfo"),
        "<movie><title>Alpha</title><actor><name>Bo Kim</name><role>Lead</role></actor><actor><name>Ann Lee</name></actor></movie>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(
        people(&admin, alpha).await.1,
        json!([{"kind":"actor","name":"Bo Kim","role":"Lead"},{"kind":"actor","name":"Ann Lee","role":""}])
    );
    std::fs::write(
        films.join("Alpha.nfo"),
        "<movie><title>Alpha</title><actor><name>Cut",
    )
    .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(people(&admin, alpha).await.1.as_array().unwrap().len(), 2);
    std::fs::remove_file(films.join("Alpha.nfo")).unwrap();
    scan_and_wait(&app).await;
    assert_eq!(people(&admin, alpha).await.1, json!([]));
    assert!(titles(&admin, "person=Bo%20Kim").await.is_empty());
    app.shutdown().await;
}

#[tokio::test]
async fn libraries_can_leave_scheduled_scans_and_be_scanned_alone() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let (a, b) = (root.path().join("a"), root.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let mut ids = Vec::new();
    for (name, path) in [("A", &a), ("B", &b)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    let wait = async || {
        tokio::time::timeout(Duration::from_secs(30), async {
            while app.scans.available_permits() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    };
    let titles = async || -> Vec<String> {
        let (_, v) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
        let mut t: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_owned())
            .collect();
        t.sort();
        t
    };
    let scheduled = async || -> Vec<bool> {
        let (_, v) = request(&router, "GET", "/api/v1/libraries", Some(&admin), None).await;
        v.as_array()
            .unwrap()
            .iter()
            .map(|l| l["scheduled"].as_bool().unwrap())
            .collect()
    };
    assert_eq!(scheduled().await, [true, true]);
    let (status, v) = request(
        &router,
        "PUT",
        &format!("/api/v1/libraries/{}/schedule", ids[1]),
        Some(&admin),
        Some(json!({"Scheduled":false})),
    )
    .await;
    assert_eq!((status, v), (StatusCode::OK, json!({"scheduled":false})));
    assert_eq!(scheduled().await, [true, false]);
    std::fs::write(a.join("Alpha.mkv"), b"film").unwrap();
    std::fs::write(b.join("Beta.mkv"), b"film").unwrap();
    // A scheduled scan leaves B alone.
    ovl_server::scan::start_scope(app.clone(), ovl_server::scan::Scope::Scheduled)
        .await
        .unwrap();
    wait().await;
    assert_eq!(titles().await, ["Alpha"]);
    // Scanning B alone finds its file; A's new file waits.
    std::fs::write(a.join("Gamma.mkv"), b"film").unwrap();
    let (status, _) = request(
        &router,
        "POST",
        &format!("/api/v1/libraries/{}/scan", ids[1]),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 202);
    wait().await;
    assert_eq!(titles().await, ["Alpha", "Beta"]);
    // A scan of every library still covers B, and back in schedule it is
    // scanned with the rest.
    std::fs::write(b.join("Delta.mkv"), b"film").unwrap();
    scan_and_wait(&app).await;
    assert_eq!(titles().await, ["Alpha", "Beta", "Delta", "Gamma"]);
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/libraries/{}/schedule", ids[1]),
            Some(&admin),
            Some(json!({"Scheduled":true}))
        )
        .await
        .0,
        200
    );
    std::fs::write(b.join("Epsilon.mkv"), b"film").unwrap();
    ovl_server::scan::start_scope(app.clone(), ovl_server::scan::Scope::Scheduled)
        .await
        .unwrap();
    wait().await;
    assert_eq!(
        titles().await,
        ["Alpha", "Beta", "Delta", "Epsilon", "Gamma"]
    );
    // A scan of one library, or of all, clears that library's owed mark.
    app.scan_owed.lock().unwrap().extend([ids[0], ids[1]]);
    assert_eq!(
        request(
            &router,
            "POST",
            &format!("/api/v1/libraries/{}/scan", ids[1]),
            Some(&admin),
            None
        )
        .await
        .0,
        202
    );
    wait().await;
    assert_eq!(
        app.scan_owed
            .lock()
            .unwrap()
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [ids[0]]
    );
    scan_and_wait(&app).await;
    assert!(app.scan_owed.lock().unwrap().is_empty());
    // Unknown libraries, bad bodies, and readers are refused.
    assert_eq!(
        request(
            &router,
            "POST",
            "/api/v1/libraries/999/scan",
            Some(&admin),
            None
        )
        .await
        .0,
        404
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            "/api/v1/libraries/999/schedule",
            Some(&admin),
            Some(json!({"Scheduled":false}))
        )
        .await
        .0,
        404
    );
    for body in [
        json!({}),
        json!({"Scheduled":"no"}),
        json!({"Scheduled":true,"Extra":1}),
    ] {
        assert_eq!(
            request(
                &router,
                "PUT",
                &format!("/api/v1/libraries/{}/schedule", ids[0]),
                Some(&admin),
                Some(body.clone())
            )
            .await
            .0,
            400,
            "{body}"
        );
    }
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    assert_eq!(
        request(
            &router,
            "POST",
            &format!("/api/v1/libraries/{}/scan", ids[0]),
            Some(&viewer),
            None
        )
        .await
        .0,
        403
    );
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/libraries/{}/schedule", ids[0]),
            Some(&viewer),
            Some(json!({"Scheduled":false}))
        )
        .await
        .0,
        403
    );
    // While a scan runs, another is refused.
    let permit = app.scans.clone().try_acquire_owned().unwrap();
    assert_eq!(
        request(
            &router,
            "POST",
            &format!("/api/v1/libraries/{}/scan", ids[0]),
            Some(&admin),
            None
        )
        .await
        .0,
        409
    );
    drop(permit);
    app.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn person_images_come_from_the_titles_actors_folder_under_access() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let films = root.path().join("films");
    let other = root.path().join("other");
    // Its own library, so no real `.actors` above it is found instead.
    let linked_lib = root.path().join("linked");
    let linked = linked_lib.join("Linked");
    let season = films.join("Series").join("Season 1");
    for dir in [&films, &other, &linked, &season] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let films = std::fs::canonicalize(&films).unwrap();
    let other = std::fs::canonicalize(&other).unwrap();
    let linked_lib = std::fs::canonicalize(&linked_lib).unwrap();
    let linked = linked_lib.join("Linked");
    let season = films.join("Series").join("Season 1");
    for (dir, name, nfo) in [
        (
            &films,
            "Alpha",
            "<movie><title>Alpha</title><actor><name>Ann Lee</name></actor><actor><name>Bo Kim</name></actor><actor><name>Cy Link</name></actor><actor><name>AC/DC</name></actor></movie>",
        ),
        (
            &films,
            "Beta",
            "<movie><title>Beta</title><mpaa>R</mpaa><actor><name>Ann Lee</name></actor></movie>",
        ),
        (
            &linked,
            "Gamma",
            "<movie><title>Gamma</title><actor><name>Ann Lee</name></actor></movie>",
        ),
        (
            &other,
            "Delta",
            "<movie><title>Delta</title><actor><name>Ann Lee</name></actor></movie>",
        ),
        (
            &season,
            "Epsilon",
            "<movie><title>Epsilon</title><actor><name>Ann Lee</name></actor></movie>",
        ),
    ] {
        std::fs::write(dir.join(format!("{name}.mkv")), b"film").unwrap();
        std::fs::write(dir.join(format!("{name}.nfo")), nfo).unwrap();
    }
    let actors = films.join(".actors");
    std::fs::create_dir_all(&actors).unwrap();
    std::fs::write(actors.join("Ann_Lee.jpg"), b"ann").unwrap();
    // A symlinked image, and an image the slash name would reach.
    let outside = root.path().join("outside.jpg");
    std::fs::write(&outside, b"outside").unwrap();
    std::os::unix::fs::symlink(&outside, actors.join("Cy_Link.jpg")).unwrap();
    std::fs::create_dir_all(actors.join("AC")).unwrap();
    std::fs::write(actors.join("AC").join("DC.jpg"), b"slash").unwrap();
    // A whole `.actors` folder that is a symlink.
    std::os::unix::fs::symlink(&actors, linked.join(".actors")).unwrap();
    std::fs::create_dir_all(other.join(".actors")).unwrap();
    std::fs::write(other.join(".actors").join("Ann_Lee.jpg"), b"other").unwrap();
    // A series' `.actors`, two folders above its episode, nearer than the
    // library root's.
    std::fs::create_dir_all(films.join("Series").join(".actors")).unwrap();
    std::fs::write(
        films.join("Series").join(".actors").join("Ann_Lee.jpg"),
        b"series",
    )
    .unwrap();
    // Images just above the library roots, which must never be served.
    let above = root.path().join(".actors");
    std::fs::create_dir_all(&above).unwrap();
    for name in ["Ann_Lee.jpg", "Bo_Kim.jpg"] {
        std::fs::write(above.join(name), b"above-root").unwrap();
    }
    // A refused (symlinked) season `.actors` is skipped for the series'.
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("Ann_Lee.jpg"), b"elsewhere").unwrap();
    std::os::unix::fs::symlink(&elsewhere, season.join(".actors")).unwrap();
    let mut ids = Vec::new();
    for (name, path) in [
        ("Films", &films),
        ("Other", &other),
        ("Linked", &linked_lib),
    ] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"movie"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let id_of = async |title: &str| -> i64 {
        let (_, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?q={title}"),
            Some(&admin),
            None,
        )
        .await;
        v.as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (alpha, beta, gamma, delta) = (
        id_of("Alpha").await,
        id_of("Beta").await,
        id_of("Gamma").await,
        id_of("Delta").await,
    );
    let image = async |token: &str, id: i64, position: i64| {
        request(
            &router,
            "GET",
            &format!("/api/v1/items/{id}/people/{position}/image"),
            Some(token),
            None,
        )
        .await
    };
    // Pin the positions the cases below rely on, "AC/DC" included.
    let (_, people) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{alpha}/people"),
        Some(&admin),
        None,
    )
    .await;
    let names: Vec<&str> = people
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Ann Lee", "Bo Kim", "Cy Link", "AC/DC"]);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/items/{alpha}/people/0/image"))
                .header("Authorization", format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    assert_eq!(
        image(&admin, alpha, 0).await,
        (StatusCode::OK, json!({"text":"ann"}))
    );
    // No image, a symlink, a name with a slash, a position past the list,
    // and a symlinked folder are all not found.
    for (id, position) in [
        (alpha, 1),
        (alpha, 2),
        (alpha, 3),
        (alpha, 4),
        (gamma, 0),
        (999_999, 0),
    ] {
        assert_eq!(image(&admin, id, position).await.0, 404, "{id}/{position}");
    }
    assert_eq!(
        image(&admin, delta, 0).await,
        (StatusCode::OK, json!({"text":"other"}))
    );
    // An episode two folders down takes the series' image, the nearest.
    let epsilon = id_of("Epsilon").await;
    assert_eq!(
        image(&admin, epsilon, 0).await,
        (StatusCode::OK, json!({"text":"series"}))
    );
    // A reader with the films library, limited to age 13, sees Alpha's
    // images only: not Beta's (R) or Delta's (another library).
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201);
    let viewer = account(&router, "viewer").await;
    let me = request(&router, "GET", "/api/v1/me", Some(&viewer), None)
        .await
        .1["ID"]
        .as_i64()
        .unwrap();
    assert_eq!(
        request(
            &router,
            "PUT",
            &format!("/api/v1/users/{me}/parental"),
            Some(&admin),
            Some(json!({"MaxAge":13,"BlockUnrated":false}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        image(&viewer, alpha, 0).await,
        (StatusCode::OK, json!({"text":"ann"}))
    );
    assert_eq!(image(&admin, beta, 0).await.0, 200);
    assert_eq!(image(&viewer, beta, 0).await.0, 404);
    assert_eq!(image(&viewer, delta, 0).await.0, 404);
    app.shutdown().await;
}

#[tokio::test]
async fn lists_can_be_shared_with_chosen_accounts_only() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("films");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("Alpha.mkv"), b"film").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Films","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let films = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let alpha = items[0]["id"].as_i64().unwrap();
    let mut tokens = Vec::new();
    for name in ["owner", "friend", "other"] {
        let (status, _) = request(
            &router,
            "POST",
            "/api/v1/users",
            Some(&admin),
            Some(json!({"Name":name,"Password":"test-password-123","Libraries":[films]})),
        )
        .await;
        assert_eq!(status, 201);
        tokens.push(account(&router, name).await);
    }
    let (owner, friend, other) = (&tokens[0], &tokens[1], &tokens[2]);
    let (status, v) = request(&router, "POST", "/api/v1/lists", Some(owner), Some(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Shared":true,"SharedWith":["friend"]}))).await;
    assert_eq!(status, 201, "{v}");
    let list = v["id"].as_i64().unwrap();
    let names = async |token: &str| -> Vec<String> {
        let (_, v) = request(&router, "GET", "/api/v1/lists", Some(token), None).await;
        v.as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let open = async |token: &str| {
        request(
            &router,
            "GET",
            &format!("/api/v1/lists/{list}"),
            Some(token),
            None,
        )
        .await
    };
    // The named account and the owner read it; nobody else, admins included.
    assert_eq!(names(friend).await, ["Picks"]);
    assert!(names(other).await.is_empty());
    assert!(names(&admin).await.is_empty());
    let (status, v) = open(friend).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        (v["shared"].clone(), v["mine"].clone(), v["owner"].clone()),
        (json!(true), json!(false), json!("owner"))
    );
    assert_eq!(
        v["shared_with"],
        json!([]),
        "readers do not see who else may read it"
    );
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert_eq!(open(other).await.0, 404);
    assert_eq!(open(&admin).await.0, 404);
    let (_, v) = open(owner).await;
    assert_eq!(v["shared_with"], json!(["friend"]));
    // An older build sees no share-with-everyone row, so keeps it private.
    let everyone: i64 = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT count(*) FROM ovl_list_shares WHERE list_id=?",
                [list],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(everyone, 0);
    // A save that does not name readers (a reorder) keeps them.
    let save = async |body: Value| {
        request(
            &router,
            "PUT",
            &format!("/api/v1/lists/{list}"),
            Some(owner),
            Some(body),
        )
        .await
    };
    let (status, v) = save(
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":1,"Shared":true}),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    assert!(names(other).await.is_empty());
    assert_eq!(names(friend).await, ["Picks"]);
    // Bad sharing is refused and changes nothing.
    for body in [
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":["nobody"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":["owner"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":false,"SharedWith":["friend"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":["friend","friend"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":[""]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":vec!["x"; 51]}),
        json!({"Kind":"queue","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":["friend"]}),
    ] {
        assert_eq!(save(body.clone()).await.0, 400, "{body}");
    }
    assert_eq!(open(owner).await.1["shared_with"], json!(["friend"]));
    assert_eq!(
        open(owner).await.1["revision"],
        2,
        "a refused save changed the list"
    );
    // An empty list of names shares it with every account.
    assert_eq!(save(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":[]})).await.0, 200);
    assert_eq!(names(other).await, ["Picks"]);
    assert_eq!(open(owner).await.1["shared_with"], json!([]));
    // Back to one account, then unshared: nobody but the owner.
    assert_eq!(save(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":3,"Shared":true,"SharedWith":["other"]})).await.0, 200);
    assert!(names(friend).await.is_empty());
    assert_eq!(names(other).await, ["Picks"]);
    assert_eq!(
        save(
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":4,"Shared":false})
        )
        .await
        .0,
        200
    );
    assert!(names(other).await.is_empty());
    assert_eq!(open(other).await.0, 404);
    // A removed account leaves the list.
    assert_eq!(save(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":5,"Shared":true,"SharedWith":["friend","other"]})).await.0, 200);
    app.db
        .call(|c| {
            c.execute("DELETE FROM users WHERE name='friend'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(open(owner).await.1["shared_with"], json!(["other"]));
    let revision = || async { open(owner).await.1["revision"].as_i64().unwrap() };
    // Its sole reader gone, a save that names no readers (a stale page's
    // reorder) keeps the list from every account.
    let (status, _) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"third","Password":"test-password-123","Libraries":[films]})),
    )
    .await;
    assert_eq!(status, 201);
    let third = account(&router, "third").await;
    app.db
        .call(|c| {
            c.execute("DELETE FROM users WHERE name='other'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(open(owner).await.1["shared"], json!(false));
    let r = revision().await;
    assert_eq!(
        save(
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true})
        )
        .await
        .0,
        200
    );
    assert!(
        names(&third).await.is_empty(),
        "a limited list was opened to every account"
    );
    assert_eq!(open(&third).await.0, 404);
    // Names that are not exact, and a limited list made a queue, are refused.
    let r = revision().await;
    assert_eq!(save(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true,"SharedWith":["third"]})).await.0, 200);
    let r = revision().await;
    for body in [
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true,"SharedWith":["third "]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true,"SharedWith":["thi\u{7}rd"]}),
        json!({"Kind":"queue","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true}),
    ] {
        assert_eq!(save(body.clone()).await.0, 400, "{body}");
    }
    // Both kinds of share at once (an older build sharing a limited list
    // with everyone): everyone wins, and the owner is told so.
    app.db
        .call(move |c| {
            c.execute("INSERT INTO ovl_list_shares(list_id) VALUES(?)", [list])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(open(owner).await.1["shared_with"], json!([]));
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"fourth","Password":"test-password-123","Libraries":[films]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let fourth = account(&router, "fourth").await;
    assert_eq!(names(&fourth).await, ["Picks"]);
    let r = revision().await;
    assert_eq!(
        save(
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        names(&fourth).await,
        ["Picks"],
        "a save without names keeps it shared with everyone"
    );
    // A smart collection limited to one account keeps its filters from it.
    let (status, v) = request(&router, "POST", "/api/v1/lists", Some(owner), Some(json!({"Kind":"collection","Name":"Smart","ItemIDs":[],"Shared":true,"SharedWith":["third"],"Rule":{"Query":"Alpha","Library":films}}))).await;
    assert_eq!(status, 201, "{v}");
    let (status, v) = request(
        &router,
        "GET",
        &format!("/api/v1/lists/{}", v["id"]),
        Some(&third),
        None,
    )
    .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        (
            v["smart"].clone(),
            v["rule"].clone(),
            v["shared_with"].clone()
        ),
        (json!(true), Value::Null, json!([]))
    );
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert!(!names(&fourth).await.contains(&"Smart".to_owned()));
    // Names match exactly, so an existing account whose name has a space
    // at its start can be named.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":" spaced","Password":"test-password-123","Libraries":[films]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let r = revision().await;
    assert_eq!(save(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true,"SharedWith":[" spaced"]})).await.0, 200);
    assert_eq!(open(owner).await.1["shared_with"], json!([" spaced"]));
    // Readers without the marker (as an earlier build of this change wrote
    // them) still keep a save without names from widening the list.
    app.db
        .call(move |c| {
            c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [list])?;
            Ok(())
        })
        .await
        .unwrap();
    let r = revision().await;
    assert_eq!(
        save(
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":r,"Shared":true})
        )
        .await
        .0,
        200
    );
    assert!(
        names(&fourth).await.is_empty(),
        "readers without a marker were widened"
    );
    app.shutdown().await;
}

#[tokio::test]
async fn photo_libraries_index_pictures_shown_as_their_own_artwork() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("photos");
    std::fs::create_dir_all(dir.join("Holiday")).unwrap();
    std::fs::write(dir.join("Holiday/Beach.jpg"), b"beach").unwrap();
    std::fs::write(dir.join("Sunset.PNG"), b"sunset").unwrap();
    // Not pictures, or not served: an SVG, a video, a sidecar, a hidden file.
    std::fs::write(dir.join("Logo.svg"), b"<svg/>").unwrap();
    std::fs::write(dir.join("Clip.mp4"), b"clip").unwrap();
    std::fs::write(
        dir.join("Sunset.nfo"),
        b"<movie><title>Not used</title></movie>",
    )
    .unwrap();
    std::fs::write(dir.join(".Hidden.jpg"), b"hidden").unwrap();
    std::fs::create_dir(dir.join(".thumbnails")).unwrap();
    std::fs::write(dir.join(".thumbnails/Beach.jpg"), b"cached").unwrap();
    std::fs::write(dir.join("Holiday/._Beach.jpg"), b"resource").unwrap();
    // NAS system folders: Synology thumbnails, recycle bins and snapshots.
    std::fs::create_dir_all(dir.join("Holiday/@eaDir/Beach.jpg")).unwrap();
    std::fs::write(
        dir.join("Holiday/@eaDir/Beach.jpg/SYNOPHOTO_THUMB_XL.jpg"),
        b"thumb",
    )
    .unwrap();
    std::fs::create_dir(dir.join("#recycle")).unwrap();
    std::fs::write(dir.join("#recycle/Deleted.jpg"), b"deleted").unwrap();
    for folder in ["$RECYCLE.BIN", "System Volume Information", "lost+found"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("Binned.jpg"), b"binned").unwrap();
    }
    // Scans never follow links, so a link to a hidden picture is not indexed.
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join(".Hidden.jpg"), dir.join("Linked.jpg")).unwrap();
    // Every picture type, in any case; one past the artwork bound.
    std::fs::write(dir.join("Upper.JPG"), b"upper").unwrap();
    std::fs::write(dir.join("Moving.gif"), b"moving").unwrap();
    std::fs::write(dir.join("Modern.webp"), b"modern").unwrap();
    std::fs::File::create(dir.join("Panorama.jpg"))
        .unwrap()
        .set_len(21 << 20)
        .unwrap();
    let other = std::fs::canonicalize(root.path()).unwrap().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("Private.jpg"), b"private").unwrap();
    let mut ids = Vec::new();
    for (name, path) in [("Photos", &dir), ("Other photos", &other)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"photo"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let (_, libraries) = request(&router, "GET", "/api/v1/libraries", Some(&admin), None).await;
    for library in libraries.as_array().unwrap() {
        assert_eq!(library["kind"], "photo", "{library}");
    }
    // Older builds read the v1 row as a film library, as with music.
    let v1_kind = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT group_concat(DISTINCT kind) FROM libraries",
                [],
                |r| r.get::<_, String>(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(v1_kind, "movie");
    let titles = async |token: &str| -> Vec<(String, i64)> {
        let (_, v) = request(&router, "GET", "/api/v1/items", Some(token), None).await;
        let mut t: Vec<(String, i64)> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["title"].as_str().unwrap().to_owned(),
                    i["id"].as_i64().unwrap(),
                )
            })
            .collect();
        t.sort();
        t
    };
    let all = titles(&admin).await;
    let names: Vec<&str> = all.iter().map(|(t, _)| t.as_str()).collect();
    // Titled by file name; the NFO beside a picture is not read.
    assert_eq!(
        names,
        [
            "Beach", "Modern", "Moving", "Panorama", "Private", "Sunset", "Upper"
        ]
    );
    let id = |title: &str| all.iter().find(|(t, _)| t == title).unwrap().1;
    let fetch = async |token: &str, path: String| {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let kind = response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned());
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, kind, body.to_vec())
    };
    // The viewer loads the whole picture, typed by its extension in any
    // case. Thumbnails (`/artwork`) need FFmpeg: see the generated test.
    for (title, mime, bytes) in [
        ("Sunset", "image/png", &b"sunset"[..]),
        ("Beach", "image/jpeg", b"beach"),
        ("Upper", "image/jpeg", b"upper"),
        ("Moving", "image/gif", b"moving"),
        ("Modern", "image/webp", b"modern"),
    ] {
        let (status, kind, body) = fetch(&admin, format!("/api/v1/items/{}/file", id(title))).await;
        assert_eq!(status, 200, "{title}");
        assert_eq!(kind.as_deref(), Some(mime), "{title}");
        assert_eq!(body, bytes, "{title}");
    }
    // A large picture is viewed whole.
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/items/{}/file", id("Panorama")))
                .header("Authorization", format!("Bearer {admin}"))
                .header("Range", "bytes=0-0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    // Pictures are viewed, never played.
    let (status, v) = request(
        &router,
        "POST",
        &format!("/api/v1/items/{}/playback", id("Beach")),
        Some(&admin),
        Some(json!({"Mode":"auto"})),
    )
    .await;
    assert_eq!(status, 422, "{v}");
    // A reader with only the first library sees and fetches only its pictures.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let viewer = account(&router, "viewer").await;
    let seen: Vec<String> = titles(&viewer).await.into_iter().map(|(t, _)| t).collect();
    assert_eq!(
        seen,
        ["Beach", "Modern", "Moving", "Panorama", "Sunset", "Upper"]
    );
    let (status, _, _) = fetch(&viewer, format!("/api/v1/items/{}/file", id("Private"))).await;
    assert_eq!(status, 404);
    // Nor its thumbnail: access is checked before anything is made.
    let (status, _, _) = fetch(&viewer, format!("/api/v1/items/{}/artwork", id("Private"))).await;
    assert_eq!(status, 404);
    let (status, _, body) = fetch(&viewer, format!("/api/v1/items/{}/file", id("Beach"))).await;
    assert_eq!(status, 200);
    assert_eq!(body, b"beach");
    app.shutdown().await;
}

/// Width and height from a JPEG's first start-of-frame marker.
fn jpeg_size(jpeg: &[u8]) -> (u32, u32) {
    assert!(jpeg.starts_with(&[0xff, 0xd8]), "not a JPEG");
    let mut i = 2;
    while i + 9 < jpeg.len() {
        assert_eq!(jpeg[i], 0xff, "bad marker at {i}");
        let marker = jpeg[i + 1];
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        if (0xc0..=0xc3).contains(&marker) {
            let h = u16::from_be_bytes([jpeg[i + 5], jpeg[i + 6]]) as u32;
            let w = u16::from_be_bytes([jpeg[i + 7], jpeg[i + 8]]) as u32;
            return (w, h);
        }
        i += 2 + len;
    }
    panic!("no frame header");
}

#[tokio::test]
#[ignore = "requires FFmpeg with PNG, GIF and libwebp encoders; generated picture acceptance"]
async fn photo_thumbnails_are_small_cached_and_follow_the_picture() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("photos");
    std::fs::create_dir(&dir).unwrap();
    let make = |source: &str, out: &str| {
        let status = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", source])
            .args(["-frames:v", "1", "-y"])
            .arg(dir.join(out))
            .status()
            .unwrap();
        assert!(status.success(), "{out}");
    };
    make("testsrc2=size=1200x800", "Wide.jpg");
    make("testsrc2=size=600x900", "Tall.png");
    make("testsrc2=size=100x50", "Small.png");
    make("testsrc2=size=640x480", "Moving.gif");
    make("testsrc2=size=800x800", "Modern.webp");
    // A camera picture stored on its side, with an EXIF orientation of 6
    // (turn 90 degrees clockwise) in an APP1 block after the start marker.
    make("testsrc2=size=1200x800", "Sideways.jpg");
    let sideways = std::fs::read(dir.join("Sideways.jpg")).unwrap();
    let mut tiff = b"II*\0".to_vec();
    tiff.extend(8u32.to_le_bytes());
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x0112u16.to_le_bytes());
    tiff.extend(3u16.to_le_bytes());
    tiff.extend(1u32.to_le_bytes());
    tiff.extend(6u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend(tiff);
    let mut rotated = sideways[..2].to_vec();
    rotated.extend([0xFF, 0xE1]);
    rotated.extend(((app1.len() + 2) as u16).to_be_bytes());
    rotated.extend(app1);
    rotated.extend(&sideways[2..]);
    std::fs::write(dir.join("Sideways.jpg"), rotated).unwrap();
    std::fs::write(dir.join("Broken.jpg"), b"not a picture").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Photos","Path":dir,"Kind":"photo"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let id = |title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let artwork = async |id: i64| {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/artwork"))
                    .header("Authorization", format!("Bearer {admin}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let kind = response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned());
        let body = axum::body::to_bytes(response.into_body(), 4 << 20)
            .await
            .unwrap()
            .to_vec();
        (status, kind, body)
    };
    // Every type is thumbnailed at most 320 pixels on its longer side, in
    // its own shape; a small picture is not enlarged.
    for (title, size) in [
        ("Wide", (320, 213)),
        ("Tall", (213, 320)),
        ("Small", (100, 50)),
        ("Moving", (320, 240)),
        ("Modern", (320, 320)),
        // Turned as its EXIF orientation says.
        ("Sideways", (213, 320)),
    ] {
        let (status, kind, body) = artwork(id(title)).await;
        assert_eq!(status, 200, "{title}");
        assert_eq!(kind.as_deref(), Some("image/jpeg"), "{title}");
        let (w, h) = jpeg_size(&body);
        assert!(
            w.abs_diff(size.0) <= 1 && h.abs_diff(size.1) <= 1,
            "{title}: {w}x{h}"
        );
    }
    assert_eq!(artwork(id("Broken")).await.0, 404);
    let cache = app.config.data.join("thumbnails");
    let kept = |id: i64| -> Vec<String> {
        std::fs::read_dir(cache.join(id.to_string()))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let wide = id("Wide");
    let first = kept(wide);
    assert_eq!(first.len(), 1, "{first:?}");
    // Served again from the cache: a marked copy of the kept file comes back.
    let (_, _, again) = artwork(wide).await;
    let marked = {
        // Marked before the end marker, so it is still a whole JPEG.
        let mut b = again[..again.len() - 2].to_vec();
        b.extend_from_slice(b"cached\xff\xd9");
        b
    };
    std::fs::write(cache.join(wide.to_string()).join(&first[0]), &marked).unwrap();
    assert_eq!(artwork(wide).await.2, marked);
    // A truncated thumbnail (no end marker) is made again, never served.
    std::fs::write(
        cache.join(wide.to_string()).join(&first[0]),
        &again[..again.len() / 2],
    )
    .unwrap();
    assert_eq!(artwork(wide).await.2, again);
    // A changed picture gets a new thumbnail, which replaces the old.
    std::thread::sleep(std::time::Duration::from_millis(20));
    make("testsrc2=size=900x300", "Wide.jpg");
    let (_, _, changed) = artwork(wide).await;
    let (w, h) = jpeg_size(&changed);
    assert!(w == 320 && h.abs_diff(107) <= 1, "{w}x{h}");
    let second = kept(wide);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(second, first);
    // A matched poster never replaces the picture's own thumbnail.
    let posters = app.config.data.join("artwork");
    std::fs::create_dir_all(&posters).unwrap();
    std::fs::write(posters.join(format!("{wide}.jpg")), b"poster").unwrap();
    assert_eq!(artwork(wide).await.2, changed);
    // A burst of new thumbnails waits for its turn rather than failing.
    std::fs::remove_dir_all(&cache).unwrap();
    let ids: Vec<i64> = ["Wide", "Tall", "Small", "Moving", "Modern"]
        .iter()
        .map(|t| id(t))
        .collect();
    let all = futures_util::future::join_all(ids.iter().map(|&i| artwork(i))).await;
    for (i, (status, _, _)) in ids.iter().zip(all) {
        assert_eq!(status, 200, "{i}");
    }
    // Two requests making the same new thumbnail both succeed, and leave
    // one thumbnail and no temporary file.
    std::fs::remove_dir_all(&cache).unwrap();
    let tall = id("Tall");
    let pair = futures_util::future::join_all([artwork(tall), artwork(tall)]).await;
    assert!(pair.iter().all(|(status, _, _)| *status == 200));
    assert_eq!(pair[0].2, pair[1].2);
    assert_eq!(kept(tall).len(), 1, "{:?}", kept(tall));
    app.shutdown().await;
}

#[tokio::test]
async fn music_video_libraries_read_artists_from_their_nfo() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("videos");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("Song One (2001).mp4"), b"song").unwrap();
    std::fs::write(
        dir.join("Song One (2001).nfo"),
        "<musicvideo><title>Song One</title><artist>Band A</artist>\
         <artist>Band B | Guest C</artist><album>First</album>\
         <actor><name>Dancer</name><role>Lead</role></actor>\
         <director>Maker</director></musicvideo>",
    )
    .unwrap();
    std::fs::write(dir.join("Clip Two.mkv"), b"clip").unwrap();
    // Pictures and music are not indexed in a music video library.
    std::fs::write(dir.join("Cover.jpg"), b"cover").unwrap();
    std::fs::write(dir.join("Track.mp3"), b"track").unwrap();
    let other = std::fs::canonicalize(root.path()).unwrap().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("Hidden Song.mp4"), b"hidden").unwrap();
    std::fs::write(
        other.join("Hidden Song.nfo"),
        "<musicvideo><artist>Band A</artist></musicvideo>",
    )
    .unwrap();
    let mut ids = Vec::new();
    for (name, path) in [("Music videos", &dir), ("Other videos", &other)] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":"musicvideo"})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let (_, libraries) = request(&router, "GET", "/api/v1/libraries", Some(&admin), None).await;
    for library in libraries.as_array().unwrap() {
        assert_eq!(library["kind"], "musicvideo", "{library}");
    }
    // Older builds read the v1 row as a film library of the same videos.
    let v1_kind = app
        .db
        .call(|c| {
            Ok(c.query_row(
                "SELECT group_concat(DISTINCT kind) FROM libraries",
                [],
                |r| r.get::<_, String>(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(v1_kind, "movie");
    let titles = async |token: &str, query: &str| -> Vec<String> {
        let (status, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items{query}"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{v}");
        let mut t: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_owned())
            .collect();
        t.sort();
        t
    };
    assert_eq!(
        titles(&admin, "").await,
        ["Clip Two", "Hidden Song", "Song One"]
    );
    let (_, items) = request(
        &router,
        "GET",
        "/api/v1/items?q=Song%20One",
        Some(&admin),
        None,
    )
    .await;
    let song = &items.as_array().unwrap()[0];
    assert_eq!(song["year"], 2001);
    let song = song["id"].as_i64().unwrap();
    // Cast and crew keep their positions; the artists follow, in order.
    let (status, people) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{song}/people"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200, "{people}");
    assert_eq!(
        people,
        json!([
            {"kind":"actor","name":"Dancer","role":"Lead"},
            {"kind":"director","name":"Maker","role":""},
            {"kind":"artist","name":"Band A","role":""},
            {"kind":"artist","name":"Band B","role":""},
            {"kind":"artist","name":"Guest C","role":""},
        ])
    );
    // An artist is a person filter, in any case, under each reader's access.
    assert_eq!(
        titles(&admin, "?person=band%20a").await,
        ["Hidden Song", "Song One"]
    );
    assert_eq!(titles(&admin, "?person=Guest%20C").await, ["Song One"]);
    // With a search, the filter is checked on each row instead.
    assert_eq!(
        titles(&admin, "?q=song&person=Guest%20C").await,
        ["Song One"]
    );
    assert_eq!(
        titles(&admin, "?q=hidden&person=Band%20A").await,
        ["Hidden Song"]
    );
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0]]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let viewer = account(&router, "viewer").await;
    assert_eq!(titles(&viewer, "?person=Band%20A").await, ["Song One"]);
    // The artists follow the NFO when it changes.
    std::fs::write(
        dir.join("Song One (2001).nfo"),
        "<musicvideo><title>Song One</title><artist>Band B</artist></musicvideo>",
    )
    .unwrap();
    scan_and_wait(&app).await;
    let (_, people) = request(
        &router,
        "GET",
        &format!("/api/v1/items/{song}/people"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(people, json!([{"kind":"artist","name":"Band B","role":""}]));
    assert_eq!(titles(&admin, "?person=Band%20A").await, ["Hidden Song"]);
    app.shutdown().await;
}

#[tokio::test]
async fn person_pages_list_visible_credits_and_an_image() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let base = std::fs::canonicalize(root.path()).unwrap();
    let films = base.join("films");
    let other = base.join("other");
    let videos = base.join("videos");
    for dir in [&films, &other, &videos] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let title = |dir: &std::path::Path, name: &str, nfo: &str| {
        std::fs::write(dir.join(format!("{name}.mp4")), name.as_bytes()).unwrap();
        std::fs::write(dir.join(format!("{name}.nfo")), nfo).unwrap();
    };
    // The old film in its own folder, beside its own `.actors`.
    std::fs::create_dir(films.join("Old")).unwrap();
    title(
        &films.join("Old"),
        "Old Film",
        "<movie><title>Old Film</title><year>1990</year>\
         <actor><name>Ann Lee</name><role>Pilot</role></actor></movie>",
    );
    title(
        &films,
        "New Film",
        "<movie><title>New Film</title><year>2020</year><mpaa>18</mpaa>\
         <director>Ann Lee</director><actor><name>Ann Lee</name><role>Herself</role></actor></movie>",
    );
    title(
        &films,
        "Undated",
        "<movie><title>Undated</title><actor><name>Ann Lee</name></actor></movie>",
    );
    title(
        &other,
        "Hidden Film",
        "<movie><title>Hidden Film</title><year>2000</year>\
         <actor><name>Ann Lee</name></actor><actor><name>Bo Kim</name></actor></movie>",
    );
    title(
        &videos,
        "Song",
        "<musicvideo><title>Song</title><year>2010</year><artist>Ann Lee</artist></musicvideo>",
    );
    // Images: one for the hidden film's whole library, and one only the old
    // film's folder sees.
    std::fs::create_dir(other.join(".actors")).unwrap();
    std::fs::write(other.join(".actors/Ann_Lee.jpg"), b"hidden face").unwrap();
    std::fs::write(other.join(".actors/Bo_Kim.jpg"), b"bo").unwrap();
    // And one for the whole films library, so for the rated new film.
    std::fs::create_dir(films.join(".actors")).unwrap();
    std::fs::write(films.join(".actors/Ann_Lee.png"), b"rated face").unwrap();
    std::fs::create_dir(films.join("Old/.actors")).unwrap();
    std::fs::write(films.join("Old/.actors/Ann_Lee.png"), b"film face").unwrap();
    let mut ids = Vec::new();
    for (name, path, kind) in [
        ("Films", &films, "movie"),
        ("Other", &other, "movie"),
        ("Videos", &videos, "musicvideo"),
    ] {
        let (status, v) = request(
            &router,
            "POST",
            "/api/v1/libraries",
            Some(&admin),
            Some(json!({"Name":name,"Path":path,"Kind":kind})),
        )
        .await;
        assert_eq!(status, 201, "{v}");
        ids.push(v["id"].as_i64().unwrap());
    }
    scan_and_wait(&app).await;
    let page = async |token: &str, name: &str| {
        request(
            &router,
            "GET",
            &format!("/api/v1/people?name={name}"),
            Some(token),
            None,
        )
        .await
    };
    let summary = |v: &Value| -> Vec<(String, String, String)> {
        v["credits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["item"]["title"].as_str().unwrap().to_owned(),
                    c["kind"].as_str().unwrap().to_owned(),
                    c["role"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    // Most recent first; within a title, cast and crew in NFO order, then
    // artists; any case.
    let (status, v) = page(&admin, "ann%20lee").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["name"], "ann lee");
    let s = |t: &str, k: &str, r: &str| (t.to_owned(), k.to_owned(), r.to_owned());
    assert_eq!(
        summary(&v),
        [
            s("New Film", "director", ""),
            s("New Film", "actor", "Herself"),
            s("Song", "artist", ""),
            s("Hidden Film", "actor", ""),
            s("Old Film", "actor", "Pilot"),
            s("Undated", "actor", ""),
        ]
    );
    assert_eq!(v["credits"][0]["item"]["year"], 2020);
    assert_eq!(v["credits"][5]["item"]["year"], Value::Null);
    // Names are checked like the person filter.
    for bad in ["", "%20", &"x".repeat(129)] {
        assert_eq!(page(&admin, bad).await.0, 400, "{bad:?}");
    }
    assert_eq!(page(&admin, "Nobody").await.0, 404);
    // A viewer with the films and videos, limited to age 13, sees only the
    // credits in titles they may see.
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"Name":"viewer","Password":"test-password-123","Libraries":[ids[0], ids[2]]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let viewer = account(&router, "viewer").await;
    let (_, me) = request(&router, "GET", "/api/v1/me", Some(&viewer), None).await;
    let (status, _) = request(
        &router,
        "PUT",
        &format!("/api/v1/users/{}/parental", me["ID"]),
        Some(&admin),
        Some(json!({"MaxAge":13,"BlockUnrated":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, v) = page(&viewer, "Ann%20Lee").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(
        summary(&v),
        [
            s("Song", "artist", ""),
            s("Old Film", "actor", "Pilot"),
            s("Undated", "actor", "")
        ]
    );
    // Someone credited only where the viewer cannot look has no page.
    assert_eq!(page(&viewer, "Bo%20Kim").await.0, 404);
    let image = async |token: &str, name: &str| {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/people/image?name={name}"))
                    .header("Authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        (status, body)
    };
    // The image comes from the most recent title that has one: for the
    // administrator the rated new film's, for the viewer, who may see
    // neither it (rated 18) nor the hidden film, the old film's.
    assert_eq!(
        image(&admin, "Ann%20Lee").await,
        (StatusCode::OK, b"rated face".to_vec())
    );
    // In any case: the file is named as the NFO spells the name.
    assert_eq!(
        image(&admin, "ann%20lee").await,
        (StatusCode::OK, b"rated face".to_vec())
    );
    assert_eq!(
        image(&viewer, "Ann%20Lee").await,
        (StatusCode::OK, b"film face".to_vec())
    );
    assert_eq!(image(&viewer, "Bo%20Kim").await.0, 404);
    assert_eq!(
        image(&admin, "Bo%20Kim").await,
        (StatusCode::OK, b"bo".to_vec())
    );
    assert_eq!(image(&admin, "").await.0, 400);
    app.shutdown().await;
}

#[tokio::test]
async fn lists_can_be_shared_with_groups_kept_by_administrators() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let media = root.path().join("films");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("Alpha.mkv"), b"film").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Films","Path":media,"Kind":"movie"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let films = v["id"].as_i64().unwrap();
    scan_and_wait(&app).await;
    let (_, items) = request(&router, "GET", "/api/v1/items", Some(&admin), None).await;
    let alpha = items[0]["id"].as_i64().unwrap();
    let mut tokens = Vec::new();
    for name in ["owner", "friend", "other"] {
        let (status, _) = request(
            &router,
            "POST",
            "/api/v1/users",
            Some(&admin),
            Some(json!({"Name":name,"Password":"test-password-123","Libraries":[films]})),
        )
        .await;
        assert_eq!(status, 201);
        tokens.push(account(&router, name).await);
    }
    let (owner, friend, other) = (&tokens[0], &tokens[1], &tokens[2]);
    let call = async |method: &str, path: &str, token: &str, body: Option<Value>| {
        request(&router, method, path, Some(token), body).await
    };
    // Only administrators keep groups.
    let family = json!({"Name":"Family","Members":["owner","friend"]});
    assert_eq!(
        call("POST", "/api/v1/groups", owner, Some(family.clone()))
            .await
            .0,
        403
    );
    for bad in [
        json!({"Name":"","Members":[]}),
        json!({"Name":" Family","Members":[]}),
        json!({"Name":"x".repeat(65),"Members":[]}),
        json!({"Name":"Family","Members":["nobody"]}),
        json!({"Name":"Family","Members":["friend","friend"]}),
        json!({"Name":"Family","Members":[],"Extra":1}),
        json!({"Name":"Fam\u{200B}ily","Members":[]}),
        json!({"Name":"Family\u{202E}","Members":[]}),
    ] {
        assert_eq!(
            call("POST", "/api/v1/groups", &admin, Some(bad.clone()))
                .await
                .0,
            400,
            "{bad}"
        );
    }
    let (status, v) = call("POST", "/api/v1/groups", &admin, Some(family)).await;
    assert_eq!(status, 201, "{v}");
    let group = v["id"].as_i64().unwrap();
    assert_eq!(
        call(
            "POST",
            "/api/v1/groups",
            &admin,
            Some(json!({"Name":"FAMILY","Members":[]}))
        )
        .await
        .0,
        409
    );
    let (status, v) = call(
        "POST",
        "/api/v1/groups",
        &admin,
        Some(json!({"Name":"Others","Members":["other"]})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    // Administrators see every group and its members; others only the
    // names of the groups they are in.
    let (_, v) = call("GET", "/api/v1/groups", &admin, None).await;
    assert_eq!(v[0]["name"], "Family");
    assert_eq!(v[0]["members"], json!(["friend", "owner"]));
    assert_eq!(v.as_array().unwrap().len(), 2);
    let (_, v) = call("GET", "/api/v1/groups", friend, None).await;
    assert_eq!(v, json!([{"id":group,"name":"Family","members":[]}]));
    // Shared with the group: its members read it, nobody else does.
    let (status, v) = call("POST", "/api/v1/lists", owner, Some(json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Shared":true,"SharedWithGroups":["family"]}))).await;
    assert_eq!(status, 201, "{v}");
    let list = v["id"].as_i64().unwrap();
    let names = async |token: &str| -> Vec<String> {
        let (_, v) = request(&router, "GET", "/api/v1/lists", Some(token), None).await;
        v.as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let open = async |token: &str| {
        request(
            &router,
            "GET",
            &format!("/api/v1/lists/{list}"),
            Some(token),
            None,
        )
        .await
    };
    assert_eq!(names(friend).await, ["Picks"]);
    assert!(names(other).await.is_empty());
    assert!(names(&admin).await.is_empty());
    assert_eq!(open(other).await.0, 404);
    let (status, v) = open(friend).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["shared_with_groups"], json!([]));
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    let (_, v) = open(owner).await;
    assert_eq!(
        (
            v["shared"].clone(),
            v["shared_with"].clone(),
            v["shared_with_groups"].clone()
        ),
        (json!(true), json!([]), json!(["Family"]))
    );
    // An older build sees no share-with-everyone row, so keeps it private.
    let everyone = async || -> i64 {
        app.db
            .call(move |c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM ovl_list_shares WHERE list_id=?",
                    [list],
                    |r| r.get(0),
                )?)
            })
            .await
            .unwrap()
    };
    assert_eq!(everyone().await, 0);
    let save = async |token: &str, body: Value| {
        request(
            &router,
            "PUT",
            &format!("/api/v1/lists/{list}"),
            Some(token),
            Some(body),
        )
        .await
    };
    // A save that names nobody keeps the groups.
    assert_eq!(
        save(
            owner,
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":1,"Shared":true})
        )
        .await
        .0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    // An account names only groups it is in, and a group it is not in
    // answers as an unknown one.
    let unknown = save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWithGroups":["Nobody"]})).await;
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWithGroups":["Others"]})).await,
        unknown,
        "a group the owner is not in answers exactly as an unknown one"
    );
    assert_eq!(unknown.0, 400);
    for body in [
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":false,"SharedWithGroups":["Family"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWithGroups":["Family","Family"]}),
        json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWithGroups":vec!["x"; 21]}),
    ] {
        let (status, v) = save(owner, body.clone()).await;
        assert_eq!(status, 400, "{body}");
        assert_ne!(v["error"], "group not found", "{body}");
    }
    assert_eq!(open(owner).await.1["shared_with_groups"], json!(["Family"]));
    // Accounts and groups together: either reads it.
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":2,"Shared":true,"SharedWith":["other"],"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    assert_eq!(names(other).await, ["Picks"]);
    // Naming only accounts keeps the groups, so a client that knows nothing
    // of groups cannot open the list to every account with `SharedWith: []`.
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":3,"Shared":true,"SharedWith":[]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    assert!(names(other).await.is_empty());
    assert_eq!(everyone().await, 0);
    let (_, v) = open(owner).await;
    assert_eq!(
        (v["shared_with"].clone(), v["shared_with_groups"].clone()),
        (json!([]), json!(["Family"]))
    );
    // And naming only groups keeps the accounts.
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":4,"Shared":true,"SharedWith":["other"],"SharedWithGroups":[]})).await.0,
        200
    );
    assert!(names(friend).await.is_empty());
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":5,"Shared":true,"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    assert_eq!(names(other).await, ["Picks"]);
    // Both given and empty: shared with every account.
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":6,"Shared":true,"SharedWith":[],"SharedWithGroups":[]})).await.0,
        200
    );
    assert_eq!(everyone().await, 1);
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":7,"Shared":true,"SharedWith":[],"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(everyone().await, 0);
    assert_eq!(names(friend).await, ["Picks"]);
    assert!(names(other).await.is_empty());
    // Leaving the group ends access at once.
    assert_eq!(
        call(
            "PUT",
            &format!("/api/v1/groups/{group}"),
            &admin,
            Some(json!({"Name":"Family","Members":["owner"]}))
        )
        .await
        .0,
        200
    );
    assert!(names(friend).await.is_empty());
    assert_eq!(open(friend).await.0, 404);
    assert!(
        call("GET", "/api/v1/groups", friend, None)
            .await
            .1
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Joining again restores it.
    assert_eq!(
        call(
            "PUT",
            &format!("/api/v1/groups/{group}"),
            &admin,
            Some(json!({"Name":"Family","Members":["owner","friend"]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    // The owner, out of the group, may still save the list with it.
    assert_eq!(
        call(
            "PUT",
            &format!("/api/v1/groups/{group}"),
            &admin,
            Some(json!({"Name":"Family","Members":["friend"]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":8,"Shared":true,"SharedWith":[],"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    // An older build that stops sharing deletes the share, reader and
    // limited rows, knowing nothing of groups. The group rows go with the
    // limited mark, so the newer build does not share the list again.
    app.db
        .call(move |c| {
            c.execute("DELETE FROM ovl_list_shares WHERE list_id=?", [list])?;
            c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [list])?;
            c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [list])?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(names(friend).await.is_empty());
    let (_, v) = open(owner).await;
    assert_eq!(
        (v["shared"].clone(), v["shared_with_groups"].clone()),
        (json!(false), json!([]))
    );
    // Shared with the group again, now that the owner is out of it, only
    // an administrator may do so: as an unknown group.
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":9,"Shared":true,"SharedWithGroups":["Family"]})).await,
        unknown
    );
    assert_eq!(
        call(
            "PUT",
            &format!("/api/v1/groups/{group}"),
            &admin,
            Some(json!({"Name":"Family","Members":["owner","friend"]}))
        )
        .await
        .0,
        200
    );
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":9,"Shared":true,"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    // Group rows left without their limited mark (a database made by the
    // first, uncascaded table, or rows deleted with foreign keys off) never
    // count, and do not come back when the list is limited again.
    app.db
        .call(move |c| {
            c.execute_batch("PRAGMA foreign_keys=OFF")?;
            c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [list])?;
            c.execute_batch("PRAGMA foreign_keys=ON")?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(names(friend).await.is_empty());
    assert_eq!(open(friend).await.0, 404);
    let (_, v) = open(owner).await;
    assert_eq!(
        (v["shared"].clone(), v["shared_with_groups"].clone()),
        (json!(false), json!([]))
    );
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":10,"Shared":true,"SharedWith":["other"]})).await.0,
        200
    );
    assert!(names(friend).await.is_empty());
    assert_eq!(names(other).await, ["Picks"]);
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":11,"Shared":true,"SharedWith":[],"SharedWithGroups":["Family"]})).await.0,
        200
    );
    assert_eq!(names(friend).await, ["Picks"]);
    // Renaming to a name in use is refused; unknown groups are 404.
    assert_eq!(
        call(
            "PUT",
            &format!("/api/v1/groups/{group}"),
            &admin,
            Some(json!({"Name":"others","Members":[]}))
        )
        .await
        .0,
        409
    );
    assert_eq!(
        call(
            "PUT",
            "/api/v1/groups/99999",
            &admin,
            Some(json!({"Name":"New","Members":[]}))
        )
        .await
        .0,
        404
    );
    assert_eq!(
        call("DELETE", &format!("/api/v1/groups/{group}"), owner, None)
            .await
            .0,
        403
    );
    // A removed group's list stays limited: nobody else may read it, and a
    // save that names nobody does not open it to every account.
    assert_eq!(
        call("DELETE", &format!("/api/v1/groups/{group}"), &admin, None)
            .await
            .0,
        200
    );
    assert_eq!(
        call("DELETE", &format!("/api/v1/groups/{group}"), &admin, None)
            .await
            .0,
        404
    );
    assert!(names(friend).await.is_empty());
    assert_eq!(
        save(
            owner,
            json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":12,"Shared":true})
        )
        .await
        .0,
        200
    );
    assert!(names(friend).await.is_empty());
    assert!(names(other).await.is_empty());
    // Group ids are not reused.
    let (_, v) = call(
        "POST",
        "/api/v1/groups",
        &admin,
        Some(json!({"Name":"Family","Members":[]})),
    )
    .await;
    assert!(v["id"].as_i64().unwrap() > group, "{v}");
    assert_eq!(everyone().await, 0);
    // A list an older build left with readers and no limited mark keeps
    // them when a save names only (no) groups.
    app.db
        .call(move |c| {
            c.execute("DELETE FROM ovl_list_shares WHERE list_id=?", [list])?;
            c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [list])?;
            c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [list])?;
            c.execute(
                "INSERT INTO ovl_list_readers(list_id,user_id) SELECT ?,id FROM users WHERE name='other'",
                [list],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(names(other).await, ["Picks"]);
    assert_eq!(
        save(owner, json!({"Kind":"playlist","Name":"Picks","ItemIDs":[alpha],"Revision":13,"Shared":true,"SharedWithGroups":[]})).await.0,
        200
    );
    assert_eq!(names(other).await, ["Picks"]);
    assert!(names(friend).await.is_empty());
    assert_eq!(everyone().await, 0);
    app.shutdown().await;
}

/// A JPEG start whose EXIF block says it was taken in `year`.
fn jpeg_taken(year: u32) -> Vec<u8> {
    let mut tiff = b"II*\0".to_vec();
    tiff.extend(8u32.to_le_bytes());
    // IFD0: an EXIF IFD pointer only.
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x8769u16.to_le_bytes());
    tiff.extend(4u16.to_le_bytes());
    tiff.extend(1u32.to_le_bytes());
    tiff.extend(26u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    // The EXIF IFD at 26: DateTimeOriginal at 44.
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x9003u16.to_le_bytes());
    tiff.extend(2u16.to_le_bytes());
    tiff.extend(20u32.to_le_bytes());
    tiff.extend(44u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(format!("{year:04}:06:07 08:09:10\0").as_bytes());
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend(tiff);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((app1.len() + 2) as u16).to_be_bytes());
    out.extend(app1);
    out.extend([0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
    out
}

#[tokio::test]
async fn photos_take_their_year_from_exif_once_per_version() {
    let root = TempDir::new().unwrap();
    let (app, router, admin) = setup(&root).await;
    let dir = std::fs::canonicalize(root.path()).unwrap().join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Taken.jpg"), jpeg_taken(2009)).unwrap();
    std::fs::write(dir.join("Plain.jpg"), b"\xFF\xD8\xFF\xD9").unwrap();
    std::fs::write(dir.join("Broken.jpg"), b"\xFF\xD8\xFF\xE1\xFF\xFFExif").unwrap();
    // A file name's "(YYYY)" is not read for pictures.
    std::fs::write(dir.join("Named (1999).png"), b"png").unwrap();
    let (status, v) = request(
        &router,
        "POST",
        "/api/v1/libraries",
        Some(&admin),
        Some(json!({"Name":"Photos","Path":dir,"Kind":"photo"})),
    )
    .await;
    assert_eq!(status, 201, "{v}");
    let library = v["id"].as_i64().unwrap();
    let years = async || -> Vec<(String, Value)> {
        let (_, v) = request(
            &router,
            "GET",
            &format!("/api/v1/items?library={library}"),
            Some(&admin),
            None,
        )
        .await;
        let mut out: Vec<_> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["title"].as_str().unwrap().to_owned(), i["year"].clone()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    };
    scan_and_wait(&app).await;
    assert_eq!(
        years().await,
        [
            ("Broken".to_owned(), Value::Null),
            ("Named (1999)".to_owned(), Value::Null),
            ("Plain".to_owned(), Value::Null),
            ("Taken".to_owned(), json!(2009)),
        ]
    );
    // The year filter finds it.
    let (_, v) = request(
        &router,
        "GET",
        &format!("/api/v1/items?library={library}&year_from=2009&year_to=2009"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(v.as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v[0]["title"], "Taken");
    // A changed picture is read again.
    std::fs::write(dir.join("Plain.jpg"), jpeg_taken(2015)).unwrap();
    // An unchanged one (same size and time) is not: its new date is unseen.
    let taken = dir.join("Taken.jpg");
    let modified = std::fs::metadata(&taken).unwrap().modified().unwrap();
    std::fs::write(&taken, jpeg_taken(2020)).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&taken)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    scan_and_wait(&app).await;
    let now = years().await;
    assert_eq!(now[2], ("Plain".to_owned(), json!(2015)));
    assert_eq!(now[3], ("Taken".to_owned(), json!(2009)));
    // Touched, it is read again.
    std::fs::File::options()
        .write(true)
        .open(&taken)
        .unwrap()
        .set_modified(modified + std::time::Duration::from_secs(60))
        .unwrap();
    scan_and_wait(&app).await;
    assert_eq!(years().await[3], ("Taken".to_owned(), json!(2020)));
    // An older build's scan removes pictures' years; the next scan puts
    // back what was read, without reading the pictures again.
    app.db
        .call(|c| {
            c.execute("DELETE FROM ovl_item_details", [])?;
            Ok(())
        })
        .await
        .unwrap();
    std::fs::write(&taken, jpeg_taken(2031)).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&taken)
        .unwrap()
        .set_modified(modified + std::time::Duration::from_secs(60))
        .unwrap();
    scan_and_wait(&app).await;
    let now = years().await;
    assert_eq!(now[2], ("Plain".to_owned(), json!(2015)));
    assert_eq!(
        now[3],
        ("Taken".to_owned(), json!(2020)),
        "put back, not re-read"
    );
    app.shutdown().await;
}
