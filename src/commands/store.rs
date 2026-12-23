// SPDX-License-Identifier: GPL-3.0-only

//! SQL for the command library, run on the session database thread.

use super::{CommandDraft, DESCRIPTION_LIMIT, Library, NAME_LIMIT, SavedCommand, check};
use crate::sessions::{
    Folder,
    store::{NOW, StoreError, create_folder_in, ensure_folder_exists, new_id, update_folder_in},
};
use rusqlite::{Connection, OptionalExtension, params};

const FOLDERS: &str = "command_folders";

pub fn load(connection: &Connection) -> Result<Library, StoreError> {
    let folders = connection
        .prepare("SELECT id, parent_id, name FROM command_folders ORDER BY id")?
        .query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let commands = connection
        .prepare(
            "SELECT id, folder_id, name, description, command, favorite
             FROM commands ORDER BY id",
        )?
        .query_map([], |r| {
            Ok(SavedCommand {
                id: r.get(0)?,
                folder_id: r.get(1)?,
                name: r.get(2)?,
                description: r.get(3)?,
                command: r.get(4)?,
                favorite: r.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Library { folders, commands })
}

fn validate(draft: &CommandDraft) -> Result<CommandDraft, StoreError> {
    let name = draft.name.trim();
    let description = draft.description.trim();
    if name.is_empty()
        || name.chars().count() > NAME_LIMIT
        || name.chars().any(char::is_control)
        || description.chars().count() > DESCRIPTION_LIMIT
    {
        return Err(StoreError::Invalid(
            "The name or the description is not valid".into(),
        ));
    }
    if let Some(problem) = check(&draft.command) {
        return Err(StoreError::Invalid(problem.message()));
    }
    Ok(CommandDraft {
        folder_id: draft.folder_id.clone(),
        name: name.to_string(),
        description: description.to_string(),
        command: draft.command.clone(),
        favorite: draft.favorite,
    })
}

fn insert(connection: &Connection, draft: &CommandDraft) -> Result<String, StoreError> {
    let draft = validate(draft)?;
    ensure_folder_exists(connection, FOLDERS, draft.folder_id.as_deref())?;
    let id = new_id(connection)?;
    connection.execute(
        &format!(
            "INSERT INTO commands
                 (id, folder_id, name, description, command, favorite, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, {NOW}, {NOW})"
        ),
        params![
            id,
            draft.folder_id,
            draft.name,
            draft.description,
            draft.command,
            draft.favorite
        ],
    )?;
    Ok(id)
}

/// Creates a command, or changes the one with this `id`. Returns its id.
pub fn save(
    connection: &mut Connection,
    id: Option<&str>,
    draft: &CommandDraft,
) -> Result<String, StoreError> {
    let tx = connection.transaction()?;
    let id = match id {
        None => insert(&tx, draft)?,
        Some(id) => {
            let draft = validate(draft)?;
            ensure_folder_exists(&tx, FOLDERS, draft.folder_id.as_deref())?;
            let changed = tx.execute(
                &format!(
                    "UPDATE commands SET folder_id = ?2, name = ?3, description = ?4,
                                         command = ?5, favorite = ?6, updated_at = {NOW}
                     WHERE id = ?1"
                ),
                params![
                    id,
                    draft.folder_id,
                    draft.name,
                    draft.description,
                    draft.command,
                    draft.favorite
                ],
            )?;
            if changed == 0 {
                return Err(gone());
            }
            id.to_string()
        }
    };
    tx.commit()?;
    Ok(id)
}

fn gone() -> StoreError {
    StoreError::Invalid(crate::fl!("commands-gone"))
}

/// Copies a command under a new id, not a favorite: `Name (2)`, `Name (3)`, …
pub fn duplicate(connection: &mut Connection, id: &str) -> Result<String, StoreError> {
    let tx = connection.transaction()?;
    let original = tx
        .query_row(
            "SELECT folder_id, name, description, command FROM commands WHERE id = ?1",
            [id],
            |r| {
                Ok(CommandDraft {
                    folder_id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    command: r.get(3)?,
                    favorite: false,
                })
            },
        )
        .optional()?
        .ok_or_else(gone)?;
    let mut n = 2;
    let name = loop {
        let suffix = format!(" ({n})");
        // The copy of a name at the limit still fits it.
        let base: String = original
            .name
            .chars()
            .take(NAME_LIMIT - suffix.len())
            .collect();
        let name = base + &suffix;
        let taken: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE folder_id IS ?1 AND name = ?2)",
            params![original.folder_id, name],
            |r| r.get(0),
        )?;
        if !taken {
            break name;
        }
        n += 1;
    };
    let id = insert(&tx, &CommandDraft { name, ..original })?;
    tx.commit()?;
    Ok(id)
}

pub fn set_favorite(
    connection: &mut Connection,
    id: &str,
    favorite: bool,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE commands SET favorite = ?2 WHERE id = ?1",
        params![id, favorite],
    )?;
    Ok(())
}

pub fn move_to(
    connection: &mut Connection,
    id: &str,
    folder: Option<&str>,
) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    ensure_folder_exists(&tx, FOLDERS, folder)?;
    tx.execute(
        &format!("UPDATE commands SET folder_id = ?2, updated_at = {NOW} WHERE id = ?1"),
        params![id, folder],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn delete(connection: &mut Connection, id: &str) -> Result<(), StoreError> {
    connection.execute("DELETE FROM commands WHERE id = ?1", [id])?;
    Ok(())
}

/// Creates a folder, or renames and moves the one with this `id`.
pub fn save_folder(
    connection: &mut Connection,
    id: Option<&str>,
    parent: Option<&str>,
    name: &str,
) -> Result<String, StoreError> {
    match id {
        None => create_folder_in(connection, FOLDERS, parent, name),
        Some(id) => {
            update_folder_in(connection, FOLDERS, id, parent, name).map(|()| id.to_string())
        }
    }
}

/// Deletes a folder with everything below it.
pub fn delete_folder(connection: &mut Connection, id: &str) -> Result<(), StoreError> {
    connection.execute("DELETE FROM command_folders WHERE id = ?1", [id])?;
    Ok(())
}

/// Adds folders with commands in one transaction.
pub fn add_all(
    connection: &mut Connection,
    folders: &[(String, Vec<CommandDraft>)],
) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    for (name, commands) in folders {
        let folder = new_id(&tx)?;
        tx.execute(
            "INSERT INTO command_folders (id, parent_id, name) VALUES (?1, NULL, ?2)",
            params![folder, name],
        )?;
        for draft in commands {
            insert(
                &tx,
                &CommandDraft {
                    folder_id: Some(folder.clone()),
                    ..draft.clone()
                },
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::store::prepare;

    fn database() -> Connection {
        prepare(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn draft(folder: Option<&str>, name: &str, command: &str) -> CommandDraft {
        CommandDraft {
            folder_id: folder.map(Into::into),
            name: name.into(),
            command: command.into(),
            ..CommandDraft::default()
        }
    }

    #[test]
    fn commands_keep_their_id_across_changes_and_reopening() {
        let dir = std::env::temp_dir().join(format!("termora-commands-{}", std::process::id()));
        let path = dir.join("sessions.db");
        let id = {
            let mut db = crate::sessions::store::open(&path).unwrap();
            let folder = save_folder(&mut db, None, None, "Linux").unwrap();
            let id = save(&mut db, None, &draft(Some(&folder), "Disk", "df -h")).unwrap();
            let changed = CommandDraft {
                favorite: true,
                ..draft(None, "Disks", "df -hT")
            };
            assert_eq!(save(&mut db, Some(&id), &changed).unwrap(), id);
            id
        };
        let library = load(&crate::sessions::store::open(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(library.folders.len(), 1);
        let saved = library.command(&id).unwrap();
        assert_eq!(
            (saved.name.as_str(), saved.command.as_str()),
            ("Disks", "df -hT")
        );
        assert!(saved.favorite && saved.folder_id.is_none());
    }

    #[test]
    fn unsendable_commands_and_repeated_names_are_rejected() {
        let mut db = database();
        for command in ["", "a\nb", "a\u{1b}[A", "x\u{202e}y"] {
            assert!(matches!(
                save(&mut db, None, &draft(None, "Bad", command)),
                Err(StoreError::Invalid(_))
            ));
        }
        assert!(save(&mut db, None, &draft(None, &"n".repeat(121), "ls")).is_err());
        save(&mut db, None, &draft(None, "List", "ls")).unwrap();
        assert!(matches!(
            save(&mut db, None, &draft(None, "List", "ls -l")),
            Err(StoreError::Invalid(_))
        ));
        assert_eq!(load(&db).unwrap().commands.len(), 1);
    }

    #[test]
    fn copies_get_a_new_id_and_a_name_within_the_limit() {
        let mut db = database();
        let name = "ç".repeat(NAME_LIMIT);
        let original = CommandDraft {
            favorite: true,
            ..draft(None, &name, "ls")
        };
        let id = save(&mut db, None, &original).unwrap();
        let first = duplicate(&mut db, &id).unwrap();
        let second = duplicate(&mut db, &id).unwrap();
        let library = load(&db).unwrap();
        assert_eq!(library.commands.len(), 3);
        assert!(first != id && first != second);
        let copy = library.command(&first).unwrap();
        assert!(!copy.favorite);
        assert_eq!(copy.name.chars().count(), NAME_LIMIT);
    }

    #[test]
    fn deleting_a_folder_takes_its_contents_only() {
        let mut db = database();
        let parent = save_folder(&mut db, None, None, "A").unwrap();
        let child = save_folder(&mut db, None, Some(&parent), "B").unwrap();
        save(&mut db, None, &draft(Some(&child), "Inside", "ls")).unwrap();
        let kept = save(&mut db, None, &draft(None, "Outside", "ls")).unwrap();
        assert!(
            save_folder(&mut db, Some(&parent), Some(&child), "A").is_err(),
            "a folder cannot go into its own child"
        );
        move_to(&mut db, &kept, Some(&child)).unwrap();
        move_to(&mut db, &kept, None).unwrap();
        delete_folder(&mut db, &parent).unwrap();
        let library = load(&db).unwrap();
        assert!(library.folders.is_empty());
        assert_eq!(library.commands.len(), 1);
        assert_eq!(library.commands[0].id, kept);
    }

    #[test]
    fn examples_are_valid() {
        let mut db = database();
        add_all(&mut db, &super::super::examples()).unwrap();
        assert_eq!(load(&db).unwrap().commands.len(), 9);
    }
}
