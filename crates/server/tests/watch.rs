//! Filesystem watching: changes are reconciled without a scan request, and
//! nothing a watch sees can remove records.
use ovl_server::{App, Config};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tempfile::TempDir;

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
        watch: Some(Duration::from_millis(200)),
        recordings: None,
        max_recordings: 2,
        recording_keep: None,
    }
}

async fn wait_for(what: &str, mut ready: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !ready().await {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn files(app: &Arc<App>) -> Vec<(String, i64)> {
    app.db
        .call(|c| {
            let mut s = c.prepare("SELECT path,size FROM media_files ORDER BY path")?;
            Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .unwrap()
}

async fn indexed(app: &Arc<App>, path: &Path) -> bool {
    let path = path.to_string_lossy().into_owned();
    files(app).await.iter().any(|(p, _)| *p == path)
}

async fn offline(app: &Arc<App>) -> bool {
    app.db
        .call(|c| Ok(c.query_row("SELECT offline FROM libraries", [], |r| r.get(0))?))
        .await
        .unwrap()
}

/// Creates a file and waits for the watcher to index it, so every change made
/// before it has been seen and reconciled. The reconcile count is raised
/// after the record is written, and one file can give two events (created,
/// then written), so this also waits for the count to rise and then stay
/// still for well over the quiet period.
async fn sync_point(app: &Arc<App>, dir: &Path, name: &str) {
    let before = app.watch_reconciles.load(Ordering::Acquire);
    let marker = dir.join(name);
    std::fs::write(&marker, b"marker").unwrap();
    wait_for(name, async || indexed(app, &marker).await).await;
    wait_for("the marker's reconcile", async || {
        app.watch_reconciles.load(Ordering::Acquire) > before
    })
    .await;
    let mut seen = app.watch_reconciles.load(Ordering::Acquire);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = app.watch_reconciles.load(Ordering::Acquire);
        if now == seen {
            break;
        }
        seen = now;
    }
}

async fn watched_library(root: &TempDir) -> (Arc<App>, PathBuf) {
    let media = root.path().join("media");
    std::fs::create_dir_all(&media).unwrap();
    let media = std::fs::canonicalize(media).unwrap();
    std::fs::write(media.join("Existing.S01E01.mkv"), b"existing").unwrap();
    let app = App::open(config(root.path())).unwrap();
    let path = media.to_string_lossy().into_owned();
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('TV',?,'tv')",
                [path],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    ovl_server::scan::start(app.clone()).await.unwrap();
    wait_for("the first scan", async || {
        app.scans.available_permits() == 1
    })
    .await;
    app.background();
    app.watch_refresh.notify_one();
    wait_for("the watch", async || {
        app.watched_roots.load(Ordering::Acquire) == 1
    })
    .await;
    (app, media)
}

#[tokio::test]
async fn watched_changes_are_indexed_and_never_remove_records() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    let existing = media.join("Existing.S01E01.mkv");
    assert!(indexed(&app, &existing).await);

    // A new file is indexed without a scan request.
    let created = media.join("New.Show.S01E01.mkv");
    std::fs::write(&created, b"new").unwrap();
    wait_for("a created file", async || indexed(&app, &created).await).await;

    // A directory moved in is reconciled as a whole.
    let staging = root.path().join("staging");
    std::fs::create_dir_all(staging.join("Season 2")).unwrap();
    std::fs::write(staging.join("Season 2/New.Show.S02E01.mkv"), b"two").unwrap();
    std::fs::rename(staging.join("Season 2"), media.join("Season 2")).unwrap();
    let moved = media.join("Season 2/New.Show.S02E01.mkv");
    wait_for("a moved-in directory", async || indexed(&app, &moved).await).await;

    // A grown file's size is updated.
    std::fs::write(&created, b"new and longer").unwrap();
    let path = created.to_string_lossy().into_owned();
    wait_for("an updated size", async || {
        files(&app).await.contains(&(path.clone(), 14))
    })
    .await;

    // Removing a file keeps its record, and a symlink out of the root is not
    // followed.
    std::fs::remove_file(&existing).unwrap();
    let outside = root.path().join("Outside.S01E01.mkv");
    std::fs::write(&outside, b"outside").unwrap();
    let link = media.join("Linked.S01E01.mkv");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    sync_point(&app, &media, "Marker.S09E01.mkv").await;
    assert!(indexed(&app, &existing).await, "a removal deleted a record");
    assert!(!indexed(&app, &link).await, "a symlink was indexed");
    assert!(!offline(&app).await);

    tokio::time::timeout(Duration::from_secs(10), app.shutdown())
        .await
        .expect("shutdown waited on the watcher");
}

#[tokio::test]
async fn a_replaced_empty_root_keeps_records_and_is_watched_again() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    let before = files(&app).await;
    assert_eq!(before.len(), 1);

    // An unmounted or replaced mount: the root is now a different, empty
    // directory. Its full scan finds no media, so it marks the library
    // offline and removes nothing.
    std::fs::rename(&media, root.path().join("old-media")).unwrap();
    std::fs::create_dir(&media).unwrap();
    app.watch_refresh.notify_one();
    wait_for("the offline mark", async || offline(&app).await).await;
    assert_eq!(files(&app).await, before, "records changed");

    // The new directory is watched: media added to it is indexed.
    sync_point(&app, &media, "Returned.S01E02.mkv").await;
    assert_eq!(files(&app).await.len(), 2);
    assert_eq!(app.watched_roots.load(Ordering::Acquire), 1);

    tokio::time::timeout(Duration::from_secs(10), app.shutdown())
        .await
        .expect("shutdown waited on the watcher");
}

#[tokio::test]
async fn a_missing_root_keeps_records_and_watching_can_be_disabled() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    let before = files(&app).await;
    std::fs::rename(&media, root.path().join("gone")).unwrap();
    app.watch_refresh.notify_one();
    wait_for("the root to be unwatched", async || {
        app.watched_roots.load(Ordering::Acquire) == 0
    })
    .await;
    assert_eq!(files(&app).await, before, "records changed");
    app.shutdown().await;
    drop(app);

    // With watching off, a change waits for a scan.
    std::fs::rename(root.path().join("gone"), &media).unwrap();
    let app = App::open(Config {
        watch: None,
        recordings: None,
        max_recordings: 2,
        recording_keep: None,
        ..config(root.path())
    })
    .unwrap();
    app.background();
    app.watch_refresh.notify_one();
    let created = media.join("Unwatched.S01E01.mkv");
    std::fs::write(&created, b"new").unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!indexed(&app, &created).await);
    assert_eq!(app.watched_roots.load(Ordering::Acquire), 0);
    app.shutdown().await;
}

#[tokio::test]
async fn a_full_reconcile_does_not_schedule_another() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    // More new directories than pending paths, so one full scan runs. Its
    // walk opens each directory about twice and each NFO once: about 4,500
    // opens, more than the event queue's 4,096, had opens been requested.
    let staging = root.path().join("staging");
    const DIRS: usize = 1500;
    for i in 0..DIRS {
        let dir = staging.join(format!("Show {i}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("Show.{i}.S01E01.mkv")), b"x").unwrap();
        std::fs::write(
            dir.join(format!("Show.{i}.S01E01.nfo")),
            "<episodedetails><title>t</title></episodedetails>",
        )
        .unwrap();
    }
    for i in 0..DIRS {
        std::fs::rename(
            staging.join(format!("Show {i}")),
            media.join(format!("Show {i}")),
        )
        .unwrap();
    }
    wait_for("the full reconcile", async || {
        app.watch_full_scans.load(Ordering::Acquire) >= 1 && app.scans.available_permits() == 1
    })
    .await;
    let after = app.watch_reconciles.load(Ordering::Acquire);
    // Several quiet periods: a self-scheduled scan would have started.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        app.watch_full_scans.load(Ordering::Acquire),
        1,
        "a full scan scheduled another"
    );
    assert_eq!(app.watch_reconciles.load(Ordering::Acquire), after);
    assert!(files(&app).await.len() > ovl_server::watch::MAX_PATHS);
    app.shutdown().await;
}

#[tokio::test]
async fn a_directory_symlink_out_of_the_root_is_not_watched() {
    let root = TempDir::new().unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    // The link exists when the watch is placed, which is when a
    // symlink-following recursive watch would walk into the target.
    std::fs::create_dir_all(root.path().join("media")).unwrap();
    std::os::unix::fs::symlink(&outside, root.path().join("media/linked")).unwrap();
    let (app, media) = watched_library(&root).await;
    sync_point(&app, &media, "Marker.S09E02.mkv").await;
    let before = app.watch_reconciles.load(Ordering::Acquire);
    std::fs::write(outside.join("Outside.S01E01.mkv"), b"outside").unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        app.watch_reconciles.load(Ordering::Acquire),
        before,
        "a change outside the root was seen"
    );
    assert!(!indexed(&app, &media.join("linked/Outside.S01E01.mkv")).await);
    app.shutdown().await;
}

#[tokio::test]
async fn an_edited_nfo_alone_updates_the_rating() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    let film = media.join("Film.mkv");
    std::fs::write(media.join("Film.nfo"), "<movie><mpaa>G</mpaa></movie>").unwrap();
    std::fs::write(&film, b"film").unwrap();
    let rating = async || -> Option<String> {
        app.db
            .call(|c| {
                Ok(c.query_row(
                    "SELECT r.label FROM ovl_item_ratings r JOIN media_files f ON f.item_id=r.item_id WHERE f.path LIKE '%Film.mkv'",
                    [],
                    |r| r.get(0),
                )
                .ok())
            })
            .await
            .unwrap()
    };
    wait_for("the first rating", async || {
        rating().await.as_deref() == Some("G")
    })
    .await;
    // Only the NFO changes; the media file is untouched.
    std::fs::write(media.join("Film.nfo"), "<movie><mpaa>R</mpaa></movie>").unwrap();
    wait_for("the edited rating", async || {
        rating().await.as_deref() == Some("R")
    })
    .await;
    app.shutdown().await;
}

#[tokio::test]
async fn a_changed_tvshow_nfo_gives_its_episodes_genres() {
    let root = TempDir::new().unwrap();
    let (app, media) = watched_library(&root).await;
    let show = media.join("Show");
    std::fs::create_dir_all(show.join("Season 1")).unwrap();
    let episode = show.join("Season 1/Show.S01E01.mkv");
    std::fs::write(&episode, b"one").unwrap();
    wait_for("the episode", async || indexed(&app, &episode).await).await;
    let genres = async || -> Vec<String> {
        app.db
            .call(|c| {
                let mut s = c.prepare(
                    "SELECT g.genre FROM ovl_item_genres g JOIN media_files f ON f.item_id=g.item_id WHERE f.path LIKE '%Show.S01E01.mkv' ORDER BY g.genre",
                )?;
                Ok(s.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .await
            .unwrap()
    };
    assert!(genres().await.is_empty());
    // Writing the series' NFO alone rescans the folder below it.
    std::fs::write(
        show.join("tvshow.nfo"),
        "<tvshow><genre>Mystery</genre></tvshow>",
    )
    .unwrap();
    wait_for("inherited genres", async || genres().await == ["Mystery"]).await;
    tokio::time::timeout(Duration::from_secs(10), app.shutdown())
        .await
        .expect("shutdown waited on the watcher");
}

#[tokio::test]
async fn interval_scans_skip_unscheduled_libraries_unless_owed_a_scan() {
    let root = TempDir::new().unwrap();
    let mut config = config(root.path());
    config.scan_interval = Duration::from_secs(1);
    config.watch = None;
    let (a, b) = (root.path().join("a"), root.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (a, b) = (
        std::fs::canonicalize(a).unwrap(),
        std::fs::canonicalize(b).unwrap(),
    );
    let app = App::open(config).unwrap();
    let paths = (
        a.to_string_lossy().into_owned(),
        b.to_string_lossy().into_owned(),
    );
    let b_id = app
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('A',?,'movie')",
                [paths.0],
            )?;
            c.execute(
                "INSERT INTO libraries(name,path,kind) VALUES('B',?,'movie')",
                [paths.1],
            )?;
            let b = c.last_insert_rowid();
            c.execute(
                "INSERT INTO ovl_library_settings(library_id,scheduled) VALUES(?,0)",
                [b],
            )?;
            Ok(b)
        })
        .await
        .unwrap();
    std::fs::write(a.join("Alpha.mkv"), b"film").unwrap();
    std::fs::write(b.join("Beta.mkv"), b"film").unwrap();
    app.background();
    // The real interval loop scans A, more than once, and leaves B.
    wait_for("an interval scan of A", async || {
        indexed(&app, &a.join("Alpha.mkv")).await
    })
    .await;
    std::fs::write(a.join("Gamma.mkv"), b"film").unwrap();
    wait_for("a second interval scan", async || {
        indexed(&app, &a.join("Gamma.mkv")).await
    })
    .await;
    // Let the pass that found A's file reach B, then look.
    wait_for("that scan to finish", async || {
        app.scans.available_permits() == 1
    })
    .await;
    assert!(
        !indexed(&app, &b.join("Beta.mkv")).await,
        "an unscheduled library was scanned"
    );
    // Owed a scan (as the watcher marks it), the next interval scan covers
    // it once and clears the mark.
    app.scan_owed.lock().unwrap().insert(b_id);
    wait_for("the owed scan of B", async || {
        indexed(&app, &b.join("Beta.mkv")).await
    })
    .await;
    wait_for("the mark cleared", async || {
        app.scan_owed.lock().unwrap().is_empty()
    })
    .await;
    std::fs::write(b.join("Delta.mkv"), b"film").unwrap();
    std::fs::write(a.join("Epsilon.mkv"), b"film").unwrap();
    wait_for("another scan of A", async || {
        indexed(&app, &a.join("Epsilon.mkv")).await
    })
    .await;
    // Let the pass that found A's file reach B, then look.
    wait_for("that scan to finish", async || {
        app.scans.available_permits() == 1
    })
    .await;
    assert!(
        !indexed(&app, &b.join("Delta.mkv")).await,
        "B was scanned again without being owed"
    );
    // A scan that cannot finish (B's folder gone) keeps the mark, so the
    // work is retried rather than lost; B's records stay.
    let moved = root.path().join("b-away");
    std::fs::rename(&b, &moved).unwrap();
    app.scan_owed.lock().unwrap().insert(b_id);
    let offline = async || {
        app.db
            .call(move |c| {
                Ok(
                    c.query_row("SELECT offline FROM libraries WHERE id=?", [b_id], |r| {
                        r.get::<_, bool>(0)
                    })?,
                )
            })
            .await
            .unwrap()
    };
    wait_for("B seen offline", async || offline().await).await;
    std::fs::write(a.join("Zeta.mkv"), b"film").unwrap();
    wait_for("a scan after that", async || {
        indexed(&app, &a.join("Zeta.mkv")).await
    })
    .await;
    // A scan lifts B's mark while it scans B, and puts it back if that
    // fails; scans run every second, so look between them. With watching
    // off nothing else marks B, so a dropped mark never comes back.
    wait_for("the mark kept after a failed scan", async || {
        app.scans.available_permits() == 1 && app.scan_owed.lock().unwrap().contains(&b_id)
    })
    .await;
    assert!(
        indexed(&app, &b.join("Beta.mkv")).await,
        "records were removed"
    );
    // Back, the kept mark gets it scanned.
    std::fs::rename(&moved, &b).unwrap();
    wait_for("B scanned when back", async || {
        indexed(&app, &b.join("Delta.mkv")).await
    })
    .await;
    wait_for("the mark cleared", async || {
        !app.scan_owed.lock().unwrap().contains(&b_id)
    })
    .await;
    app.shutdown().await;
}
