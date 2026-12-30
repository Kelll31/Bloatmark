-- Only for test vectors. Production schema is specified in the task.
PRAGMA foreign_keys=ON;
CREATE TABLE series (
 id INTEGER PRIMARY KEY,
 app_id TEXT NOT NULL, version TEXT NOT NULL,
 sha256 TEXT NOT NULL CHECK(length(sha256)=64),
 environment TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind='synthetic'),
 UNIQUE(app_id,version,sha256,environment)
) STRICT;
CREATE TABLE trial(
 run_id TEXT PRIMARY KEY, series_id INTEGER NOT NULL REFERENCES series(id),
 baseline_id TEXT NOT NULL UNIQUE,
 status TEXT NOT NULL CHECK(status IN('complete','partial','failed'))
) STRICT;
CREATE TABLE observation(
 run_id TEXT NOT NULL REFERENCES trial(run_id),
 metric TEXT NOT NULL, value INTEGER CHECK(value IS NULL OR value>=0),
 PRIMARY KEY(run_id,metric)
) STRICT;
CREATE VIEW eligible AS
SELECT t.series_id,o.metric,count(o.value) AS n
FROM trial t JOIN observation o USING(run_id)
WHERE t.status='complete' GROUP BY t.series_id,o.metric HAVING count(o.value)>=3;
