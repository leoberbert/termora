// SPDX-License-Identifier: GPL-3.0-only

//! SQL for the sent commands, run on the session database thread.

use super::{Destination, Entry, Outcome, Retention};
use crate::sessions::store::StoreError;
use rusqlite::{Connection, params};

/// Every stored entry, newest first, and the local dates of today and
/// yesterday.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub entries: Vec<Entry>,
    pub today: String,
    pub yesterday: String,
}

pub fn load(connection: &Connection) -> Result<Loaded, StoreError> {
    let (today, yesterday) = connection.query_row(
        "SELECT date('now', 'localtime'), date('now', 'localtime', '-1 day')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut entries = connection
        .prepare(
            "SELECT id, command, sent_at, mode,
                    strftime('%Y-%m-%d', sent_at, 'unixepoch', 'localtime'),
                    strftime('%H:%M:%S', sent_at, 'unixepoch', 'localtime')
             FROM command_history ORDER BY id DESC",
        )?
        .query_map([], |r| {
            Ok(Entry {
                id: r.get(0)?,
                command: r.get(1)?,
                sent_at: r.get(2)?,
                broadcast: r.get::<_, String>(3)? == "broadcast",
                day: r.get(4)?,
                time: r.get(5)?,
                targets: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut targets = connection.prepare(
        "SELECT history_id, name, host, port, username, production, details, outcome
         FROM command_history_targets ORDER BY history_id DESC, position",
    )?;
    let targets = targets.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            Destination {
                name: r.get(1)?,
                host: r.get(2)?,
                port: r.get(3)?,
                user: r.get(4)?,
                production: r.get(5)?,
                details: r.get(6)?,
                outcome: Outcome::parse(&r.get::<_, String>(7)?),
            },
        ))
    })?;
    // Both lists are in the same order.
    let mut index = 0;
    for target in targets {
        let (id, target) = target?;
        while entries.get(index).is_some_and(|e| e.id > id) {
            index += 1;
        }
        if let Some(entry) = entries.get_mut(index).filter(|e| e.id == id) {
            entry.targets.push(target);
        }
    }
    Ok(Loaded {
        entries,
        today,
        yesterday,
    })
}

/// Stores a send with its destinations, then applies the retention.
pub fn record(
    connection: &mut Connection,
    entry: &Entry,
    retention: Retention,
) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    tx.execute(
        "INSERT INTO command_history (command, sent_at, mode) VALUES (?1, ?2, ?3)",
        params![
            entry.command,
            entry.sent_at,
            if entry.broadcast {
                "broadcast"
            } else {
                "single"
            }
        ],
    )?;
    let id = tx.last_insert_rowid();
    for (position, t) in entry.targets.iter().enumerate() {
        tx.execute(
            "INSERT INTO command_history_targets
                 (history_id, position, name, host, port, username, production, details, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                position as i64,
                t.name,
                t.host,
                t.port,
                t.user,
                t.production,
                t.details,
                t.outcome.as_str()
            ],
        )?;
    }
    drop_old(&tx, retention)?;
    tx.commit()?;
    Ok(())
}

fn drop_old(connection: &Connection, retention: Retention) -> Result<usize, StoreError> {
    let expired = connection.execute(
        "DELETE FROM command_history
         WHERE sent_at < CAST(strftime('%s', 'now') AS INTEGER) - ?1 * 86400",
        [retention.days],
    )?;
    let excess = connection.execute(
        "DELETE FROM command_history WHERE id <= (
             SELECT id FROM command_history ORDER BY id DESC LIMIT 1 OFFSET ?1
         )",
        [retention.entries],
    )?;
    Ok(expired + excess)
}

/// Applies the retention outside a send.
pub fn prune(connection: &mut Connection, retention: Retention) -> Result<(), StoreError> {
    if drop_old(connection, retention)? > 0 {
        forget_journal(connection)?;
    }
    Ok(())
}

pub fn delete(connection: &mut Connection, id: i64) -> Result<usize, StoreError> {
    let deleted = connection.execute("DELETE FROM command_history WHERE id = ?1", [id])?;
    forget_journal(connection)?;
    Ok(deleted)
}

/// Deletes every entry and returns how many there were.
pub fn clear(connection: &mut Connection) -> Result<usize, StoreError> {
    let deleted = connection.execute("DELETE FROM command_history", [])?;
    forget_journal(connection)?;
    Ok(deleted)
}

/// Deleted rows are overwritten in the database (`secure_delete`), but the
/// write-ahead log may still hold them; this empties it. Best effort: copies
/// in backups, snapshots or the storage device are out of reach.
fn forget_journal(connection: &Connection) -> Result<(), StoreError> {
    connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{super::sample, *};
    use crate::sessions::store::{open, prepare};

    const KEEP: Retention = Retention {
        days: 30,
        entries: 1000,
    };

    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn entry(command: &str, age_days: i64) -> Entry {
        Entry {
            sent_at: now() - age_days * 86400,
            ..sample(command, &[("web-01", true, Outcome::Queued)])
        }
    }

    fn commands(connection: &Connection) -> Vec<String> {
        load(connection)
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.command)
            .collect()
    }

    #[test]
    fn a_send_is_one_entry_with_its_destinations_in_order() {
        let mut db = prepare(Connection::open_in_memory().unwrap()).unwrap();
        let sent = Entry {
            sent_at: now(),
            ..sample(
                "uptime",
                &[
                    ("web-02", true, Outcome::Queued),
                    ("local", false, Outcome::Failed),
                    ("app", false, Outcome::Skipped),
                ],
            )
        };
        record(&mut db, &entry("older", 0), KEEP).unwrap();
        record(&mut db, &sent, KEEP).unwrap();
        let loaded = load(&db).unwrap();
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].targets, sent.targets);
        assert!(loaded.entries[0].broadcast);
        assert_eq!(loaded.entries[1].targets.len(), 1);
        assert_eq!(loaded.entries[0].day, loaded.today);
    }

    #[test]
    fn retention_applies_whichever_limit_comes_first() {
        let mut db = prepare(Connection::open_in_memory().unwrap()).unwrap();
        for (command, age) in [("a", 40), ("b", 20), ("c", 1), ("d", 0)] {
            record(
                &mut db,
                &entry(command, age),
                Retention {
                    days: 365,
                    entries: 1000,
                },
            )
            .unwrap();
        }
        prune(&mut db, KEEP).unwrap();
        assert_eq!(commands(&db), ["d", "c", "b"]);
        let two = Retention {
            days: 30,
            entries: 2,
        };
        record(&mut db, &entry("e", 0), two).unwrap();
        assert_eq!(commands(&db), ["e", "d"]);
        let orphans: i64 = db
            .query_row("SELECT count(*) FROM command_history_targets", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(orphans, 2, "destinations go with their entry");
    }

    #[test]
    fn a_pending_send_does_not_come_back_after_clearing() {
        use cosmic::iced::futures::executor::block_on;
        let dir = std::env::temp_dir().join(format!("termora-order-{}", std::process::id()));
        let db = crate::sessions::store::Store::start(Some(dir.join("sessions.db")));
        // Queued together, like a send right before the user clears.
        let recorded = db.run(|c| record(c, &entry("uptime", 0), KEEP));
        let cleared = db.run(clear);
        let loaded = db.run(|c| load(c));
        let loaded = block_on(loaded);
        assert!(block_on(recorded).is_ok());
        assert_eq!(block_on(cleared), Ok(1));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(loaded.unwrap().entries.is_empty());
    }

    #[test]
    fn deleted_text_leaves_the_files_and_nothing_else_is_touched() {
        let dir = std::env::temp_dir().join(format!("termora-history-{}", std::process::id()));
        let path = dir.join("sessions.db");
        let mut db = open(&path).unwrap();
        crate::commands::store::add_all(&mut db, &crate::commands::examples()).unwrap();
        let marker = "echo unmistakable-marker-7281";
        record(&mut db, &entry(marker, 0), KEEP).unwrap();
        record(&mut db, &entry("uptime", 0), KEEP).unwrap();
        let found = || {
            std::fs::read_dir(&dir).unwrap().any(|file| {
                std::fs::read(file.unwrap().path())
                    .unwrap()
                    .windows(marker.len())
                    .any(|w| w == marker.as_bytes())
            })
        };
        assert!(found());
        let id = load(&db).unwrap().entries[1].id;
        assert_eq!(delete(&mut db, id).unwrap(), 1);
        let gone = !found();
        let left = commands(&db);
        let cleared = clear(&mut db).unwrap();
        let library = crate::commands::store::load(&db).unwrap().commands.len();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(gone);
        assert_eq!(left, ["uptime"]);
        assert_eq!(cleared, 1);
        assert_eq!(library, 9);
    }
}
