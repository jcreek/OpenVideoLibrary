//! Profiles the actual production SQL with bundled SQLite and disposable data.
//! Run: cargo run --locked --release --example profile_queries -- 100000
//! With `--restricted`, nine items in ten are rated R and the queries run as
//! a viewer limited to age 13, the parental limit's worst case. With
//! `--discovery`, only the discovery filters are profiled instead: newest
//! first, unwatched and starred, with a third of the titles watched and one
//! in five starred by the reader. With `--sparse` as well, only ten titles
//! are watched and ten starred (five stars); with `--near`, 1999 of each,
//! just under the bound where the plan starts from the reader's rows.
//! Another account has progress on every title, so plans that read other
//! accounts' rows show. Every title has one of four genres, two more from a
//! pool of 300 (nineteen more, the scan's limit of 20, with
//! `--many-genres`) and a year from 1900 to 2019; ten titles also have the
//! genre "Rare" (1999 with `--near`). A second library of 3000 titles, all
//! of the genre "Elsewhere", gives the case where a genre past the bound has
//! no titles in the library asked for. The genre list's query is timed too.
use ovl_server::{api, auth::User};
use rusqlite::{Connection, params, params_from_iter};
use serde_json::json;
use std::{collections::HashMap, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let count = std::env::args()
        .nth(1)
        .unwrap_or("100000".into())
        .parse::<i64>()?;
    assert!((1000..=100000).contains(&count));
    let mut c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("../src/schema.sql"))?;
    c.execute_batch(include_str!("../src/migrations/002_media_files.sql"))?;
    c.execute(
        "INSERT INTO libraries VALUES(1,'Synthetic','/synthetic','movie',0)",
        [],
    )?;
    let tx = c.transaction()?;
    for i in 1..=count {
        tx.execute(
            "INSERT INTO items(id,title) VALUES(?,?)",
            rusqlite::params![i, format!("Movie {i:08}")],
        )?;
        tx.execute(
            "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,1,?,0,0)",
            rusqlite::params![i, format!("/synthetic/{i}.mp4")],
        )?;
    }
    tx.commit()?;
    // Production also has the additive tables; queries reference them.
    c.execute_batch(include_str!("../src/migrations/expansion.sql"))?;
    c.execute_batch(include_str!("../src/migrations/browse_order.sql"))?;
    ovl_server::search::init(&c)?;
    let restricted = std::env::args().any(|v| v == "--restricted");
    let viewer = if restricted {
        c.execute(
            "INSERT INTO users(id,name,password,admin) VALUES(2,'viewer','x',0)",
            [],
        )?;
        c.execute("INSERT INTO access(user_id,library_id) VALUES(2,1)", [])?;
        c.execute(
            "INSERT INTO ovl_parental(user_id,max_age,block_unrated) VALUES(2,13,0)",
            [],
        )?;
        c.execute(
            "INSERT INTO ovl_item_ratings(item_id,label,age,source) SELECT id,CASE WHEN id%10=0 THEN 'G' ELSE 'R' END,CASE WHEN id%10=0 THEN 0 ELSE 17 END,'manual' FROM items",
            [],
        )?;
        User::new(2, false, Some(13), false)
    } else {
        User::new(1, true, None, false)
    };
    let mut results = vec![];
    if std::env::args().any(|v| v == "--discovery") {
        c.execute(
            "INSERT OR IGNORE INTO users(id,name,password,admin) VALUES(1,'admin','x',1)",
            [],
        )?;
        c.execute(
            "INSERT OR IGNORE INTO users(id,name,password,admin) VALUES(3,'other','x',0)",
            [],
        )?;
        c.execute(
            "INSERT INTO progress(user_id,item_id,position,watched,updated) SELECT 3,id,0,id%2,id FROM items",
            [],
        )?;
        if std::env::args().any(|v| v == "--near") {
            c.execute(
                "INSERT INTO progress(user_id,item_id,position,watched,updated) SELECT ?,id,0,1,id FROM items WHERE id%50=7 LIMIT 1999",
                [viewer.id],
            )?;
            c.execute(
                "INSERT INTO ovl_user_items(user_id,item_id,favorite,stars,updated) SELECT ?,id,0,5,id FROM items WHERE id%50=3 LIMIT 1999",
                [viewer.id],
            )?;
        } else if std::env::args().any(|v| v == "--sparse") {
            c.execute(
                "INSERT INTO progress(user_id,item_id,position,watched,updated) SELECT ?,id,0,1,id FROM items WHERE id%(?/10)=7",
                params![viewer.id, count],
            )?;
            c.execute(
                "INSERT INTO ovl_user_items(user_id,item_id,favorite,stars,updated) SELECT ?,id,0,5,id FROM items WHERE id%(?/10)=3",
                params![viewer.id, count],
            )?;
        } else {
            c.execute(
                "INSERT INTO progress(user_id,item_id,position,watched,updated) SELECT ?,id,0,1,id FROM items WHERE id%3=0",
                [viewer.id],
            )?;
            c.execute(
                "INSERT INTO ovl_user_items(user_id,item_id,favorite,stars,updated) SELECT ?,id,0,1+(id/5)%5,id FROM items WHERE id%5=0",
                [viewer.id],
            )?;
        }
        c.execute(
            "INSERT INTO ovl_item_genres(item_id,genre) SELECT id,CASE id%4 WHEN 0 THEN 'Drama' WHEN 1 THEN 'Comedy' WHEN 2 THEN 'Action' ELSE 'Horror' END FROM items",
            [],
        )?;
        let extra = if std::env::args().any(|v| v == "--many-genres") {
            19
        } else {
            2
        };
        for k in 1..=extra {
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_genres(item_id,genre) SELECT id,'Genre '||((id*7+?*31)%300) FROM items",
                [k],
            )?;
        }
        c.execute(
            "INSERT INTO ovl_item_details(item_id,year) SELECT id,1900+id%120 FROM items",
            [],
        )?;
        if std::env::args().any(|v| v == "--near") {
            c.execute(
                "INSERT INTO ovl_item_genres(item_id,genre) SELECT id,'Rare' FROM items WHERE id%50=11 LIMIT 1999",
                [],
            )?;
        } else {
            c.execute(
                "INSERT INTO ovl_item_genres(item_id,genre) SELECT id,'Rare' FROM items WHERE id%(?/10)=11",
                [count],
            )?;
        }
        c.execute(
            "INSERT INTO libraries VALUES(2,'Elsewhere','/elsewhere','movie',0)",
            [],
        )?;
        if restricted {
            c.execute("INSERT INTO access(user_id,library_id) VALUES(2,2)", [])?;
        }
        for i in 1..=3000 {
            let id = count + i;
            c.execute(
                "INSERT INTO items(id,title) VALUES(?,?)",
                params![id, format!("Elsewhere {i:05}")],
            )?;
            c.execute(
                "INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,2,?,0,0)",
                params![id, format!("/elsewhere/{i}.mp4")],
            )?;
            c.execute(
                "INSERT INTO ovl_item_genres(item_id,genre) VALUES(?,'Elsewhere')",
                [id],
            )?;
        }
        c.execute_batch("ANALYZE")?;
        // The Elsewhere titles get the same pool genres; a fourth account
        // may open only that small library.
        for k in 1..=extra {
            c.execute(
                "INSERT OR IGNORE INTO ovl_item_genres(item_id,genre) SELECT id,'Genre '||((id*7+?*31)%300) FROM items WHERE id>?",
                params![k, count],
            )?;
        }
        c.execute(
            "INSERT INTO users(id,name,password,admin) VALUES(4,'small','x',0)",
            [],
        )?;
        c.execute("INSERT INTO access(user_id,library_id) VALUES(4,2)", [])?;
        let small = User::new(4, false, None, false);
        for (who, user, library) in [
            ("viewer", viewer, None),
            ("viewer", viewer, Some(1)),
            ("viewer", viewer, Some(2)),
            ("small-library reader", small, None),
        ] {
            // The chosen plan, and the name walk alone for comparison.
            for forced in [None, Some(api::GENRES_SQL), Some(api::GENRES_BY_TITLE_SQL)] {
                let mut timings = vec![];
                let mut rows = 0;
                let mut chosen = "names";
                for _ in 0..7 {
                    let start = Instant::now();
                    if let Some(sql) = forced {
                        let [limit, unknown, unrated, _] = user.rating_args();
                        rows = c
                            .prepare_cached(sql)?
                            .query_map(
                                params![
                                    library, user.admin, user.id, limit, unknown, unrated, limit
                                ],
                                |r| r.get::<_, String>(0),
                            )?
                            .collect::<Result<Vec<_>, _>>()?
                            .len();
                    } else {
                        let (names, plan) = api::genre_names(&c, user, library)?;
                        rows = names.len();
                        chosen = plan;
                    }
                    timings.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                results.push(json!({"variant":match forced { None => "genre-list", Some(sql) if sql == api::GENRES_SQL => "genre-list-names-only", Some(_) => "genre-list-titles-only" },"reader":who,"library":library,"plan":chosen,"milliseconds":timings,"rows":rows}));
            }
        }
        for filters in [
            vec![("sort", "added")],
            vec![("sort", "added"), ("library", "1")],
            vec![("watched", "false")],
            vec![("watched", "false"), ("library", "1")],
            vec![("watched", "true")],
            vec![("watched", "true"), ("library", "1")],
            vec![("watched", "true"), ("q", "Movie")],
            vec![("watched", "true"), ("sort", "added")],
            vec![("stars", "4")],
            vec![("stars", "4"), ("library", "1")],
            vec![("stars", "4"), ("sort", "added")],
            vec![("stars", "4"), ("q", "Movie")],
            vec![("genre", "Drama")],
            vec![("genre", "Drama"), ("library", "1")],
            vec![("genre", "Drama"), ("q", "Movie")],
            vec![("genre", "Rare")],
            vec![("genre", "Rare"), ("library", "1")],
            vec![("genre", "Rare"), ("q", "Movie")],
            vec![("genre", "Rare"), ("sort", "added")],
            vec![("year_from", "1950"), ("year_to", "1960")],
            vec![("year_from", "1950"), ("year_to", "1960"), ("library", "1")],
            vec![("year_from", "1950"), ("year_to", "1950")],
            vec![("year_from", "1950"), ("year_to", "1950"), ("q", "Movie")],
            vec![
                ("genre", "Drama"),
                ("year_from", "1950"),
                ("year_to", "1950"),
            ],
            vec![
                ("genre", "Rare"),
                ("year_from", "1950"),
                ("year_to", "1960"),
                ("q", "Movie"),
            ],
            vec![("genre", "Elsewhere"), ("library", "1")],
            vec![
                ("genre", "Elsewhere"),
                ("year_from", "1950"),
                ("year_to", "1960"),
            ],
            vec![("genre", "Elsewhere"), ("sort", "added")],
        ] {
            let mut q: HashMap<String, String> = filters
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            q.insert("offset".into(), "900".into());
            let mut timings = vec![];
            let mut ids = vec![];
            let (mut sql, mut args) = api::item_query(&c, viewer, &q)?;
            for _ in 0..7 {
                (sql, args) = api::item_query(&c, viewer, &q)?;
                let start = Instant::now();
                ids = c
                    .prepare(&sql)?
                    .query_map(params_from_iter(&args), |r| r.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                timings.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let plan = c
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?
                .query_map(params_from_iter(&args), |r| r.get::<_, String>(3))?
                .collect::<Result<Vec<_>, _>>()?;
            results.push(json!({"variant":"production","filters":q,"plan":plan,"milliseconds":timings,"rows":ids.len(),"first":ids.first()}));
        }
    }
    for query in ["", "Movie", "00099999", "NoMatches"] {
        if std::env::args().any(|v| v == "--discovery") {
            break;
        }
        let q = HashMap::from([
            ("q".to_owned(), query.to_owned()),
            ("offset".into(), "900".into()),
        ]);
        let planning = Instant::now();
        let (sql, args) = api::item_query(&c, viewer, &q)?;
        let planning_ms = planning.elapsed().as_secs_f64() * 1000.0;
        let indexed = sql.replace(
            "FROM items i JOIN",
            "FROM items i INDEXED BY items_title JOIN",
        );
        c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS profile_search_cache(item_id INTEGER PRIMARY KEY); DELETE FROM profile_search_cache;")?;
        let filling = Instant::now();
        if !query.is_empty() {
            let expression = format!("\"{}\"*", query.replace('"', "\"\""));
            c.execute("INSERT INTO profile_search_cache SELECT rowid FROM search WHERE search MATCH ? LIMIT 100001",[expression])?;
        }
        let cache_fill_ms = filling.elapsed().as_secs_f64() * 1000.0;
        let mut variants=vec![
            ("production",sql.clone()),
            ("bounded-cache-prototype",indexed.replace("i.id IN(SELECT rowid FROM search WHERE search MATCH ?)","EXISTS(SELECT 1 FROM temp.profile_search_cache pc WHERE pc.item_id=i.id AND ? IS NOT NULL)")),
        ];
        if std::env::args().any(|v| v == "--experiments") {
            variants.push((
                "title-index-correlated-fts",
                indexed.replace(
                    "i.id IN(SELECT rowid FROM search WHERE search MATCH ?)",
                    "EXISTS(SELECT 1 FROM search WHERE rowid=i.id AND search MATCH ?)",
                ),
            ));
        }
        let mut expected = None;
        for (label, sql) in variants {
            let mut timings = vec![];
            let mut planning_times = vec![];
            let mut total_times = vec![];
            let mut ids = vec![];
            let mut executed_sql = sql.clone();
            let mut executed_args = args.clone();
            for _ in 0..7 {
                let total = Instant::now();
                let planning = Instant::now();
                if label == "production" {
                    (executed_sql, executed_args) = api::item_query(&c, viewer, &q)?;
                }
                planning_times.push(planning.elapsed().as_secs_f64() * 1000.0);
                let start = Instant::now();
                ids = c
                    .prepare(&executed_sql)?
                    .query_map(params_from_iter(&executed_args), |r| r.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                timings.push(start.elapsed().as_secs_f64() * 1000.0);
                total_times.push(total.elapsed().as_secs_f64() * 1000.0);
            }
            let plan = c
                .prepare(&format!("EXPLAIN QUERY PLAN {executed_sql}"))?
                .query_map(params_from_iter(&executed_args), |r| r.get::<_, String>(3))?
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(expected) = &expected {
                assert_eq!(&ids, expected, "profile variant changed results");
            } else {
                expected = Some(ids.clone());
            }
            results.push(json!({"variant":label,"query":query,"offset":900,"planning_ms":planning_ms,"cache_fill_ms":cache_fill_ms,"plan":plan,"milliseconds":timings,"planning_milliseconds":planning_times,"total_milliseconds":total_times,"ids":ids}));
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"sqlite_version":rusqlite::version(),"items":count,"kind":"In-memory production SQL profile; not HTTP or N100 acceptance","restricted":restricted,"results":results})
        )?
    );
    Ok(())
}
