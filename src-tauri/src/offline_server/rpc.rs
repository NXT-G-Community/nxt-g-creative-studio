//! Penpot's RPC methods on the local database, as far as the dashboard, the workspace and the viewer need them.
//!
//! Everything here is synchronous and runs on a blocking thread. Answers have the shape of the Penpot 2.20 backend.
//! A method that is missing here answers 501, so the frontend shows an error instead of a success.
use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, params};
use uuid::Uuid;

use super::engine::{Engine, Job};
use super::fault::{Fault, Outcome};
use super::media::{self, FontFiles, Form, Upload};
use super::store::{
    self, FileFilter, FileRow, MediaRow, ProjectRow, TRASH_MILLIS, now_millis, optional_uuid_at, uuid_at,
};
use super::transit::Transit;
use super::{binfile, files};

/// Text the interface sends as a name.
const MAX_NAME: usize = 250;

pub enum Reply {
    Value(Transit),
    /// Status 204.
    Empty,
    /// Server-sent events; the last one is `end`.
    Stream(Vec<(&'static str, Transit)>),
}

pub struct Params {
    values: Transit,
    files: HashMap<String, Upload>,
    /// The window that sent the request, from its `x-session-id` header. Not to be confused with a
    /// `session-id` among the values, which in the upload methods names an upload.
    pub session: Option<Uuid>,
}

impl Params {
    pub fn new(values: Transit, session: Option<Uuid>) -> Self {
        Self { values, files: HashMap::new(), session }
    }

    pub fn from_form(form: Form, query: Vec<(String, String)>, session: Option<Uuid>) -> Self {
        let values = Transit::map(query.into_iter().chain(form.fields));
        Self { values, files: form.files, session }
    }

    pub fn get(&self, key: &str) -> Option<&Transit> {
        self.values.get_some(key)
    }

    fn missing(key: &str) -> Fault {
        Fault::validation("params-validation", format!("the parameter '{key}' is missing or invalid"))
    }

    pub fn optional_uuid(&self, key: &str) -> Outcome<Option<Uuid>> {
        self.get(key).map(|value| value.as_uuid().ok_or_else(|| Self::missing(key))).transpose()
    }

    pub fn uuid(&self, key: &str) -> Outcome<Uuid> {
        self.optional_uuid(key)?.ok_or_else(|| Self::missing(key))
    }

    pub fn uuids(&self, key: &str) -> Outcome<Vec<Uuid>> {
        let items = self.get(key).and_then(Transit::items).ok_or_else(|| Self::missing(key))?;
        items.iter().map(|item| item.as_uuid().ok_or_else(|| Self::missing(key))).collect()
    }

    /// Form fields and query strings carry numbers and flags as text.
    pub fn int(&self, key: &str) -> Outcome<i64> {
        let value = self.get(key);
        value
            .and_then(|value| value.as_i64().or_else(|| value.as_str().and_then(|text| text.parse().ok())))
            .ok_or_else(|| Self::missing(key))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| value.as_bool() == Some(true) || value.as_str() == Some("true"))
    }

    pub fn optional_name(&self, key: &str) -> Outcome<Option<String>> {
        let Some(value) = self.get(key) else { return Ok(None) };
        let text = value.as_name().map(str::trim).filter(|text| !text.is_empty() && text.chars().count() <= MAX_NAME);
        text.map(|text| Some(text.to_owned())).ok_or_else(|| Self::missing(key))
    }

    pub fn name(&self, key: &str) -> Outcome<String> {
        self.optional_name(key)?.ok_or_else(|| Self::missing(key))
    }

    pub fn names(&self, key: &str) -> Vec<String> {
        let items = self.get(key).and_then(Transit::items).map(Vec::as_slice).unwrap_or_default();
        items.iter().filter_map(|item| item.as_name().map(str::to_owned)).collect()
    }

    pub fn file(&self, key: &str) -> Outcome<&Upload> {
        self.files.get(key).ok_or_else(|| Self::missing(key))
    }
}

pub fn call(engine: &Arc<Engine>, method: &str, params: &Params) -> Outcome<Reply> {
    let value = match method {
        // --- session and team
        "get-profile" => get_profile(engine)?,
        "update-profile" => update_profile(engine, params)?,
        "update-profile-props" => update_profile_props(engine, params)?,
        "get-teams" => Transit::vector([team(&profile(engine)?)]),
        "get-team" => team(&profile(engine)?),
        "get-team-members" => Transit::vector([member(&profile(engine)?)]),
        "get-team-users" | "get-profiles-for-file-comments" => Transit::vector([user(&profile(engine)?)]),
        "get-team-info" => team_info(&profile(engine)?),
        "get-team-stats" => team_stats(engine)?,
        "update-team" => update_team(engine, params)?,
        "get-environment-data" => {
            Transit::map([("deployment", Transit::str("selfhost")), ("flags", Transit::Set(Vec::new()))])
        }
        "get-enabled-flags" => Transit::Set(Vec::new()),
        // One local user: nobody to invite, to share with or to discuss with.
        "get-owned-teams"
        | "get-team-invitations"
        | "get-webhooks"
        | "get-builtin-templates"
        | "get-comment-threads"
        | "get-unread-comment-threads" => Transit::Vector(Vec::new()),
        "get-access-tokens" => Transit::vector([mcp_key(&profile(engine)?)]),
        // Keys of the other type open the API of a server; here they are refused below.
        "create-access-token" if params.get("type").and_then(Transit::as_name) == Some("mcp") => {
            mcp_key(&profile(engine)?)
        }
        // The key stays, but the settings page also switches MCP off, and that removes the button.
        "delete-access-token" => return Ok(Reply::Empty),
        "check-nitrate-sso" => {
            Transit::map([("authorized", Transit::Bool(true)), ("reason", Transit::kw("sso-satisfied"))])
        }
        "push-audit-events" | "logout" => return Ok(Reply::Empty),

        // --- projects
        "get-projects" => get_projects(engine)?,
        "get-all-projects" => get_all_projects(engine)?,
        "get-project" => {
            let project = engine.store.read(|connection| store::live_project(connection, params.uuid("id")?))?;
            project_entry(&project, profile(engine)?.team_id)
        }
        "create-project" => {
            let name = params.name("name")?;
            let created = engine.store.write(|tx| store::insert_project(tx, &name))?;
            project_entry(&created, profile(engine)?.team_id)
        }
        "rename-project" => {
            let (id, name) = (params.uuid("id")?, params.name("name")?);
            engine.store.write(|tx| {
                store::live_project(tx, id)?;
                tx.execute(
                    "UPDATE project SET name = ?2, modified_at = ?3 WHERE id = ?1",
                    params![id.to_string(), name, now_millis()],
                )?;
                Ok(())
            })?;
            return Ok(Reply::Empty);
        }
        "update-project-pin" => {
            let (id, pinned) = (params.uuid("id")?, params.flag("is-pinned"));
            engine.store.write(|tx| {
                tx.execute("UPDATE project SET is_pinned = ?2 WHERE id = ?1", params![id.to_string(), pinned])?;
                Ok(())
            })?;
            return Ok(Reply::Empty);
        }
        "delete-project" => {
            delete_project(engine, params.uuid("id")?)?;
            return Ok(Reply::Empty);
        }
        "duplicate-project" => {
            let team_id = profile(engine)?.team_id;
            project_entry(&files::duplicate_project(engine, params)?, team_id)
        }

        // --- lists of files
        "get-project-files" => {
            let project_id = params.uuid("project-id")?;
            list_files(engine, &FileFilter::Project(project_id), None)?
        }
        "get-team-recent-files" => list_files(engine, &FileFilter::All, Some(10))?,
        "get-team-deleted-files" => list_files(engine, &FileFilter::Deleted, Some(i64::MAX))?,
        "search-files" => search_files(engine, params)?,

        // --- files
        "create-file" => files::create(engine, params)?,
        "get-file" => files::get(engine, params)?,
        "get-raw-file" => files::get(engine, params)?,
        "get-file-info" => files::info(engine, params)?,
        "get-file-libraries" => files::libraries(engine, params)?,
        "get-file-summary" => files::summary(engine, params)?,
        "get-team-shared-files" => files::shared(engine)?,
        "get-view-only-bundle" => files::view_bundle(engine, params)?,
        "get-page" => files::page(engine, params)?,
        "get-file-data-for-thumbnail" => files::data_for_thumbnail(engine, params)?,
        "update-file" => files::update(engine, params)?,
        "rename-file" => files::rename(engine, params)?,
        "set-file-shared" => files::set_shared(engine, params)?,
        "duplicate-file" => files::duplicate(engine, params)?,
        "delete-file" => {
            files::delete(engine, params.uuid("id")?)?;
            return Ok(Reply::Empty);
        }
        "move-files" => {
            files::move_to_project(engine, params)?;
            return Ok(Reply::Empty);
        }
        "restore-deleted-team-files" => return files::restore_deleted(engine, params),
        "permanently-delete-team-files" => return files::purge_deleted(engine, params),

        // --- libraries
        "link-file-to-library" => files::link_library(engine, params)?,
        "unlink-file-from-library" => {
            files::unlink_library(engine, params)?;
            return Ok(Reply::Empty);
        }
        "update-file-library-sync-status" => files::mark_synced(engine, params)?,
        "ignore-file-library-sync-status" => files::ignore_sync(engine, params)?,
        "has-file-libraries" => files::has_libraries(engine, params)?,
        "get-library-usage" => files::library_usage(engine, params)?,
        "get-library-file-references" => files::library_references(engine, params)?,

        // --- saved versions
        "get-file-snapshots" => files::snapshots(engine, params)?,
        "get-file-snapshot" => files::snapshot(engine, params)?,
        "create-file-snapshot" => files::create_snapshot(engine, params)?,
        "update-file-snapshot" => {
            files::rename_snapshot(engine, params)?;
            return Ok(Reply::Empty);
        }
        "delete-file-snapshot" => {
            files::delete_snapshot(engine, params)?;
            return Ok(Reply::Empty);
        }
        "restore-file-snapshot" => {
            files::restore_snapshot(engine, params)?;
            return Ok(Reply::Empty);
        }

        // --- thumbnails
        "get-file-object-thumbnails" => files::object_thumbnails(engine, params)?,
        "create-file-object-thumbnail" => files::create_object_thumbnail(engine, params)?,
        "delete-file-object-thumbnail" | "delete-file-object-thumbnails" => {
            files::delete_object_thumbnails(engine, params)?;
            return Ok(Reply::Empty);
        }
        "create-file-thumbnail" => files::create_thumbnail(engine, params)?,

        // --- media
        "upload-file-media-object" => {
            let upload = params.file("content")?;
            let name = params.optional_name("name")?.unwrap_or_else(|| upload.filename.clone());
            add_media(engine, params, &name, &upload.bytes)?
        }
        "create-upload-session" => {
            let total = usize::try_from(params.int("total-chunks")?).unwrap_or(0);
            Transit::map([("session-id", engine.create_upload(total)?)])
        }
        "upload-chunk" => {
            let (session_id, index) = (params.uuid("session-id")?, params.int("index")?);
            engine.add_chunk(session_id, usize::try_from(index).unwrap_or(usize::MAX), params.file("content")?)?;
            Transit::map([("session-id", Transit::Uuid(session_id)), ("index", Transit::Int(index))])
        }
        "assemble-file-media-object" => {
            let bytes = finished_upload(engine, params.uuid("session-id")?, media::MAX_MEDIA_BYTES)?;
            add_media(engine, params, &params.name("name")?, &bytes)?
        }
        "clone-file-media-object" => clone_media(engine, params)?,

        // --- fonts
        "get-font-variants" => engine.store.read(font_variants)?,
        "create-font-variant" => create_font_variant(engine, params)?,
        "update-font" => {
            let (id, name) = (params.uuid("id")?, params.name("name")?);
            engine.store.write(|tx| {
                tx.execute(
                    "UPDATE font_variant SET font_family = ?2, modified_at = ?3 WHERE font_id = ?1",
                    params![id.to_string(), name, now_millis()],
                )?;
                Ok(())
            })?;
            return Ok(Reply::Empty);
        }
        "delete-font" | "delete-font-variant" => {
            let column = if method == "delete-font" { "font_id" } else { "id" };
            let id = params.uuid("id")?.to_string();
            engine.store.write(|tx| {
                tx.execute(&format!("DELETE FROM font_variant WHERE {column} = ?1"), [id])?;
                Ok(())
            })?;
            return Ok(Reply::Empty);
        }

        // --- import and export
        "create-export-binfile-job" => create_export_job(engine, params)?,
        "create-import-binfile-job" => create_import_job(engine, params)?,
        "get-job" => job_entry(&engine.job(params.uuid("id")?)?),
        "cancel-job" => job_entry(&engine.cancel_job(params.uuid("id")?)?),

        _ => {
            engine.report_unsupported(method);
            return Err(Fault::unsupported(method));
        }
    };
    Ok(Reply::Value(value))
}

// --- profile and team

pub struct Profile {
    pub id: Uuid,
    pub fullname: String,
    pub email: String,
    pub lang: Option<String>,
    pub theme: Option<String>,
    pub props: Transit,
    pub team_id: Uuid,
    pub team_name: String,
    pub default_project_id: Uuid,
    pub created_at: i64,
    pub modified_at: i64,
}

pub fn read_profile(connection: &Connection) -> Outcome<Profile> {
    let (mut profile, props) = connection.query_row(
        "SELECT p.id, p.fullname, p.email, p.lang, p.theme, p.props, p.team_id, p.team_name, d.id, p.created_at, \
         p.modified_at FROM profile p, project d WHERE d.is_default = 1",
        [],
        |row| {
            let profile = Profile {
                id: uuid_at(row, 0)?,
                fullname: row.get(1)?,
                email: row.get(2)?,
                lang: row.get(3)?,
                theme: row.get(4)?,
                props: Transit::Nil,
                team_id: uuid_at(row, 6)?,
                team_name: row.get(7)?,
                default_project_id: uuid_at(row, 8)?,
                created_at: row.get(9)?,
                modified_at: row.get(10)?,
            };
            Ok((profile, row.get::<_, Vec<u8>>(5)?))
        },
    )?;
    profile.props = Transit::decode(&props)?;
    if profile.props.get("mcp-enabled").is_none() {
        // On until the user switches it off in the settings.
        profile.props.set("mcp-enabled", true);
    }
    Ok(profile)
}

fn profile(engine: &Engine) -> Outcome<Profile> {
    engine.store.read(read_profile)
}

fn profile_entry(profile: &Profile) -> Transit {
    let mut entry = Transit::map([
        ("id", Transit::Uuid(profile.id)),
        ("fullname", Transit::str(profile.fullname.as_str())),
        ("email", Transit::str(profile.email.as_str())),
        ("is-active", Transit::Bool(true)),
        ("is-blocked", Transit::Bool(false)),
        ("is-demo", Transit::Bool(false)),
        ("is-muted", Transit::Bool(false)),
        ("auth-backend", Transit::str("penpot")),
        ("created-at", Transit::Instant(profile.created_at)),
        ("modified-at", Transit::Instant(profile.modified_at)),
        ("default-team-id", Transit::Uuid(profile.team_id)),
        ("default-project-id", Transit::Uuid(profile.default_project_id)),
        ("props", profile.props.clone()),
    ]);
    for (key, value) in [("lang", &profile.lang), ("theme", &profile.theme)] {
        if let Some(value) = value {
            entry.set(key, value.as_str());
        }
    }
    entry
}

/// Penpot shows its MCP button only to a user with an MCP key. This one is always the same and opens
/// nothing. The settings page shows it as part of an address, so its text says what to use instead.
fn mcp_key(profile: &Profile) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(profile.id)),
        ("name", Transit::str("MCP")),
        ("type", Transit::str("mcp")),
        ("token", Transit::str("unused-copy-the-config-from-the-launcher")),
        ("created-at", Transit::Instant(profile.created_at)),
        ("updated-at", Transit::Instant(profile.created_at)),
        ("expires-at", Transit::Nil),
    ])
}

fn get_profile(engine: &Engine) -> Outcome<Transit> {
    Ok(profile_entry(&profile(engine)?))
}

fn update_profile(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let fullname = params.name("fullname")?;
    let current = profile(engine)?;
    let lang = if params.get("lang").is_some() { params.optional_name("lang").unwrap_or(None) } else { current.lang };
    let theme = if params.get("theme").is_some() { params.optional_name("theme").unwrap_or(None) } else { current.theme };
    engine.store.write(|tx| {
        tx.execute(
            "UPDATE profile SET fullname = ?1, lang = ?2, theme = ?3, modified_at = ?4",
            params![fullname, lang, theme, now_millis()],
        )?;
        Ok(())
    })?;
    get_profile(engine)
}

/// Merges the given props; a nil value removes one.
fn update_profile_props(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let changes = params.get("props").and_then(Transit::entries).ok_or_else(|| Params::missing("props"))?;
    engine.store.write(|tx| {
        let mut props = read_profile(tx)?.props;
        for (key, value) in changes {
            if value.is_nil() {
                props.remove_key(key);
            } else {
                props.set_key(key.clone(), value.clone());
            }
        }
        tx.execute("UPDATE profile SET props = ?1, modified_at = ?2", params![props.encode(), now_millis()])?;
        Ok(props)
    })
}

fn owner_permissions() -> Transit {
    Transit::map([
        ("type", Transit::kw("membership")),
        ("is-owner", Transit::Bool(true)),
        ("is-admin", Transit::Bool(true)),
        ("can-edit", Transit::Bool(true)),
    ])
}

/// Permissions of the local user on a file.
pub fn file_permissions() -> Transit {
    let mut permissions = owner_permissions();
    permissions.set("can-read", true);
    permissions.set("is-logged", true);
    permissions
}

pub fn team(profile: &Profile) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(profile.team_id)),
        ("name", Transit::str(profile.team_name.as_str())),
        ("is-default", Transit::Bool(true)),
        ("created-at", Transit::Instant(profile.created_at)),
        ("modified-at", Transit::Instant(profile.modified_at)),
        ("features", Transit::set_of(files::TEAM_FEATURES.iter().copied())),
        ("permissions", owner_permissions()),
    ])
}

fn team_info(profile: &Profile) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(profile.team_id)),
        ("name", Transit::str(profile.team_name.as_str())),
        ("is-default", Transit::Bool(true)),
    ])
}

pub fn member(profile: &Profile) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(profile.id)),
        ("profile-id", Transit::Uuid(profile.id)),
        ("team-id", Transit::Uuid(profile.team_id)),
        ("email", Transit::str(profile.email.as_str())),
        ("name", Transit::str(profile.fullname.as_str())),
        ("fullname", Transit::str(profile.fullname.as_str())),
        ("is-active", Transit::Bool(true)),
        ("is-owner", Transit::Bool(true)),
        ("is-admin", Transit::Bool(true)),
        ("can-edit", Transit::Bool(true)),
        ("created-at", Transit::Instant(profile.created_at)),
        ("modified-at", Transit::Instant(profile.modified_at)),
    ])
}

fn user(profile: &Profile) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(profile.id)),
        ("name", Transit::str(profile.fullname.as_str())),
        ("fullname", Transit::str(profile.fullname.as_str())),
        ("email", Transit::str(profile.email.as_str())),
        ("is-active", Transit::Bool(true)),
    ])
}

fn team_stats(engine: &Engine) -> Outcome<Transit> {
    engine.store.read(|connection| {
        let count = |sql: &str| connection.query_row(sql, [], |row| row.get::<_, i64>(0));
        Ok(Transit::map([
            ("projects", count("SELECT count(*) FROM project WHERE deleted_at IS NULL AND is_default = 0")?),
            ("files", count("SELECT count(*) FROM file WHERE deleted_at IS NULL")?),
        ]))
    })
}

fn update_team(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let name = params.name("name")?;
    engine.store.write(|tx| {
        tx.execute("UPDATE profile SET team_name = ?1, modified_at = ?2", params![name, now_millis()])?;
        Ok(())
    })?;
    Ok(team(&profile(engine)?))
}

// --- projects

pub fn project_entry(project: &ProjectRow, team_id: Uuid) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(project.id)),
        ("team-id", Transit::Uuid(team_id)),
        ("name", Transit::str(project.name.as_str())),
        ("is-default", Transit::Bool(project.is_default)),
        ("is-pinned", Transit::Bool(project.is_pinned)),
        ("created-at", Transit::Instant(project.created_at)),
        ("modified-at", Transit::Instant(project.modified_at)),
    ])
}

fn get_projects(engine: &Engine) -> Outcome<Transit> {
    let team_id = profile(engine)?.team_id;
    engine.store.read(|connection| {
        let mut counts: HashMap<Uuid, i64> = HashMap::new();
        for file in store::list_files(connection, &FileFilter::All)? {
            *counts.entry(file.project_id).or_default() += 1;
        }
        let entries = store::list_projects(connection)?.into_iter().map(|project| {
            let count = counts.get(&project.id).copied().unwrap_or(0);
            let mut entry = project_entry(&project, team_id);
            entry.set("count", count);
            entry.set("total-count", count);
            entry
        });
        Ok(Transit::Vector(entries.collect()))
    })
}

fn get_all_projects(engine: &Engine) -> Outcome<Transit> {
    let profile = profile(engine)?;
    engine.store.read(|connection| {
        let entries = store::list_projects(connection)?.into_iter().map(|project| {
            let mut entry = project_entry(&project, profile.team_id);
            entry.set("team-name", profile.team_name.as_str());
            entry.set("is-default-team", true);
            entry
        });
        Ok(Transit::Vector(entries.collect()))
    })
}

/// Moves a project and its files to the trash.
pub fn delete_project(engine: &Engine, id: Uuid) -> Outcome<()> {
    engine.store.write(|tx| {
        if store::live_project(tx, id)?.is_default {
            return Err(Fault::validation("non-deletable-project", "impossible to delete default project"));
        }
        let (id, expires) = (id.to_string(), now_millis() + TRASH_MILLIS);
        tx.execute("UPDATE project SET deleted_at = ?2 WHERE id = ?1", params![id, expires])?;
        tx.execute(
            "UPDATE file SET deleted_at = ?2 WHERE project_id = ?1 AND deleted_at IS NULL",
            params![id, expires],
        )?;
        Ok(())
    })
}

// --- lists of files

pub fn file_entry(file: &FileRow, team_id: Uuid) -> Transit {
    let mut entry = Transit::map([
        ("id", Transit::Uuid(file.id)),
        ("project-id", Transit::Uuid(file.project_id)),
        ("team-id", Transit::Uuid(team_id)),
        ("name", Transit::str(file.name.as_str())),
        ("revn", Transit::Int(file.revn)),
        ("vern", Transit::Int(file.vern)),
        ("is-shared", Transit::Bool(file.is_shared)),
        ("created-at", Transit::Instant(file.created_at)),
        ("modified-at", Transit::Instant(file.modified_at)),
    ]);
    if let Some(id) = file.thumbnail_id {
        entry.set("thumbnail-id", id);
    }
    entry
}

/// `per_project` limits the number of files of each project and adds the row number, as Penpot does.
fn list_files(engine: &Engine, filter: &FileFilter, per_project: Option<i64>) -> Outcome<Transit> {
    let team_id = profile(engine)?.team_id;
    engine.store.read(|connection| {
        let mut seen: HashMap<Uuid, i64> = HashMap::new();
        let mut entries = Vec::new();
        for file in store::list_files(connection, filter)? {
            let number = seen.entry(file.project_id).or_default();
            *number += 1;
            if per_project.is_some_and(|limit| *number > limit) {
                continue;
            }
            let mut entry = file_entry(&file, team_id);
            if per_project.is_some() {
                entry.set("row-num", *number);
            }
            if let Some(mut expires) = file.deleted_at {
                if expires <= now_millis() && !store::library_users(connection, file.id)?.is_empty() {
                    // It stays until no file uses it any more; the trash page hides files whose time is over.
                    expires = now_millis() + TRASH_MILLIS;
                }
                entry.set("will-be-deleted-at", Transit::Instant(expires));
            }
            entries.push(entry);
        }
        Ok(Transit::Vector(entries))
    })
}

fn search_files(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let term = params.get("search-term").and_then(Transit::as_str).unwrap_or_default().to_lowercase();
    if term.is_empty() {
        return Ok(Transit::Vector(Vec::new()));
    }
    let team_id = profile(engine)?.team_id;
    engine.store.read(|connection| {
        let mut found = store::list_files(connection, &FileFilter::All)?;
        found.retain(|file| file.name.to_lowercase().contains(&term));
        found.sort_by_key(|file| file.created_at);
        Ok(Transit::Vector(found.iter().map(|file| file_entry(file, team_id)).collect()))
    })
}

// --- media

pub fn media_entry(media: &MediaRow) -> Transit {
    let mut entry = Transit::map([
        ("id", Transit::Uuid(media.id)),
        ("file-id", Transit::Uuid(media.file_id)),
        ("is-local", Transit::Bool(media.is_local)),
        ("name", Transit::str(media.name.as_str())),
        ("media-id", Transit::Uuid(media.media_id)),
        ("width", Transit::Int(media.width)),
        ("height", Transit::Int(media.height)),
        ("mtype", Transit::str(media.mtype.as_str())),
        ("created-at", Transit::Instant(media.created_at)),
    ]);
    if let Some(id) = media.thumbnail_id {
        entry.set("thumbnail-id", id);
    }
    entry
}

/// Reads a finished chunked upload into memory.
fn finished_upload(engine: &Engine, session_id: Uuid, limit: usize) -> Outcome<Vec<u8>> {
    let file = engine.finish_upload(session_id)?;
    if std::fs::metadata(&file.path)?.len() > limit as u64 {
        return Err(Fault::new(400, "restriction", "media-max-file-size-reached", "the uploaded file is too large"));
    }
    Ok(std::fs::read(&file.path)?)
}

fn add_media(engine: &Engine, params: &Params, name: &str, bytes: &[u8]) -> Outcome<Transit> {
    let (file_id, is_local) = (params.uuid("file-id")?, params.flag("is-local"));
    let info = media::inspect_image(bytes)?;
    engine.store.write(|tx| {
        store::readable_file(tx, file_id)?;
        let media = MediaRow {
            id: Uuid::new_v4(),
            file_id,
            is_local,
            name: name.chars().take(MAX_NAME).collect(),
            media_id: engine.store.put_object(tx, "file-media-object", info.mtype, bytes)?,
            thumbnail_id: None,
            width: info.width,
            height: info.height,
            mtype: info.mtype.to_owned(),
            created_at: now_millis(),
        };
        store::insert_media(tx, &media)?;
        Ok(media_entry(&media))
    })
}

fn clone_media(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (id, file_id, is_local) = (params.uuid("id")?, params.uuid("file-id")?, params.flag("is-local"));
    engine.store.write(|tx| {
        store::readable_file(tx, file_id)?;
        let source = store::find_media(tx, id)?.ok_or_else(|| Fault::not_found("media object", id))?;
        let copy = MediaRow { id: Uuid::new_v4(), file_id, is_local, created_at: now_millis(), ..source };
        store::insert_media(tx, &copy)?;
        Ok(media_entry(&copy))
    })
}

// --- fonts

const FONT_COLUMNS: &str = "id, font_id, font_family, font_weight, font_style, variant_name, woff1_file_id, \
     woff2_file_id, ttf_file_id, otf_file_id, created_at, modified_at";

pub fn font_variants(connection: &Connection) -> Outcome<Transit> {
    let team_id = read_profile(connection)?.team_id;
    let mut statement =
        connection.prepare(&format!("SELECT {FONT_COLUMNS} FROM font_variant ORDER BY font_family, font_weight, id"))?;
    let rows = statement.query_map([], |row| {
        let mut entry = Transit::map([
            ("id", Transit::Uuid(uuid_at(row, 0)?)),
            ("team-id", Transit::Uuid(team_id)),
            ("font-id", Transit::Uuid(uuid_at(row, 1)?)),
            ("font-family", Transit::Str(row.get(2)?)),
            ("font-weight", Transit::Int(row.get(3)?)),
            ("font-style", Transit::Str(row.get(4)?)),
        ]);
        if let Some(name) = row.get::<_, Option<String>>(5)? {
            entry.set("variant-name", name);
        }
        for (index, key) in ["woff1-file-id", "woff2-file-id", "ttf-file-id", "otf-file-id"].iter().enumerate() {
            if let Some(id) = optional_uuid_at(row, 6 + index)? {
                entry.set(key, id);
            }
        }
        entry.set("created-at", Transit::Instant(row.get(10)?));
        entry.set("modified-at", Transit::Instant(row.get(11)?));
        Ok(entry)
    })?;
    Ok(Transit::Vector(rows.collect::<rusqlite::Result<Vec<_>>>()?))
}

fn create_font_variant(engine: &Engine, params: &Params) -> Outcome<Transit> {
    let (font_id, family, weight) = (params.uuid("font-id")?, params.name("font-family")?, params.int("font-weight")?);
    let style = params.name("font-style")?;
    if !(100..=950).contains(&weight) || !matches!(style.as_str(), "normal" | "italic") {
        return Err(Fault::validation("params-validation", "invalid font weight or style"));
    }
    let variant_name = params.optional_name("variant-name").unwrap_or(None);
    let uploads = params.get("uploads").and_then(Transit::entries).ok_or_else(|| Params::missing("uploads"))?;
    let mut fonts = FontFiles::default();
    for (_, session) in uploads {
        let session = session.as_uuid().ok_or_else(|| Params::missing("uploads"))?;
        fonts.add(finished_upload(engine, session, media::MAX_FONT_BYTES)?)?;
    }
    let fonts = fonts.complete()?;
    let id = Uuid::new_v4();
    engine.store.write(|tx| {
        let save = |content_type: &str, bytes: &Option<Vec<u8>>| -> Outcome<Option<String>> {
            let Some(bytes) = bytes else { return Ok(None) };
            Ok(Some(engine.store.put_object(tx, "team-font-variant", content_type, bytes)?.to_string()))
        };
        let (woff1, woff2) = (save("font/woff", &fonts.woff1)?, save("font/woff2", &fonts.woff2)?);
        let (ttf, otf) = (save("font/ttf", &fonts.ttf)?, save("font/otf", &fonts.otf)?);
        // The canvas only looks at the TTF file. It reads OpenType outlines from that slot just as well.
        let ttf = ttf.or_else(|| otf.clone());
        tx.execute(
            &format!("INSERT INTO font_variant ({FONT_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)"),
            params![
                id.to_string(),
                font_id.to_string(),
                family,
                weight,
                style,
                variant_name,
                woff1,
                woff2,
                ttf,
                otf,
                now_millis(),
            ],
        )?;
        let variants = font_variants(tx)?.into_items().unwrap_or_default();
        let created = variants.into_iter().find(|variant| variant.get("id").and_then(Transit::as_uuid) == Some(id));
        created.ok_or_else(|| Fault::not_found("font variant", id))
    })
}

// --- import and export

fn job_entry(job: &Job) -> Transit {
    let status = if job.status == "cancelled" { "failed" } else { job.status };
    let mut entry = Transit::map([
        ("id", Transit::Uuid(job.id)),
        ("status", Transit::str(status)),
        ("name", Transit::str(job.name)),
        ("created-at", Transit::Instant(job.created_at)),
        ("expires-at", Transit::Instant(job.created_at + 60 * 60 * 1000)),
    ]);
    if let Some(result) = &job.result {
        entry.set("result", result.clone());
    }
    if let Some(error) = &job.error {
        entry.set("error", error.clone());
    }
    entry
}

/// Runs `work` on its own thread; the interface asks for the outcome with `get-job`.
fn start_job(
    engine: &Arc<Engine>,
    name: &'static str,
    work: impl FnOnce(&Arc<Engine>) -> Outcome<Transit> + Send + 'static,
) -> Outcome<Transit> {
    let job = engine.create_job(name);
    let (id, shared) = (job.id, engine.clone());
    let spawned = std::thread::Builder::new().name(format!("offline-{name}")).spawn(move || {
        let outcome = work(&shared);
        if let Err(fault) = &outcome {
            tracing::warn!(job = name, error = %fault, "offline job failed");
        }
        shared.finish_job(id, outcome);
    });
    if let Err(error) = spawned {
        engine.finish_job(id, Err(error.into()));
    }
    Ok(job_entry(&engine.job(id)?))
}

fn create_export_job(engine: &Arc<Engine>, params: &Params) -> Outcome<Transit> {
    let options = Params::new(params.get("params").cloned().ok_or_else(|| Params::missing("params"))?, params.session);
    let ids = options.uuids("file-ids")?;
    let kind = options.get("export-type").and_then(Transit::as_name).unwrap_or_default();
    let mode = binfile::ExportMode::parse(kind)?;
    engine.store.read(|connection| {
        ids.iter().try_for_each(|id| store::live_file(connection, *id).map(|_| ()))
    })?;
    start_job(engine, "export-binfile", move |engine| {
        let (artifact, size) = export_artifact(engine, &ids, mode)?;
        Ok(Transit::map([
            ("resource-uri", Transit::Str(format!("/assets/by-id/{artifact}"))),
            ("filename", Transit::str("export.penpot")),
            ("mtype", Transit::str("application/zip")),
            ("size", Transit::Int(i64::try_from(size).unwrap_or(i64::MAX))),
        ]))
    })
}

/// Writes the archive to a temporary file that `/assets/by-id/<id>` serves.
pub fn export_artifact(engine: &Engine, ids: &[Uuid], mode: binfile::ExportMode) -> Outcome<(Uuid, u64)> {
    let target = engine.temporary_file();
    binfile::export(engine, ids, mode, &target.path)?;
    let size = std::fs::metadata(&target.path)?.len();
    Ok((engine.keep_artifact(target, "application/zip"), size))
}

fn create_import_job(engine: &Arc<Engine>, params: &Params) -> Outcome<Transit> {
    let options = Params::new(params.get("params").cloned().ok_or_else(|| Params::missing("params"))?, params.session);
    let project_id = options.uuid("project-id")?;
    engine.store.read(|connection| store::live_project(connection, project_id))?;
    // Penpot gives the names of the archive to the files too and only repeats this value.
    let names = options.get("name").cloned().unwrap_or(Transit::Nil);
    let upload = engine.finish_upload(params.uuid("upload-id")?)?;
    start_job(engine, "import-binfile", move |engine| {
        let imported = binfile::import(engine, &upload.path, project_id)?;
        Ok(Transit::map([
            ("file-ids", Transit::vector(imported.iter().map(|file| file.file_id))),
            ("name", names),
            ("version", Transit::Int(3)),
        ]))
    })
}

