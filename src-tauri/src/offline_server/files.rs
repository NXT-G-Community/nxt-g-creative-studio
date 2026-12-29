//! File methods: reading and saving file data, libraries, saved versions, trash and thumbnails.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::engine::Engine;
use super::fault::{Fault, Outcome};
use super::rpc::{self, Params, Reply, file_entry, file_permissions};
use super::store::{
    self, FILE_MIGRATIONS, FILE_VERSION, FileFilter, FileRow, ProjectRow, TRASH_MILLIS, names_json, now_millis,
    unpack, uuid_at,
};
use super::transit::Transit;
use super::{binfile, changes, media, tokens};

/// Features of new files (`app.common.features`).
pub const DEFAULT_FEATURES: &[&str] = &[
    "fdata/path-data",
    "design-tokens/v1",
    "variants/v1",
    "layout/grid",
    "components/v2",
    "fdata/shape-data-type",
];
/// Features of the local team. They also switch on parts of the interface, like the WebAssembly canvas.
pub const TEAM_FEATURES: &[&str] = &[
    "fdata/path-data",
    "fdata/shape-data-type",
    "design-tokens/v1",
    "variants/v1",
    "layout/grid",
    "components/v2",
    "styles/v2",
    "plugins/runtime",
    "tokens/numeric-input",
    "render-wasm/v1",
    "text-editor-wasm/v1-html-paste",
];
/// Features that only describe the running interface and are never stored in a file.
const FRONTEND_FEATURES: &[&str] = &[
    "styles/v2",
    "plugins/runtime",
    "text-editor/v2-html-paste",
    "text-editor/v2",
    "text-editor-wasm/v1",
    "text-editor-wasm/v1-html-paste",
    "tokens/numeric-input",
    "render-wasm/v1",
];
/// Storage formats of the Penpot backend; this server stores plain data.
const BACKEND_FEATURES: &[&str] = &["fdata/pointer-map", "fdata/objects-map"];

/// The features that belong into a file, without duplicates and in a stable order.
pub fn storable_features<S: AsRef<str>>(features: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut kept: Vec<String> = features
        .into_iter()
        .map(|name| name.as_ref().to_owned())
        .filter(|name| !FRONTEND_FEATURES.contains(&name.as_str()) && !BACKEND_FEATURES.contains(&name.as_str()))
        .filter(|name| !name.starts_with("ephimeral/"))
        .collect();
    kept.sort();
    kept.dedup();
    kept
}

/// A file as `get-file` answers it, without `:data`.
fn file_head(file: &FileRow, team_id: Uuid) -> Transit {
    let mut head = file_entry(file, team_id);
    head.set("version", file.version);
    let mut features: Vec<&str> = file.features.iter().map(String::as_str).chain(TEAM_FEATURES.iter().copied()).collect();
    features.sort_unstable();
    features.dedup();
    head.set("features", Transit::set_of(features));
    head.set("has-media-trimmed", false);
    head.set("comment-thread-seqn", 0);
    if let Some(until) = file.ignore_sync_until {
        head.set("ignore-sync-until", Transit::Instant(until));
    }
    head
}

fn full_file(engine: &Engine, connection: &Connection, file: &FileRow, team_id: Uuid) -> Outcome<Transit> {
    let data = engine.store.file_data(connection, file)?;
    let mut whole = file_head(file, team_id);
    let migrations = Transit::vector(file.migrations.iter().map(String::as_str));
    whole.set("migrations", Transit::tagged("ordered-set", migrations));
    whole.set("permissions", file_permissions());
    whole.set("data", Transit::clone(&data));
    Ok(whole)
}

pub fn create(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (project_id, name) = (params.uuid("project-id")?, params.name("name")?);
    let id = create_file(engine, project_id, &name, params.flag("is-shared"))?;
    engine.store.read(|connection| {
        let team_id = rpc::read_profile(connection)?.team_id;
        full_file(engine, connection, &store::live_file(connection, id)?, team_id)
    })
}

pub fn create_file(engine: &Engine, project_id: Uuid, name: &str, is_shared: bool) -> Outcome<Uuid> {
    let id = Uuid::new_v4();
    let data = changes::empty_file_data(id, Uuid::new_v4());
    let now = now_millis();
    let file = FileRow {
        id,
        project_id,
        name: name.to_owned(),
        revn: 0,
        vern: 0,
        version: FILE_VERSION,
        features: storable_features(DEFAULT_FEATURES.iter().copied()),
        migrations: FILE_MIGRATIONS.iter().map(|name| (*name).to_owned()).collect(),
        is_shared,
        ignore_sync_until: None,
        created_at: now,
        modified_at: now,
        deleted_at: None,
        thumbnail_id: None,
    };
    engine.store.write(|tx| {
        store::live_project(tx, project_id)?;
        store::insert_file(tx, &file, &data)
    })?;
    Ok(id)
}

pub fn get(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let id = params.uuid("id")?;
    engine.store.read(|connection| {
        let team_id = rpc::read_profile(connection)?.team_id;
        full_file(engine, connection, &store::readable_file(connection, id)?, team_id)
    })
}

pub fn info(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let id = params.uuid("id")?;
    let file = engine.store.read(|connection| store::find_file(connection, id))?;
    let file = file.ok_or_else(|| Fault::not_found("file", id))?;
    Ok(Transit::map([
        ("id", Transit::Uuid(file.id)),
        ("deleted-at", file.deleted_at.map_or(Transit::Nil, Transit::Instant)),
    ]))
}

// --- saving

/// The changes of one `update-file` request, split into the commits the editor made.
struct Commit<'a> {
    id: Option<Uuid>,
    changes: &'a [Transit],
}

fn commits(params: &Params) -> Outcome<Vec<Commit<'_>>> {
    let invalid = || Fault::validation("params-validation", "the changes are missing or invalid");
    if let Some(groups) = params.get("changes-with-metadata") {
        let groups = groups.items().ok_or_else(invalid)?;
        return groups
            .iter()
            .map(|group| {
                let changes = group.get("changes").and_then(Transit::items).ok_or_else(invalid)?;
                Ok(Commit { id: group.get("commit-id").and_then(Transit::as_uuid), changes })
            })
            .collect();
    }
    let changes = params.get("changes").and_then(Transit::items).ok_or_else(invalid)?;
    Ok(vec![Commit { id: None, changes }])
}

/// Applies the commits in order on a copy of the current data and saves everything in one transaction.
///
/// When every commit has an id, the commits before a failing one are saved and the answer names the rejected ones;
/// the editor then undoes them and tells the user. This also holds when nothing is left to save: an error instead
/// would stop the saving of every later change. Without the ids one failure rejects the whole request.
pub fn update(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (id, session_id) = (params.uuid("id")?, params.uuid("session-id")?);
    let (revn, vern) = (params.int("revn")?, params.int("vern")?);
    let commits = commits(params)?;
    let partial = !commits.is_empty() && commits.iter().all(|commit| commit.id.is_some());

    struct Saved {
        file: FileRow,
        data: Arc<Transit>,
        /// False when the first commit was rejected; the file is then as before.
        is_saved: bool,
        applied: Vec<Transit>,
        lagged: Transit,
        rejected: Option<Transit>,
    }
    let saved = engine.store.write(|tx| {
        let mut file = store::readable_file(tx, id)?;
        if vern != file.vern {
            return Err(Fault::new(409, "validation", "vern-conflict", "a different version of the file was restored")
                .with("context", Transit::map([("incoming-vern", vern), ("stored-vern", file.vern)])));
        }
        if revn > file.revn {
            return Err(Fault::validation("revn-conflict", "the file was changed by someone else")
                .with("context", Transit::map([("incoming-revn", revn), ("stored-revn", file.revn)])));
        }
        let base = engine.store.file_data(tx, &file)?;
        let mut data = Transit::clone(&base);
        let mut failure = None;
        for (index, commit) in commits.iter().enumerate() {
            if let Err(error) = changes::apply(&mut data, commit.changes) {
                failure = Some((index, Fault::from(error)));
                break;
            }
        }
        let mut accepted = commits.len();
        if let Some((index, fault)) = &failure {
            tracing::warn!(file = %id, error = %fault, "changes were rejected");
            if !partial {
                return Err(Fault::validation("referential-integrity", fault.hint.clone()));
            }
            // The failed commit may have changed the copy partly: start again with the valid ones.
            accepted = *index;
            data = Transit::clone(&base);
            for commit in &commits[..accepted] {
                changes::apply(&mut data, commit.changes)?;
            }
        }
        let mut applied = Vec::new();
        let is_saved = failure.is_none() || accepted > 0;
        if is_saved {
            applied.extend(commits[..accepted].iter().flat_map(|commit| commit.changes.iter().cloned()));
            binfile::own_media(tx, id, &mut data)?;
            let history = Transit::Vector(applied);
            store::save_revision(tx, &file, session_id, &history, &data)?;
            applied = history.into_items().unwrap_or_default();
            let features = storable_features(params.names("features").iter().chain(&file.features));
            if features != file.features {
                tx.execute(
                    "UPDATE file SET features = ?2 WHERE id = ?1",
                    params![id.to_string(), names_json(&features)],
                )?;
                file.features = features;
            }
        }
        let lagged = store::changes_since(tx, id, revn)?.into_iter().map(|row| {
            Transit::map([
                ("id", Transit::Uuid(row.id)),
                ("revn", Transit::Int(row.revn)),
                ("file-id", Transit::Uuid(id)),
                ("session-id", Transit::Uuid(row.session_id)),
                ("changes", row.changes),
            ])
        });
        let rejected = failure.map(|(_, fault)| {
            let ids = commits[accepted..].iter().filter_map(|commit| commit.id);
            Transit::map([
                ("commit-ids", Transit::vector(ids)),
                ("failed-commit-id", commits[accepted].id.into()),
                ("preexisting-damage?", Transit::Bool(false)),
                (
                    "error",
                    Transit::map([
                        ("type", Transit::kw("validation")),
                        ("code", Transit::kw("referential-integrity")),
                        ("hint", Transit::str(fault.hint)),
                    ]),
                ),
            ])
        });
        let lagged = Transit::Vector(lagged.collect());
        Ok(Saved { file, data: Arc::new(data), is_saved, applied, lagged, rejected })
    })?;

    let Saved { file, data, is_saved, applied, lagged, rejected } = saved;
    if is_saved {
        let new_revn = file.revn + 1;
        engine.store.remember(id, new_revn, file.vern, data);
        if let Err(fault) = notify_change(engine, &file, new_revn, session_id, applied) {
            // The changes are saved; an error here would make the window send them again.
            tracing::warn!(file = %id, error = %fault, "other windows were not told about a change");
        }
    }
    let mut answer = Transit::map([("revn", Transit::Int(file.revn)), ("lagged", lagged)]);
    if let Some(rejected) = rejected {
        answer.set("rejected", rejected);
    }
    Ok(answer)
}

/// Changes that other files see when they use this one as a library.
const LIBRARY_CHANGES: &[&str] = &[
    "add-color",
    "mod-color",
    "del-color",
    "add-media",
    "mod-media",
    "del-media",
    "add-component",
    "mod-component",
    "del-component",
    "restore-component",
    "purge-component",
    "add-typography",
    "mod-typography",
    "del-typography",
    "set-tokens-lib",
    "set-token",
    "set-token-set",
    "set-token-theme",
    "rename-token-set-group",
    "move-token-set",
    "move-token-set-group",
    "set-base-font-size",
    // The main components are shapes on the pages of the library.
    "add-obj",
    "mod-obj",
    "del-obj",
    "reg-objects",
    "mov-objects",
];

fn notify_change(engine: &Engine, file: &FileRow, revn: i64, session_id: Uuid, changes: Vec<Transit>) -> Outcome<()> {
    let profile = engine.store.read(rpc::read_profile)?;
    let message = |kind: &str, changes: Vec<Transit>| {
        Transit::map([
            ("type", Transit::kw(kind)),
            ("profile-id", Transit::Uuid(profile.id)),
            ("file-id", Transit::Uuid(file.id)),
            ("session-id", Transit::Uuid(session_id)),
            ("revn", Transit::Int(revn)),
            ("changes", Transit::Vector(changes)),
        ])
    };
    if file.is_shared {
        let is_library = |change: &&Transit| {
            change.get("type").and_then(Transit::as_kw).is_some_and(|kind| LIBRARY_CHANGES.contains(&kind))
        };
        let library: Vec<Transit> = changes.iter().filter(is_library).cloned().collect();
        if !library.is_empty() {
            let mut event = message("library-change", library);
            event.set("modified-at", Transit::now());
            engine.publish(profile.team_id, Some(session_id), event);
        }
    }
    let mut event = message("file-change", changes);
    event.set("vern", file.vern);
    engine.publish(file.id, Some(session_id), event);
    Ok(())
}

// --- names, sharing, trash

pub fn rename(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (id, name) = (params.uuid("id")?, params.name("name")?);
    let file = engine.store.write(|tx| {
        store::readable_file(tx, id)?;
        tx.execute(
            "UPDATE file SET name = ?2, modified_at = ?3 WHERE id = ?1",
            params![id.to_string(), name, now_millis()],
        )?;
        store::readable_file(tx, id)
    })?;
    Ok(Transit::map([
        ("id", Transit::Uuid(file.id)),
        ("name", Transit::str(file.name)),
        ("created-at", Transit::Instant(file.created_at)),
        ("modified-at", Transit::Instant(file.modified_at)),
    ]))
}

pub fn set_shared(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (id, is_shared) = (params.uuid("id")?, params.flag("is-shared"));
    let file = engine.store.write(|tx| {
        store::live_file(tx, id)?;
        tx.execute(
            "UPDATE file SET is_shared = ?2, modified_at = ?3 WHERE id = ?1",
            params![id.to_string(), is_shared, now_millis()],
        )?;
        store::live_file(tx, id)
    })?;
    Ok(Transit::map([
        ("id", Transit::Uuid(file.id)),
        ("name", Transit::str(file.name)),
        ("is-shared", Transit::Bool(file.is_shared)),
    ]))
}

/// Moves a file to the trash.
pub fn delete(engine: &Engine, id: Uuid) -> Outcome<()> {
    let profile = engine.store.write(|tx| {
        let file = store::live_file(tx, id)?;
        tx.execute(
            "UPDATE file SET deleted_at = ?2 WHERE id = ?1",
            params![id.to_string(), now_millis() + TRASH_MILLIS],
        )?;
        store::touch_project(tx, file.project_id)?;
        rpc::read_profile(tx)
    })?;
    let message = Transit::map([
        ("type", Transit::kw("file-deleted")),
        ("file-id", Transit::Uuid(id)),
        ("profile-id", Transit::Uuid(profile.id)),
    ]);
    engine.publish(id, None, message);
    Ok(())
}

pub fn move_to_project(engine: &Engine, params: &Params) -> Outcome<()> {
    let (ids, project_id) = (params.uuids("ids")?, params.uuid("project-id")?);
    engine.store.write(|tx| {
        store::live_project(tx, project_id)?;
        for id in ids {
            let file = store::live_file(tx, id)?;
            if file.project_id == project_id {
                let hint = "Unable to move a file to the same project";
                return Err(Fault::validation("cant-move-to-same-project", hint));
            }
            tx.execute(
                "UPDATE file SET project_id = ?2 WHERE id = ?1",
                params![id.to_string(), project_id.to_string()],
            )?;
            store::touch_project(tx, file.project_id)?;
        }
        store::touch_project(tx, project_id)
    })
}

/// Progress events for every file, then the ids that were handled.
fn with_progress(ids: &[Uuid]) -> Reply {
    let total = ids.len() as i64;
    let mut events: Vec<(&'static str, Transit)> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let progress = Transit::map([
                ("file-id", Transit::Uuid(*id)),
                ("index", Transit::Int(index as i64 + 1)),
                ("total", Transit::Int(total)),
            ]);
            ("progress", progress)
        })
        .collect();
    events.push(("end", Transit::set_of(ids.iter().copied())));
    Reply::Stream(events)
}

pub fn restore_deleted(engine: &Engine, params: &Params) -> Outcome<Reply> {
    let ids = params.uuids("ids")?;
    let restored = engine.store.write(|tx| {
        let mut restored = Vec::new();
        for id in ids {
            let Some(file) = store::find_file(tx, id)? else { continue };
            tx.execute("UPDATE file SET deleted_at = NULL WHERE id = ?1", [id.to_string()])?;
            tx.execute("UPDATE project SET deleted_at = NULL WHERE id = ?1", [file.project_id.to_string()])?;
            restored.push(id);
        }
        Ok(restored)
    })?;
    Ok(with_progress(&restored))
}

pub fn purge_deleted(engine: &Engine, params: &Params) -> Outcome<Reply> {
    let ids = params.uuids("ids")?;
    let purged = engine.store.write(|tx| {
        let mut trashed = Vec::new();
        for id in &ids {
            trashed.extend(store::find_file(tx, *id)?.filter(|file| file.deleted_at.is_some()));
        }
        for file in &trashed {
            let mut users = store::library_users(tx, file.id)?;
            users.retain(|user| trashed.iter().all(|other| other.id != user.id));
            if !users.is_empty() {
                return Err(library_in_use(&file.name, &users));
            }
        }
        for file in &trashed {
            tx.execute("DELETE FROM file WHERE id = ?1", [file.id.to_string()])?;
        }
        Ok(())
    });
    if let Err(fault) = &purged
        && fault.code == LIBRARY_IN_USE
    {
        // The trash page only says that something went wrong; this opens a dialog with the reason.
        let team_id = engine.store.read(rpc::read_profile)?.team_id;
        let message = Transit::map([("type", Transit::kw("notification")), ("message", Transit::str(fault.hint.as_str()))]);
        engine.publish(team_id, None, message);
    }
    purged?;
    Ok(with_progress(&ids))
}

const LIBRARY_IN_USE: &str = "library-in-use";

/// Components, styles and tokens of a library exist only there, so it cannot go before the files that show them.
fn library_in_use(library: &str, users: &[FileRow]) -> Fault {
    let mut names: Vec<String> = users.iter().take(5).map(|user| format!("\"{}\"", user.name)).collect();
    if users.len() > names.len() {
        names.push(format!("{} more", users.len() - names.len()));
    }
    let hint = format!(
        "\"{library}\" was not deleted, because these files use it as a library: {}. \
         Unlink the library in these files or delete them first.",
        names.join(", ")
    );
    Fault::new(409, "restriction", LIBRARY_IN_USE, hint)
}

pub fn duplicate(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (id, name) = (params.uuid("file-id")?, params.optional_name("name")?);
    let copy = binfile::duplicate(engine, id, None, name)?;
    engine.store.read(|connection| {
        let team_id = rpc::read_profile(connection)?.team_id;
        Ok(file_head(&store::live_file(connection, copy)?, team_id))
    })
}

pub fn duplicate_project(engine: &Engine, params: &Params) -> Outcome<ProjectRow> {
    let (id, name) = (params.uuid("project-id")?, params.optional_name("name")?);
    binfile::duplicate_project(engine, id, name)
}

// --- libraries

pub fn link_library(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, library_id) = (params.uuid("file-id")?, params.uuid("library-id")?);
    engine.store.write(|tx| {
        store::live_file(tx, file_id)?;
        store::live_file(tx, library_id)?;
        store::link_library(tx, file_id, library_id)?;
        Ok(Transit::set_of(store::file_libraries(tx, library_id)?.iter().map(|row| row.file.id)))
    })
}

pub fn unlink_library(engine: &Engine, params: &Params) -> Outcome<()> {
    let (file_id, library_id) = (params.uuid("file-id")?, params.uuid("library-id")?);
    engine.store.write(|tx| {
        tx.execute(
            "DELETE FROM file_library WHERE file_id = ?1 AND library_id = ?2",
            params![file_id.to_string(), library_id.to_string()],
        )?;
        Ok(())
    })
}

pub fn mark_synced(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, library_id) = (params.uuid("file-id")?, params.uuid("library-id")?);
    let now = now_millis();
    engine.store.write(|tx| {
        tx.execute(
            "UPDATE file_library SET synced_at = ?3 WHERE file_id = ?1 AND library_id = ?2",
            params![file_id.to_string(), library_id.to_string(), now],
        )?;
        Ok(())
    })?;
    Ok(Transit::map([
        ("file-id", Transit::Uuid(file_id)),
        ("library-file-id", Transit::Uuid(library_id)),
        ("synced-at", Transit::Instant(now)),
    ]))
}

pub fn ignore_sync(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    let until = params.get("date").and_then(Transit::as_instant).unwrap_or_else(now_millis);
    engine.store.write(|tx| {
        tx.execute("UPDATE file SET ignore_sync_until = ?2 WHERE id = ?1", params![file_id.to_string(), until])?;
        Ok(())
    })?;
    Ok(Transit::map([("id", Transit::Uuid(file_id)), ("ignore-sync-until", Transit::Instant(until))]))
}

fn library_entry(row: &store::LibraryRow, team_id: Uuid) -> Transit {
    let mut entry = file_head(&row.file, team_id);
    entry.set("is-indirect", row.is_indirect);
    entry.set("synced-at", row.synced_at.map_or(Transit::Nil, Transit::Instant));
    entry
}

pub fn libraries(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    engine.store.read(|connection| {
        let team_id = rpc::read_profile(connection)?.team_id;
        let rows = store::file_libraries(connection, file_id)?;
        Ok(Transit::Vector(rows.iter().map(|row| library_entry(row, team_id)).collect()))
    })
}

fn dependents(connection: &Connection, library_id: Uuid) -> Outcome<Vec<(Uuid, String)>> {
    let mut statement = connection.prepare(
        "SELECT f.id, f.name FROM file_library r JOIN file f ON f.id = r.file_id \
         WHERE r.library_id = ?1 AND f.deleted_at IS NULL ORDER BY f.name, f.id",
    )?;
    let rows = statement
        .query_map([library_id.to_string()], |row| Ok((uuid_at(row, 0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn has_libraries(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    let count = engine.store.read(|connection| Ok(store::direct_libraries(connection, file_id)?.len()))?;
    Ok(Transit::Bool(count > 0))
}

pub fn library_usage(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    let count = engine.store.read(|connection| Ok(dependents(connection, file_id)?.len()))?;
    Ok(Transit::map([("used-in", Transit::Int(count as i64))]))
}

pub fn library_references(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    let rows = engine.store.read(|connection| dependents(connection, file_id))?;
    let entries = rows.into_iter().map(|(id, name)| {
        Transit::map([("id", Transit::Uuid(id)), ("name", Transit::Str(name))])
    });
    Ok(Transit::Vector(entries.collect()))
}

/// Number of entries and the first ones by name.
fn sample(mut entries: Vec<&Transit>, limit: usize) -> (i64, Vec<Transit>) {
    let count = entries.len() as i64;
    entries.sort_by_key(|entry| entry.get("name").and_then(Transit::as_str).unwrap_or_default().to_lowercase());
    (count, entries.into_iter().take(limit).cloned().collect())
}

fn sampled(entries: Vec<&Transit>, limit: usize) -> Transit {
    let (count, sample) = sample(entries, limit);
    Transit::map([("count", Transit::Int(count)), ("sample", Transit::Vector(sample))])
}

fn library_summary(data: &Transit) -> Transit {
    let values = |key: &str| -> Vec<&Transit> {
        data.get(key).and_then(Transit::entries).map(|all| all.iter().map(|(_, value)| value).collect()).unwrap_or_default()
    };
    // Every set of variants counts as one component.
    let mut variants = HashSet::new();
    let components: Vec<&Transit> = values("components")
        .into_iter()
        .filter(|component| component.get("deleted").and_then(Transit::as_bool) != Some(true))
        .filter(|component| {
            component.get("variant-id").and_then(Transit::as_uuid).is_none_or(|variant| variants.insert(variant))
        })
        .collect();
    let (count, mut shown) = sample(components, 4);
    for component in &mut shown {
        let objects = component_objects(data, component);
        component.set("objects", objects);
    }
    let tokens = data.get_some("tokens-lib").map(tokens::counts).unwrap_or_default();
    Transit::map([
        ("components", Transit::map([("count", Transit::Int(count)), ("sample", Transit::Vector(shown))])),
        ("variants", Transit::map([("count", Transit::Int(variants.len() as i64))])),
        ("colors", sampled(values("colors"), 3)),
        ("typographies", sampled(values("typographies"), 3)),
        ("tokens-count", Transit::Int(tokens.tokens)),
        ("token-sets-count", Transit::Int(tokens.sets)),
        ("token-themes-count", Transit::Int(tokens.themes)),
    ])
}

/// The main instance of a component with all its descendants, by id.
fn component_objects(data: &Transit, component: &Transit) -> Transit {
    let objects = component
        .get("main-instance-page")
        .and_then(|page_id| data.get("pages-index")?.get_key(page_id)?.get("objects"));
    let root = component.get("main-instance-id").and_then(Transit::as_uuid);
    match (objects, root) {
        (Some(objects), Some(root)) => subtree(objects, root),
        _ => Transit::Map(Vec::new()),
    }
}

/// `root` and its descendants out of a map of shapes.
fn subtree(objects: &Transit, root: Uuid) -> Transit {
    let index: HashMap<Uuid, &Transit> = objects
        .entries()
        .map(|entries| entries.iter().filter_map(|(id, shape)| Some((id.as_uuid()?, shape))).collect())
        .unwrap_or_default();
    let (mut found, mut seen, mut pending) = (Vec::new(), HashSet::new(), vec![root]);
    while let Some(id) = pending.pop() {
        let Some(shape) = index.get(&id).filter(|_| seen.insert(id)) else { continue };
        found.push((Transit::Uuid(id), Transit::clone(shape)));
        let children = shape.get("shapes").and_then(Transit::items).map(Vec::as_slice).unwrap_or_default();
        pending.extend(children.iter().rev().filter_map(Transit::as_uuid));
    }
    Transit::Map(found)
}

pub fn summary(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let id = params.uuid("id")?;
    engine.store.read(|connection| {
        let file = store::readable_file(connection, id)?;
        let mut summary = library_summary(&*engine.store.file_data(connection, &file)?);
        summary.set("name", file.name);
        Ok(summary)
    })
}

pub fn shared(engine: &Engine) -> Outcome<Transit> {
    engine.store.read(|connection| {
        let team_id = rpc::read_profile(connection)?.team_id;
        let mut entries = Vec::new();
        for file in store::list_files(connection, &FileFilter::Shared)? {
            let mut entry = file_head(&file, team_id);
            entry.set("library-summary", library_summary(&*engine.store.file_data(connection, &file)?));
            entry.set("library-file-ids", Transit::set_of(store::direct_libraries(connection, file.id)?));
            entries.push(entry);
        }
        Ok(Transit::Set(entries))
    })
}

// --- viewer and dashboard thumbnails

pub fn view_bundle(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    engine.store.read(|connection| {
        let profile = rpc::read_profile(connection)?;
        let row = store::live_file(connection, file_id)?;
        let project = store::live_project(connection, row.project_id)?;
        let mut file = full_file(engine, connection, &row, profile.team_id)?;
        if let Some(entries) = file.get_mut("data").and_then(Transit::entries_mut) {
            let shown = ["id", "options", "pages", "pages-index", "components"];
            entries.retain(|(key, _)| shown.iter().any(|name| key.is_kw(name)));
        }
        let mut libraries = Vec::new();
        for library in store::file_libraries(connection, file_id)? {
            let mut entry = library_entry(&library, profile.team_id);
            entry.set("data", Transit::clone(&*engine.store.file_data(connection, &library.file)?));
            libraries.push(entry);
        }
        let mut permissions = file_permissions();
        permissions.set("in-team", true);
        let members = Transit::vector([rpc::member(&profile)]);
        let mut team = rpc::team(&profile);
        team.set("permissions", permissions.clone());
        Ok(Transit::map([
            ("users", members.clone()),
            ("profiles", members),
            ("fonts", rpc::font_variants(connection)?),
            (
                "project",
                Transit::map([
                    ("id", Transit::Uuid(project.id)),
                    ("name", Transit::str(project.name)),
                    ("team-id", Transit::Uuid(profile.team_id)),
                ]),
            ),
            ("share-links", Transit::Vector(Vec::new())),
            ("libraries", Transit::Vector(libraries)),
            ("file", file),
            ("team", team),
            ("permissions", permissions),
        ]))
    })
}

/// One page, or a part of it when `object-id` names a shape.
pub fn page(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, page_id) = (params.uuid("file-id")?, params.optional_uuid("page-id")?);
    let root = params.optional_uuid("object-id")?;
    engine.store.read(|connection| {
        let file = store::readable_file(connection, file_id)?;
        let data = engine.store.file_data(connection, &file)?;
        let first = || data.get("pages").and_then(Transit::items).and_then(|pages| pages.first()?.as_uuid());
        let page_id = page_id.or_else(first).ok_or_else(|| Fault::not_found("file", file_id))?;
        let page = data.get("pages-index").and_then(|index| index.get_key(&Transit::Uuid(page_id)));
        let mut page = page.cloned().ok_or_else(|| Fault::not_found("page", page_id))?;
        if let (Some(root), Some(objects)) = (root, page.get("objects")) {
            let part = subtree(objects, root);
            page.set("objects", part);
        }
        Ok(page)
    })
}

/// The first page, or only the board that was chosen as thumbnail.
pub fn data_for_thumbnail(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    engine.store.read(|connection| {
        let file = store::find_file(connection, file_id)?.ok_or_else(|| Fault::not_found("file", file_id))?;
        let data = engine.store.file_data(connection, &file)?;
        let pages = data.get("pages-index").and_then(Transit::entries).map(Vec::as_slice).unwrap_or_default();
        let chosen = pages.iter().find_map(|(_, page)| {
            let shapes = page.get("objects")?.entries()?;
            let (id, _) = shapes.iter().find(|(_, shape)| {
                shape.get("use-for-thumbnail").and_then(Transit::as_bool) == Some(true)
                    && shape.get("type").is_some_and(|kind| kind.is_kw("frame"))
            })?;
            Some((page, id.as_uuid()?))
        });
        let page = match chosen {
            Some((page, frame_id)) => {
                let mut page = page.clone();
                let part = page.get("objects").map(|objects| subtree(objects, frame_id)).unwrap_or(Transit::Nil);
                page.set("objects", part);
                page.set("thumbnail-frame-id", frame_id);
                page
            }
            None => data
                .get("pages")
                .and_then(Transit::items)
                .and_then(|ids| data.get("pages-index")?.get_key(ids.first()?))
                .cloned()
                .ok_or_else(|| Fault::validation("invalid-data", "the file has no page"))?,
        };
        Ok(Transit::map([("file-id", Transit::Uuid(file_id)), ("revn", Transit::Int(file.revn)), ("page", page)]))
    })
}

// --- saved versions

struct SnapshotRow {
    id: Uuid,
    label: String,
    created_by: String,
    revn: i64,
    version: i64,
    is_locked: bool,
    created_at: i64,
    modified_at: i64,
}

impl SnapshotRow {
    fn entry(&self, file_id: Uuid, profile_id: Uuid) -> Transit {
        let mut entry = Transit::map([
            ("id", Transit::Uuid(self.id)),
            ("file-id", Transit::Uuid(file_id)),
            ("label", Transit::str(self.label.as_str())),
            ("revn", Transit::Int(self.revn)),
            ("version", Transit::Int(self.version)),
            ("created-by", Transit::str(self.created_by.as_str())),
            ("profile-id", Transit::Uuid(profile_id)),
            ("created-at", Transit::Instant(self.created_at)),
            ("modified-at", Transit::Instant(self.modified_at)),
        ]);
        if self.is_locked {
            entry.set("locked-by", profile_id);
        }
        entry
    }
}

const SNAPSHOT_COLUMNS: &str = "id, label, created_by, revn, version, is_locked, created_at, modified_at";

fn read_snapshots(connection: &Connection, file_id: Uuid) -> Outcome<Vec<SnapshotRow>> {
    let sql = format!("SELECT {SNAPSHOT_COLUMNS} FROM file_snapshot WHERE file_id = ?1 ORDER BY created_at DESC, id");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement
        .query_map([file_id.to_string()], |row| {
            Ok(SnapshotRow {
                id: uuid_at(row, 0)?,
                label: row.get(1)?,
                created_by: row.get(2)?,
                revn: row.get(3)?,
                version: row.get(4)?,
                is_locked: row.get(5)?,
                created_at: row.get(6)?,
                modified_at: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn no_snapshot() -> Fault {
    Fault::new(404, "not-found", "snapshot-not-found", "unable to find snapshot with the provided id")
}

pub fn snapshots(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    engine.store.read(|connection| {
        let profile_id = rpc::read_profile(connection)?.id;
        let rows = read_snapshots(connection, file_id)?;
        Ok(Transit::Vector(rows.iter().map(|row| row.entry(file_id, profile_id)).collect()))
    })
}

fn snapshot_data(connection: &Connection, id: Uuid) -> Outcome<Transit> {
    let sql = "SELECT data FROM file_snapshot WHERE id = ?1";
    let blob: Vec<u8> = connection.query_row(sql, [id.to_string()], |row| row.get(0))?;
    unpack(&blob)
}

fn insert_snapshot(tx: &Connection, file: &FileRow, label: &str, created_by: &str) -> Outcome<Uuid> {
    let (id, now) = (Uuid::new_v4(), now_millis());
    tx.execute(
        "INSERT INTO file_snapshot (id, file_id, label, created_by, revn, version, features, migrations, created_at, \
         modified_at, data) SELECT ?2, id, ?3, ?4, revn, version, features, migrations, ?5, ?5, data FROM file \
         WHERE id = ?1",
        params![file.id.to_string(), id.to_string(), label, created_by, now],
    )?;
    Ok(id)
}

fn snapshot_label() -> String {
    let text = super::transit::rfc3339(now_millis()).unwrap_or_default();
    format!("snapshot-{}", text.trim_end_matches('Z').replace(['T', ':', '.'], "-"))
}

pub fn create_snapshot(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, label) = (params.uuid("file-id")?, params.optional_name("label")?.unwrap_or_else(snapshot_label));
    engine.store.write(|tx| {
        let id = insert_snapshot(tx, &store::readable_file(tx, file_id)?, &label, "user")?;
        let profile_id = rpc::read_profile(tx)?.id;
        let row = read_snapshots(tx, file_id)?.into_iter().find(|row| row.id == id).ok_or_else(no_snapshot)?;
        Ok(row.entry(file_id, profile_id))
    })
}

pub fn rename_snapshot(engine: &Engine, params: &Params) -> Outcome<()> {
    let (file_id, id, label) = (params.uuid("file-id")?, params.uuid("id")?, params.name("label")?);
    // A version that the user names is kept like one that the user created.
    let changed = engine.store.write(|tx| {
        Ok(tx.execute(
            "UPDATE file_snapshot SET label = ?3, created_by = 'user', modified_at = ?4 WHERE file_id = ?1 AND id = ?2",
            params![file_id.to_string(), id.to_string(), label, now_millis()],
        )?)
    })?;
    if changed == 0 { Err(no_snapshot()) } else { Ok(()) }
}

pub fn delete_snapshot(engine: &Engine, params: &Params) -> Outcome<()> {
    let (file_id, id) = (params.uuid("file-id")?, params.uuid("id")?);
    let changed = engine.store.write(|tx| {
        Ok(tx.execute(
            "DELETE FROM file_snapshot WHERE file_id = ?1 AND id = ?2",
            params![file_id.to_string(), id.to_string()],
        )?)
    })?;
    if changed == 0 { Err(no_snapshot()) } else { Ok(()) }
}

pub fn snapshot(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, id) = (params.uuid("file-id")?, params.uuid("id")?);
    engine.store.read(|connection| {
        let file = store::readable_file(connection, file_id)?;
        let row = read_snapshots(connection, file_id)?.into_iter().find(|row| row.id == id).ok_or_else(no_snapshot)?;
        let mut answer = file_head(&file, rpc::read_profile(connection)?.team_id);
        answer.set("revn", row.revn);
        answer.set("version", row.version);
        answer.set("permissions", file_permissions());
        answer.set("data", snapshot_data(connection, id)?);
        Ok(answer)
    })
}

/// Puts a saved version back. The current state is kept as an automatic version first.
pub fn restore_snapshot(engine: &Engine, params: &Params) -> Outcome<()> {
    let (file_id, id) = (params.uuid("file-id")?, params.uuid("id")?);
    // A new `vern` makes every open window reload instead of saving on top of the old state.
    let vern = i64::from(rand::random::<u32>() >> 1);
    let (profile, row) = engine.store.write(|tx| {
        let file = store::readable_file(tx, file_id)?;
        let row = read_snapshots(tx, file_id)?.into_iter().find(|row| row.id == id).ok_or_else(no_snapshot)?;
        let mut data = snapshot_data(tx, id)?;
        // An old version can still name images of a library, which may be gone one day.
        binfile::own_media(tx, file_id, &mut data)?;
        insert_snapshot(tx, &file, &snapshot_label(), "system")?;
        tx.execute(
            "UPDATE file SET (version, features, migrations) = \
             (SELECT version, features, migrations FROM file_snapshot WHERE id = ?2), \
             data = ?5, revn = revn + 1, vern = ?3, modified_at = ?4 WHERE id = ?1",
            params![file_id.to_string(), id.to_string(), vern, now_millis(), store::pack(&data)?],
        )?;
        store::touch_project(tx, file.project_id)?;
        Ok((rpc::read_profile(tx)?, row))
    })?;
    let mut message = Transit::map([
        ("type", Transit::kw("file-restored")),
        ("session-id", params.session.into()),
        ("profile-id", Transit::Uuid(profile.id)),
        ("file-id", Transit::Uuid(file_id)),
        ("vern", Transit::Int(vern)),
        ("created-at", Transit::Instant(row.created_at)),
    ]);
    if row.created_by == "user" {
        message.set("label", row.label);
    }
    // The window that restores loads the file by itself; the event would tell it that someone else did it.
    engine.publish(file_id, params.session, message);
    Ok(())
}

// --- thumbnails

pub fn object_thumbnails(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let file_id = params.uuid("file-id")?;
    let tag = params.optional_name("tag")?;
    engine.store.read(|connection| {
        let mut statement = connection.prepare(
            "SELECT object_id, media_id FROM file_object_thumbnail WHERE file_id = ?1 AND (?2 IS NULL OR tag = ?2)",
        )?;
        let rows = statement
            .query_map(params![file_id.to_string(), tag], |row| {
                Ok((Transit::Str(row.get(0)?), Transit::Uuid(uuid_at(row, 1)?)))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Transit::Map(rows))
    })
}

pub fn create_object_thumbnail(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, object_id) = (params.uuid("file-id")?, params.name("object-id")?);
    let tag = params.optional_name("tag")?.unwrap_or_else(|| "frame".to_owned());
    let bytes = &params.file("media")?.bytes;
    let info = media::inspect_image(bytes)?;
    engine.store.write(|tx| {
        store::readable_file(tx, file_id)?;
        let media_id = engine.store.put_object(tx, "file-object-thumbnail", info.mtype, bytes)?;
        tx.execute(
            "INSERT INTO file_object_thumbnail (file_id, object_id, tag, media_id) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (file_id, object_id, tag) DO UPDATE SET media_id = excluded.media_id",
            params![file_id.to_string(), object_id, tag, media_id.to_string()],
        )?;
        Ok(Transit::map([
            ("file-id", Transit::Uuid(file_id)),
            ("object-id", Transit::Str(object_id)),
            ("tag", Transit::Str(tag)),
            ("media-id", Transit::Uuid(media_id)),
            ("updated-at", Transit::now()),
        ]))
    })
}

pub fn delete_object_thumbnails(engine: &Engine, params: &Params) -> Outcome<()> {
    let mut ids = params.names("object-ids");
    ids.extend(params.optional_name("object-id")?);
    engine.store.write(|tx| {
        for id in &ids {
            tx.execute("DELETE FROM file_object_thumbnail WHERE object_id = ?1", [id])?;
        }
        Ok(())
    })
}

pub fn create_thumbnail(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (file_id, revn) = (params.uuid("file-id")?, params.int("revn")?);
    let bytes = &params.file("media")?.bytes;
    let info = media::inspect_image(bytes)?;
    let media_id = engine.store.write(|tx| {
        let known: Option<i64> = tx
            .query_row("SELECT revn FROM file WHERE id = ?1", [file_id.to_string()], |row| row.get(0))
            .optional()?;
        known.ok_or_else(|| Fault::not_found("file", file_id))?;
        let media_id = engine.store.put_object(tx, "file-thumbnail", info.mtype, bytes)?;
        tx.execute(
            "INSERT INTO file_thumbnail (file_id, revn, media_id) VALUES (?1, ?2, ?3) \
             ON CONFLICT (file_id) DO UPDATE SET revn = excluded.revn, media_id = excluded.media_id",
            params![file_id.to_string(), revn, media_id.to_string()],
        )?;
        Ok(media_id)
    })?;
    Ok(Transit::map([
        ("uri", Transit::Str(format!("/assets/by-id/{media_id}"))),
        ("id", Transit::Uuid(media_id)),
    ]))
}
