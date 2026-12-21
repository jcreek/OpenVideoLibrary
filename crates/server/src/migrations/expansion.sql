CREATE TABLE IF NOT EXISTS ovl_lists (
 id INTEGER PRIMARY KEY, owner_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 kind TEXT NOT NULL CHECK(kind IN ('collection','playlist','queue')),
 name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 200),
 revision INTEGER NOT NULL DEFAULT 1, cursor INTEGER NOT NULL DEFAULT 0,
 updated INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ovl_lists_owner ON ovl_lists(owner_id,id);
CREATE TABLE IF NOT EXISTS ovl_list_entries (
 list_id INTEGER NOT NULL REFERENCES ovl_lists(id) ON DELETE CASCADE,
 position INTEGER NOT NULL CHECK(position>=0),
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 PRIMARY KEY(list_id,position)
);
-- A list in this table is readable by every account, each under its own
-- grants and parental limits; only its owner changes it.
CREATE TABLE IF NOT EXISTS ovl_list_shares (
 list_id INTEGER PRIMARY KEY REFERENCES ovl_lists(id) ON DELETE CASCADE
);
-- A smart collection stores filters instead of entries, run for each reader.
CREATE TABLE IF NOT EXISTS ovl_smart_lists (
 list_id INTEGER PRIMARY KEY REFERENCES ovl_lists(id) ON DELETE CASCADE,
 rule TEXT NOT NULL CHECK(json_valid(rule) AND length(rule)<=4096)
);
-- Playback history for administrators: one row per started session, with a
-- title snapshot. Pruned after 90 days and beyond 100,000 rows.
CREATE TABLE IF NOT EXISTS ovl_playback_history (
 id INTEGER PRIMARY KEY,
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 item_id INTEGER, channel_id INTEGER,
 title TEXT NOT NULL, live INTEGER NOT NULL, mode TEXT NOT NULL,
 started INTEGER NOT NULL,
 -- The latest restart merged into this play.
 last_seen INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ovl_playback_history_started ON ovl_playback_history(started);
-- The repeat check on each start: one account's recent plays.
CREATE INDEX IF NOT EXISTS ovl_playback_history_seen ON ovl_playback_history(user_id,last_seen);
-- Keep the legacy movie/TV CHECK constraint and library IDs intact.
-- Administrator-set intervals; a task without a row uses its default.
CREATE TABLE IF NOT EXISTS ovl_schedules (
 -- Task names are checked by the server, so new tasks need no new table.
 name TEXT PRIMARY KEY CHECK(length(name) BETWEEN 1 AND 64),
 interval_seconds INTEGER NOT NULL CHECK(interval_seconds>0)
);
-- A task run daily at a minute past local midnight instead of its interval.
-- Additive: a server without this table runs every task by its interval.
CREATE TABLE IF NOT EXISTS ovl_schedule_times (
 name TEXT PRIMARY KEY CHECK(length(name) BETWEEN 1 AND 64),
 minute INTEGER NOT NULL CHECK(minute BETWEEN 0 AND 1439)
);
-- What an account sees about each of its sign-ins. The public ID is random
-- and never the token or its hash. There is no foreign key, so tools that
-- delete sessions without enforcing keys (such as the restore script) still
-- pass a foreign-key check; maintenance removes rows whose session is gone,
-- and every read joins on a live session.
CREATE TABLE IF NOT EXISTS ovl_session_info (
 token TEXT PRIMARY KEY,
 id TEXT NOT NULL UNIQUE CHECK(length(id)=32),
 created INTEGER NOT NULL,
 device TEXT NOT NULL CHECK(length(device)<=200)
);
CREATE TABLE IF NOT EXISTS ovl_music_libraries (
 library_id INTEGER PRIMARY KEY REFERENCES libraries(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS ovl_music_tags (
 file_id INTEGER PRIMARY KEY REFERENCES media_files(id) ON DELETE CASCADE,
 mtime INTEGER NOT NULL, size INTEGER NOT NULL,
 title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL,
 disc INTEGER NOT NULL, track INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ovl_music_tags_album ON ovl_music_tags(album,artist,disc,track,file_id);
CREATE INDEX IF NOT EXISTS ovl_music_tags_artist ON ovl_music_tags(artist,file_id);
-- Failed tag probes for the file version they saw, so a scan's probe budget
-- reaches later tracks; each is retried at retry_at or when the file changes.
CREATE TABLE IF NOT EXISTS ovl_music_probe_failures (
 file_id INTEGER PRIMARY KEY REFERENCES media_files(id) ON DELETE CASCADE,
 mtime INTEGER NOT NULL, size INTEGER NOT NULL, retry_at INTEGER NOT NULL
);
-- The newest progress write each client sent per title, so an older write from
-- that client that arrives late is ignored. Rows are pruned after a day.
CREATE TABLE IF NOT EXISTS ovl_progress_order (
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 client TEXT NOT NULL, sequence INTEGER NOT NULL, updated INTEGER NOT NULL,
 PRIMARY KEY(user_id,item_id,client)
);
CREATE INDEX IF NOT EXISTS ovl_progress_order_updated ON ovl_progress_order(updated);
-- An item's official rating label and the minimum viewer age it maps to
-- (NULL: unrated or unrecognised). A manual rating is never replaced by an
-- NFO's. Viewers' parental limits are separate, so neither touches v2 tables.
CREATE TABLE IF NOT EXISTS ovl_item_ratings (
 item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
 label TEXT NOT NULL CHECK(length(label) BETWEEN 1 AND 32),
 age INTEGER CHECK(age BETWEEN 0 AND 21),
 source TEXT NOT NULL CHECK(source IN ('nfo','manual')),
 -- The NFO's label, kept under a manual rating so clearing that falls back
 -- to it at once rather than leaving the title unrated until a scan.
 nfo_label TEXT CHECK(nfo_label IS NULL OR length(nfo_label) BETWEEN 1 AND 32),
 nfo_age INTEGER CHECK(nfo_age BETWEEN 0 AND 21)
);
CREATE TABLE IF NOT EXISTS ovl_parental (
 user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
 max_age INTEGER CHECK(max_age BETWEEN 0 AND 21),
 block_unrated INTEGER NOT NULL DEFAULT 0 CHECK(block_unrated IN (0,1))
);
-- Live TV: M3U tuners with their channels, XMLTV programmes, and the viewers
-- allowed to watch. Additive, like the other ovl_ tables.
CREATE TABLE IF NOT EXISTS ovl_tuners (
 id INTEGER PRIMARY KEY,
 name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 200),
 playlist TEXT NOT NULL CHECK(length(playlist) BETWEEN 1 AND 4096),
 guide TEXT CHECK(guide IS NULL OR length(guide) BETWEEN 1 AND 4096),
 refreshed INTEGER, error TEXT
);
CREATE TABLE IF NOT EXISTS ovl_channels (
 id INTEGER PRIMARY KEY,
 tuner_id INTEGER NOT NULL REFERENCES ovl_tuners(id) ON DELETE CASCADE,
 position INTEGER NOT NULL, guide_id TEXT NOT NULL, name TEXT NOT NULL,
 number TEXT NOT NULL, logo TEXT NOT NULL, grp TEXT NOT NULL, url TEXT NOT NULL,
 UNIQUE(tuner_id,position)
);
CREATE TABLE IF NOT EXISTS ovl_programmes (
 tuner_id INTEGER NOT NULL REFERENCES ovl_tuners(id) ON DELETE CASCADE,
 guide_id TEXT NOT NULL, start INTEGER NOT NULL, stop INTEGER NOT NULL,
 title TEXT NOT NULL, description TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ovl_programmes_window ON ovl_programmes(tuner_id,guide_id,stop,start);
CREATE TABLE IF NOT EXISTS ovl_livetv_access (
 user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE
);
-- Per-account favourites and star ratings (1 to 5). Additive.
CREATE TABLE IF NOT EXISTS ovl_user_items (
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0,1)),
 stars INTEGER CHECK(stars BETWEEN 1 AND 5),
 updated INTEGER NOT NULL,
 PRIMARY KEY(user_id,item_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_user_items_favorites ON ovl_user_items(user_id,item_id) WHERE favorite=1;
-- Per-account client preferences: one bounded JSON object. Additive.
CREATE TABLE IF NOT EXISTS ovl_preferences (
 user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
 data TEXT NOT NULL CHECK(length(data) <= 8192 AND json_valid(data) AND json_type(data)='object')
);
-- DVR recordings of Live TV channels. channel_id has no foreign key: a
-- recording outlives its channel. file is a name inside the folder it was
-- recorded into (folder: that folder's resolved path), never a path.
-- Additive.
CREATE TABLE IF NOT EXISTS ovl_recordings (
 id INTEGER PRIMARY KEY,
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 channel_id INTEGER NOT NULL,
 channel_name TEXT NOT NULL CHECK(length(channel_name) <= 200),
 title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
 start INTEGER NOT NULL,
 stop INTEGER NOT NULL CHECK(stop > start),
 status TEXT NOT NULL CHECK(status IN ('scheduled','recording','completed','failed','cancelled','interrupted')),
 file TEXT CHECK(file IS NULL OR (length(file) BETWEEN 1 AND 255 AND instr(file,'/')=0 AND instr(file,'\')=0)),
 folder TEXT CHECK(folder IS NULL OR length(folder) BETWEEN 1 AND 4096),
 bytes INTEGER NOT NULL DEFAULT 0,
 error TEXT CHECK(error IS NULL OR length(error) <= 500),
 created INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ovl_recordings_due ON ovl_recordings(status,start);
CREATE INDEX IF NOT EXISTS ovl_recordings_user ON ovl_recordings(user_id,start);
-- ovl_recordings_folder is created in db.rs, after a table made before the
-- folder column was added has gained it.
-- A title's year and genres, from its NFO or file name, kept by the scan.
-- Additive: older builds ignore them.
CREATE TABLE IF NOT EXISTS ovl_item_details (
 item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
 year INTEGER NOT NULL CHECK(year BETWEEN 1800 AND 2200)
);
CREATE INDEX IF NOT EXISTS ovl_item_details_year ON ovl_item_details(year,item_id);
CREATE TABLE IF NOT EXISTS ovl_item_genres (
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 genre TEXT NOT NULL COLLATE NOCASE CHECK(length(genre) BETWEEN 1 AND 64),
 PRIMARY KEY(item_id,genre)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_item_genres_genre ON ovl_item_genres(genre,item_id);
-- A title's studios from its NFO's <studio>, kept like its genres.
CREATE TABLE IF NOT EXISTS ovl_item_studios (
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 studio TEXT NOT NULL COLLATE NOCASE CHECK(length(studio) BETWEEN 1 AND 64),
 PRIMARY KEY(item_id,studio)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_item_studios_studio ON ovl_item_studios(studio,item_id);
-- A title's cast and crew from its NFO, in the NFO's order.
CREATE TABLE IF NOT EXISTS ovl_item_people (
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 position INTEGER NOT NULL CHECK(position BETWEEN 0 AND 49),
 kind TEXT NOT NULL CHECK(kind IN ('actor','director','writer')),
 name TEXT NOT NULL COLLATE NOCASE CHECK(length(name) BETWEEN 1 AND 128),
 role TEXT NOT NULL CHECK(length(role) <= 128),
 PRIMARY KEY(item_id,position)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_item_people_name ON ovl_item_people(name,item_id);
-- Per-library settings. A library with no row is in scheduled scans.
CREATE TABLE IF NOT EXISTS ovl_library_settings (
 library_id INTEGER PRIMARY KEY REFERENCES libraries(id) ON DELETE CASCADE,
 scheduled INTEGER NOT NULL DEFAULT 1 CHECK(scheduled IN (0,1))
);
-- A list shared with chosen accounts only, readable by them and its owner.
-- Such a list has no row in ovl_list_shares, so a build without this table
-- keeps it private rather than showing it to every account.
CREATE TABLE IF NOT EXISTS ovl_list_readers (
 list_id INTEGER NOT NULL REFERENCES ovl_lists(id) ON DELETE CASCADE,
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 PRIMARY KEY(list_id,user_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_list_readers_user ON ovl_list_readers(user_id,list_id);
-- Lists limited to named accounts, kept even when every named account is
-- gone, so a save that does not name readers never opens such a list to
-- every account. A share-with-everyone row wins over it.
CREATE TABLE IF NOT EXISTS ovl_list_limited (
 list_id INTEGER PRIMARY KEY REFERENCES ovl_lists(id) ON DELETE CASCADE
);
-- Photo libraries: a v1 `libraries` row (kind 'movie', which older builds
-- understand) marked here. Their scans index pictures, titled by file name.
CREATE TABLE IF NOT EXISTS ovl_photo_libraries (
 library_id INTEGER PRIMARY KEY REFERENCES libraries(id) ON DELETE CASCADE
);
-- Music video libraries: a v1 `libraries` row (kind 'movie': older builds
-- index and play the same videos as films) marked here.
CREATE TABLE IF NOT EXISTS ovl_musicvideo_libraries (
 library_id INTEGER PRIMARY KEY REFERENCES libraries(id) ON DELETE CASCADE
);
-- A title's artists from its NFO `<artist>`, in the NFO's order. Kept apart
-- from `ovl_item_people`, whose kinds older databases fix by a CHECK.
CREATE TABLE IF NOT EXISTS ovl_item_artists (
 item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
 position INTEGER NOT NULL CHECK(position BETWEEN 0 AND 49),
 name TEXT NOT NULL COLLATE NOCASE CHECK(length(name) BETWEEN 1 AND 128),
 PRIMARY KEY(item_id,position)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_item_artists_name ON ovl_item_artists(name,item_id);
-- Groups of accounts, kept by administrators, that a list can be shared
-- with. A list shared with groups is marked in ovl_list_limited and has no
-- row in ovl_list_shares, so a build without these tables keeps it private.
-- Its group rows hang from that mark: an older build that stops sharing it,
-- or shares it with everyone, deletes the mark and so the group rows, which
-- cannot then come back with a newer build. Ids are never reused.
CREATE TABLE IF NOT EXISTS ovl_groups (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK(length(name) BETWEEN 1 AND 64)
);
CREATE TABLE IF NOT EXISTS ovl_group_members (
 group_id INTEGER NOT NULL REFERENCES ovl_groups(id) ON DELETE CASCADE,
 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 PRIMARY KEY(group_id,user_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_group_members_user ON ovl_group_members(user_id,group_id);
CREATE TABLE IF NOT EXISTS ovl_list_groups (
 list_id INTEGER NOT NULL REFERENCES ovl_list_limited(list_id) ON DELETE CASCADE,
 group_id INTEGER NOT NULL REFERENCES ovl_groups(id) ON DELETE CASCADE,
 PRIMARY KEY(list_id,group_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ovl_list_groups_group ON ovl_list_groups(group_id,list_id);
-- The version of a picture whose EXIF block was last read, and the year
-- read from it, so a scan reads only new or changed pictures and can put a
-- year back that an older build's scan removed.
CREATE TABLE IF NOT EXISTS ovl_photo_exif (
 file_id INTEGER PRIMARY KEY REFERENCES media_files(id) ON DELETE CASCADE,
 mtime INTEGER NOT NULL,
 size INTEGER NOT NULL,
 year INTEGER CHECK(year BETWEEN 1800 AND 2200)
);
