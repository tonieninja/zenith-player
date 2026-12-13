-- baza z Zenitha 4.8.0: schemat z tamtego wydania i po kilka wierszy
CREATE TABLE plays(
  id INTEGER PRIMARY KEY,
  video_id TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  album TEXT,
  duration REAL,
  listened REAL NOT NULL DEFAULT 0,
  at INTEGER NOT NULL,
  source TEXT NOT NULL DEFAULT 'zenith',
  skipped INTEGER NOT NULL DEFAULT 0,
  artist_key TEXT NOT NULL,
  title_key TEXT NOT NULL
);
CREATE INDEX plays_at ON plays(at);
CREATE INDEX plays_video ON plays(video_id);
CREATE UNIQUE INDEX plays_import ON plays(source, at, title_key) WHERE source <> 'zenith';
CREATE TABLE ratings(
  video_id TEXT PRIMARY KEY,
  rating INTEGER NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  artist_key TEXT NOT NULL DEFAULT '',
  at INTEGER NOT NULL
);
CREATE TABLE lib_tracks(
  video_id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  album TEXT,
  duration REAL,
  cover TEXT,
  added_at INTEGER NOT NULL,
  artist_key TEXT NOT NULL
);
CREATE TABLE lib_tags(
  video_id TEXT NOT NULL,
  tag TEXT NOT NULL,
  PRIMARY KEY(video_id, tag)
);
CREATE INDEX lib_tags_tag ON lib_tags(tag);
CREATE TABLE lib_collections(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  folder TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
CREATE TABLE lib_collection_items(
  collection_id INTEGER NOT NULL,
  video_id TEXT NOT NULL,
  pos INTEGER NOT NULL,
  PRIMARY KEY(collection_id, video_id)
);
CREATE TABLE local_files(
  path TEXT PRIMARY KEY,
  artist TEXT NOT NULL,
  title TEXT NOT NULL,
  album TEXT,
  duration REAL,
  mtime INTEGER NOT NULL,
  artist_key TEXT NOT NULL,
  title_key TEXT NOT NULL
);
CREATE INDEX local_files_keys ON local_files(artist_key, title_key);
CREATE INDEX plays_track ON plays(artist_key, title_key, at);
PRAGMA user_version=1;

INSERT INTO plays(video_id,title,artist,album,duration,listened,at,source,skipped,artist_key,title_key) VALUES
  ('aaaaaaaaaaa','First','Alpha','Album',200,190,1760000000000,'zenith',0,'alpha','first'),
  ('bbbbbbbbbbb','Second','Beta',NULL,NULL,12,1760000300000,'zenith',1,'beta','second'),
  ('','Third','Gamma',NULL,180,180,1760000600000,'lastfm',0,'gamma','third');
INSERT INTO ratings(video_id,rating,title,artist_key,at) VALUES
  ('aaaaaaaaaaa',1,'First','alpha',1760000000000),
  ('bbbbbbbbbbb',-1,'Second','beta',1760000300000);
INSERT INTO lib_tracks VALUES('aaaaaaaaaaa','First','Alpha','Album',200,NULL,1760000000000,'alpha');
INSERT INTO lib_tags VALUES('aaaaaaaaaaa','gym');
INSERT INTO lib_collections VALUES(7,'Morning','Moods',1760000000000);
INSERT INTO lib_collection_items VALUES(7,'aaaaaaaaaaa',0);
INSERT INTO local_files VALUES('C:/Music/first.flac','Alpha','First','Album',200,1760000000,'alpha','first');
