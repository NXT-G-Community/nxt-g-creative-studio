// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/files/changes.cljc.

//! Applies Penpot's file changes to file data, a port of `process-changes` in
//! `common/src/app/common/files/changes.cljc` of Penpot 2.20.0.
//!
//! # File data
//!
//! The data is the Transit tree that the backend sends as `data` in `get-file`: `{:id, :pages [id], :pages-index
//! {id page}, :options, :components, :colors, :typographies, :media, :tokens-lib, ...}`. Penpot has three storage
//! features on top of that. The offline server uses the simplest form the frontend accepts:
//!
//! * `fdata/objects-map`: the backend writes the shapes of a page as `~#penpot/objects-map/v2`, a map from id to a
//!   string with the encoded shape. [`apply`] reads this form and a plain map `{uuid ~#shape}`; it always leaves the
//!   plain map, for the containers it touched. A server that stores such data must not announce the feature.
//! * `fdata/pointer-map`: `~#penpot/pointer` fragments, fetched with `get-file-fragment`. Not used at all: the data is
//!   always complete, a page that is a pointer is an error.
//! * `fdata/path-data`: the content of paths and boolean shapes is `~#penpot/path-data` with a binary value
//!   (`~b`, see `changes_path.rs`). It has no simpler alternative. Contents that arrive as a list of segments are
//!   converted. Fills and strokes are always plain vectors of maps.
//!
//! The clients replay the same changes, so everything here follows the backend, not what would be sensible: unknown
//! pages, components and shapes are no error, an unknown type of change or operation is one. Not done here, because
//! the backend does it outside of `process-changes` too: validation of whole shapes, referential repair and copying
//! of media.

use std::collections::HashMap;

use uuid::Uuid;

use self::objects::{Objects, insert_at};
use self::shape::{Ignore, normalize, normalize_attr, normalize_shape, truthy};
use self::tokens::{TokensLib, tokens_status};
use super::transit::Transit;
use crate::error::{Result, StudioError};

#[path = "changes_geom.rs"]
mod geom;
#[path = "changes_objects.rs"]
mod objects;
#[path = "changes_path.rs"]
mod path;
#[path = "changes_shape.rs"]
mod shape;
#[path = "changes_tokens.rs"]
mod tokens;

/// Data of a new file with one empty page, equal to what the Penpot backend creates.
pub fn empty_file_data(file_id: Uuid, page_id: Uuid) -> Transit {
    let page = (Transit::Uuid(page_id), empty_page(page_id, "Page 1"));
    let options = Transit::map([("components-v2", Transit::Bool(true)), ("base-font-size", Transit::str("16px"))]);
    Transit::map([
        ("pages", Transit::vector([page_id])),
        ("pages-index", Transit::Map(vec![page])),
        ("id", Transit::Uuid(file_id)),
        ("options", options),
    ])
}

/// Applies the decoded `changes` in order. On error `data` may be partly changed: work on a copy.
pub fn apply(data: &mut Transit, changes: &[Transit]) -> Result<()> {
    if data.entries().is_none() {
        return Err(invalid("the file has no data"));
    }
    let mut file = Editor { data, containers: HashMap::new(), tokens: None, touched: Vec::new() };
    let result = changes.iter().try_for_each(|change| file.process(change)).and_then(|()| file.update_components());
    file.finish();
    result
}

fn invalid(text: impl std::fmt::Display) -> StudioError {
    StudioError::InvalidInput(format!("file change: {text}"))
}

fn empty_page(id: Uuid, name: &str) -> Transit {
    let point = |x: f64, y: f64| geom::Point::new(x, y).write();
    let (none, zero, small, root) = (Transit::Nil, Transit::Int(0), Transit::Float(0.01), Transit::Uuid(Uuid::nil()));
    let selrect = [("x", &zero), ("y", &zero), ("width", &small), ("height", &small), ("x1", &zero), ("y1", &zero), ("x2", &small), ("y2", &small)];
    let matrix = [("a", 1.0), ("b", 0.0), ("c", 0.0), ("d", 1.0), ("e", 0.0), ("f", 0.0)];
    let matrix = Transit::tagged("matrix", Transit::map(matrix));
    let fill = Transit::map([("fill-color", Transit::str("#FFFFFF")), ("fill-opacity", Transit::Int(1))]);
    let shape = Transit::map([
        ("id", root.clone()),
        ("type", Transit::kw("frame")),
        ("name", Transit::str("Root Frame")),
        ("parent-id", root.clone()),
        ("frame-id", root),
        ("x", zero.clone()),
        ("y", zero.clone()),
        ("width", small.clone()),
        ("height", small.clone()),
        ("rotation", zero.clone()),
        ("selrect", Transit::tagged("rect", Transit::map(selrect.map(|(key, value)| (key, value.clone()))))),
        ("points", Transit::vector([point(0.0, 0.0), point(0.01, 0.0), point(0.01, 0.01), point(0.0, 0.01)])),
        ("transform", matrix.clone()),
        ("transform-inverse", matrix),
        ("flip-x", none.clone()),
        ("flip-y", none),
        ("r1", zero.clone()),
        ("r2", zero.clone()),
        ("r3", zero.clone()),
        ("r4", zero),
        ("hide-fill-on-export", Transit::Bool(false)),
        ("proportion", Transit::Float(1.0)),
        ("proportion-lock", Transit::Bool(false)),
        ("fills", Transit::vector([fill])),
        ("strokes", Transit::Vector(Vec::new())),
        ("shapes", Transit::Vector(Vec::new())),
    ]);
    let objects = Transit::Map(vec![(Transit::Uuid(Uuid::nil()), Transit::tagged("shape", shape))]);
    Transit::map([("id", Transit::Uuid(id)), ("name", Transit::str(name)), ("objects", objects)])
}

/// What contains shapes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Container {
    Page(Uuid),
    Component(Uuid),
}

struct Editor<'a> {
    data: &'a mut Transit,
    /// The shapes of the containers in use. They are taken out of `data` until the end.
    containers: HashMap<Container, Objects>,
    /// The tokens library while changes work on it, also taken out of `data`.
    tokens: Option<TokensLib>,
    /// Shapes with a relevant change; their components get a new modification time at the end.
    touched: Vec<(Container, Option<Uuid>)>,
}

fn uuid(change: &Transit, key: &str) -> Result<Uuid> {
    optional_uuid(change, key)?.ok_or_else(|| invalid(format!("'{key}' is missing")))
}

fn optional_uuid(change: &Transit, key: &str) -> Result<Option<Uuid>> {
    match change.get_some(key) {
        None => Ok(None),
        Some(value) => value.as_uuid().map(Some).ok_or_else(|| invalid(format!("'{key}' is no UUID"))),
    }
}

fn text<'a>(change: &'a Transit, key: &str) -> Result<&'a str> {
    change.get(key).and_then(Transit::as_str).ok_or_else(|| invalid(format!("'{key}' is missing")))
}

fn name<'a>(change: &'a Transit, key: &str) -> Result<&'a str> {
    change.get(key).and_then(Transit::as_name).ok_or_else(|| invalid(format!("'{key}' is missing")))
}

fn value<'a>(change: &'a Transit, key: &str) -> Result<&'a Transit> {
    change.get_some(key).ok_or_else(|| invalid(format!("'{key}' is missing")))
}

fn uuids(change: &Transit, key: &str) -> Result<Vec<Uuid>> {
    let items = change.get(key).and_then(Transit::items).ok_or_else(|| invalid(format!("'{key}' is missing")))?;
    items.iter().map(|item| item.as_uuid().ok_or_else(|| invalid(format!("'{key}' has an entry that is no UUID")))).collect()
}

fn strings(change: &Transit, key: &str) -> Result<Vec<String>> {
    optional_strings(change, key)?.ok_or_else(|| invalid(format!("'{key}' is missing")))
}

fn optional_strings(change: &Transit, key: &str) -> Result<Option<Vec<String>>> {
    let Some(value) = change.get_some(key) else { return Ok(None) };
    let items = value.items().ok_or_else(|| invalid(format!("'{key}' is no list")))?;
    let texts = items.iter().map(|item| item.as_str().map(str::to_owned).ok_or_else(|| invalid(format!("'{key}' has an entry that is no text"))));
    texts.collect::<Result<_>>().map(Some)
}

/// The map in `key`, created when it does not exist.
fn child(map: &mut Transit, key: Transit) -> Result<&mut Transit> {
    if map.get_key(&key).is_none_or(Transit::is_nil) {
        map.set_key(key.clone(), Transit::Map(Vec::new()));
    }
    map.get_key_mut(&key).ok_or_else(|| invalid("the file data has an unexpected form"))
}

fn merge(target: &mut Transit, source: Transit) {
    let entries = match source {
        Transit::Map(entries) => entries,
        Transit::Tagged(_, inner) => return merge(target, *inner),
        _ => return,
    };
    for (key, value) in entries {
        target.set_key(key, value);
    }
}

fn touch(item: &mut Transit) {
    item.set("modified-at", Transit::now());
}

/// Sets `id` in the map `attr` of a page, or removes it. The map disappears with its last entry.
fn set_or_remove(page: &mut Transit, attr: &str, key: Transit, value: Option<Transit>) -> Result<()> {
    if let Some(value) = value {
        child(page, Transit::kw(attr))?.set_key(key, value);
        return Ok(());
    }
    if let Some(map) = page.get_mut(attr) {
        map.remove_key(&key);
    }
    if page.get(attr).and_then(Transit::entries).is_none_or(Vec::is_empty) {
        page.remove(attr);
    }
    Ok(())
}

fn set_plugin_data(target: &mut Transit, change: &Transit) -> Result<()> {
    let (namespace, key) = (Transit::kw(name(change, "namespace")?), Transit::str(text(change, "key")?));
    match change.get_some("value") {
        Some(value) => {
            child(child(target, Transit::kw("plugin-data"))?, namespace)?.set_key(key, value.clone());
        }
        None => {
            if let Some(map) = target.get_mut("plugin-data").and_then(|data| data.get_key_mut(&namespace)) {
                map.remove_key(&key);
            }
        }
    }
    Ok(())
}

/// Shapes of a page or component inside of a change.
fn incoming_objects(value: &Transit) -> Result<Transit> {
    let mut objects = Objects::read(value.clone())?;
    objects.update_all(normalize_shape);
    Ok(objects.into_transit())
}

fn container(change: &Transit) -> Result<Option<Container>> {
    Ok(match optional_uuid(change, "page-id")? {
        Some(id) => Some(Container::Page(id)),
        None => optional_uuid(change, "component-id")?.map(Container::Component),
    })
}

impl Editor<'_> {
    fn process(&mut self, change: &Transit) -> Result<()> {
        let kind = name(change, "type")?;
        match kind {
            "set-comment-thread-position" => self.set_comment_position(change),
            "set-guide" => self.set_page_item(change, "guides"),
            "set-flow" => self.set_page_item(change, "flows"),
            "set-default-grid" => {
                let key = Transit::kw(name(change, "grid-type")?);
                let params = change.get_some("params").cloned().map(normalize);
                match self.page(uuid(change, "page-id")?) {
                    Some(page) => set_or_remove(page, "default-grids", key, params),
                    None => Ok(()),
                }
            }

            "add-obj" => {
                let (id, shape) = (uuid(change, "id")?, value(change, "obj")?);
                if shape.entries().is_none() {
                    return Err(invalid("'obj' is no shape"));
                }
                uuid(change, "frame-id")?;
                self.edit(change, |objects| objects.add(id, shape, change))
            }
            "mod-obj" => self.modify_object(change),
            "del-obj" => {
                let id = uuid(change, "id")?;
                self.edit(change, |objects| objects.delete(id, truthy(change, "ignore-touched")))
            }
            "fix-obj" => {
                let (id, fix) = (uuid(change, "id")?, change.get_some("fix"));
                if fix.is_some_and(|fix| fix.as_name() != Some("broken-children")) {
                    return Err(invalid("this fix is not implemented"));
                }
                self.edit(change, |objects| objects.fix_children(id))
            }
            "mov-objects" => {
                uuid(change, "parent-id")?;
                self.edit(change, |objects| objects.relocate(change))
            }
            "reorder-children" => {
                let (parent, order) = (uuid(change, "parent-id")?, uuids(change, "shapes")?);
                let mut changed = false;
                self.edit(change, |objects| {
                    changed = objects.reorder(parent, &order, truthy(change, "allow-altering-copies"));
                })?;
                if let (true, Some(container)) = (changed, container(change)?) {
                    self.touched.push((container, None));
                }
                Ok(())
            }
            "reg-objects" => {
                let ids = uuids(change, "shapes")?;
                match self.objects(container(change)?)? {
                    Some(objects) => objects.update_groups(&ids),
                    None => Ok(()),
                }
            }

            "add-page" => self.add_page(change),
            "mod-page" => self.modify_page(change),
            "del-page" => {
                let id = uuid(change, "id")?;
                self.containers.remove(&Container::Page(id));
                self.set_pages(|pages| pages.retain(|page| *page != id));
                self.remove_item("pages-index", id);
                Ok(())
            }
            "mov-page" => {
                let id = uuid(change, "id")?;
                let index = change.get("index").and_then(Transit::as_i64).ok_or_else(|| invalid("'index' is missing"))?;
                self.set_pages(|pages| *pages = insert_at(pages, index, &[id]));
                Ok(())
            }
            "set-plugin-data" => self.set_plugin_data(change),

            "add-color" => self.set_asset("colors", value(change, "color")?, true),
            "mod-color" => self.set_asset("colors", value(change, "color")?, false),
            "del-color" => self.delete_asset("colors", change),
            "add-typography" => self.set_asset("typographies", value(change, "typography")?, true),
            "mod-typography" => {
                let typography = value(change, "typography")?;
                if let Some(item) = self.item("typographies", uuid(typography, "id")?) {
                    merge(item, normalize(typography.clone()));
                    touch(item);
                }
                Ok(())
            }
            "del-typography" => self.delete_asset("typographies", change),
            "add-media" => {
                let object = value(change, "object")?;
                let id = Transit::Uuid(uuid(object, "id")?);
                child(self.data, Transit::kw("media"))?.set_key(id, normalize(object.clone()));
                Ok(())
            }
            "mod-media" => {
                let object = value(change, "object")?;
                if let Some(item) = self.item("media", uuid(object, "id")?) {
                    merge(item, normalize(object.clone()));
                }
                Ok(())
            }
            "del-media" => {
                self.remove_item("media", uuid(change, "id")?);
                Ok(())
            }

            "add-component" => self.add_component(change),
            "mod-component" => self.modify_component(change),
            "del-component" => self.delete_component(change),
            "restore-component" => self.restore_component(change),
            "purge-component" => {
                let id = uuid(change, "id")?;
                self.containers.remove(&Container::Component(id));
                self.delete_asset("components", change)
            }

            "set-tokens-lib" => {
                let lib = change.get_some("tokens-lib").map(TokensLib::from_transit).transpose()?;
                if lib.is_none() {
                    self.data.remove("tokens-lib");
                }
                self.tokens = lib;
                Ok(())
            }
            "set-token" => {
                let (set, token) = (uuid(change, "set-id")?, uuid(change, "token-id")?);
                self.edit_tokens(|lib| lib.change_token(set, token, change.get_some("attrs")))
            }
            "set-token-set" => {
                let id = uuid(change, "id")?;
                self.edit_tokens(|lib| lib.change_set(id, change.get_some("attrs")))
            }
            "set-token-theme" => {
                let id = uuid(change, "id")?;
                self.edit_tokens(|lib| lib.change_theme(id, change.get_some("attrs")))
            }
            "rename-token-set-group" => {
                let (path, new_name) = (strings(change, "set-group-path")?, text(change, "set-group-fname")?);
                self.edit_tokens(|lib| {
                    lib.rename_group(&path, new_name);
                    Ok(())
                })
            }
            "move-token-set" | "move-token-set-group" => {
                let (from, to) = (strings(change, "from-path")?, strings(change, "to-path")?);
                let (before, before_group) = (optional_strings(change, "before-path")?, truthy(change, "before-group"));
                self.edit_tokens(|lib| {
                    if kind == "move-token-set" {
                        lib.move_set(&from, &to, before.as_deref(), before_group);
                    } else {
                        lib.move_group(&from, &to, before.as_deref(), before_group);
                    }
                    Ok(())
                })
            }
            "set-tokens-status" => {
                self.edit_tokens(|_| Ok(()))?;
                let status = tokens_status(change.get("theme-ids"), change.get("set-ids"));
                self.data.set("tokens-status", status);
                Ok(())
            }
            "set-own-tokens-status" => {
                let (themes, sets) = (change.get_some("theme-ids"), change.get_some("set-ids"));
                if themes.is_none() && sets.is_none() {
                    self.data.remove("own-tokens-status");
                } else {
                    self.data.set("own-tokens-status", tokens_status(themes, sets));
                }
                Ok(())
            }
            "set-tokens-source" => {
                let source = optional_uuid(change, "library-id")?;
                match source.filter(|source| Some(*source) != self.file_id()) {
                    Some(source) => self.data.set("tokens-source", source),
                    None => self.data.remove("tokens-source"),
                };
                Ok(())
            }
            "set-base-font-size" => {
                let size = text(change, "base-font-size")?;
                child(self.data, Transit::kw("options"))?.set("base-font-size", size);
                Ok(())
            }
            other => Err(invalid(format!("the type '{other}' is unknown"))),
        }
    }

    // --- access

    fn file_id(&self) -> Option<Uuid> {
        self.data.get("id").and_then(Transit::as_uuid)
    }

    fn item(&mut self, map: &str, id: Uuid) -> Option<&mut Transit> {
        self.data.get_mut(map)?.get_key_mut(&Transit::Uuid(id))
    }

    fn remove_item(&mut self, map: &str, id: Uuid) {
        if let Some(map) = self.data.get_mut(map) {
            map.remove_key(&Transit::Uuid(id));
        }
    }

    fn page(&mut self, id: Uuid) -> Option<&mut Transit> {
        self.item("pages-index", id)
    }

    fn container(&mut self, container: Container) -> Option<&mut Transit> {
        match container {
            Container::Page(id) => self.page(id),
            Container::Component(id) => self.item("components", id),
        }
    }

    /// The shapes of a page or component; `None` when it does not exist.
    fn objects(&mut self, container: Option<Container>) -> Result<Option<&mut Objects>> {
        let Some(key) = container else { return Ok(None) };
        if !self.containers.contains_key(&key) {
            let Some(container) = self.container(key) else { return Ok(None) };
            if container.entries().is_none() {
                return Err(invalid("a page is stored outside of the file data"));
            }
            let objects = container.get_mut("objects").map(std::mem::take);
            self.containers.insert(key, Objects::read(objects.unwrap_or_default())?);
        }
        Ok(self.containers.get_mut(&key))
    }

    fn edit(&mut self, change: &Transit, action: impl FnOnce(&mut Objects)) -> Result<()> {
        if let Some(objects) = self.objects(container(change)?)? {
            action(objects);
        }
        Ok(())
    }

    /// Puts the shapes of a container back into the data.
    fn put_back(&mut self, container: Container) {
        if let Some(objects) = self.containers.remove(&container)
            && let Some(target) = self.container(container)
            && objects.present
        {
            target.set("objects", objects.into_transit());
        }
    }

    fn finish(mut self) {
        for container in self.containers.keys().copied().collect::<Vec<_>>() {
            self.put_back(container);
        }
        if let Some(lib) = self.tokens.take() {
            self.data.set("tokens-lib", lib.into_transit());
        }
        if let Some(entries) = self.data.entries_mut() {
            entries.retain(|(_, value)| !value.is_nil());
        }
    }

    // --- shapes

    fn modify_object(&mut self, change: &Transit) -> Result<()> {
        let id = uuid(change, "id")?;
        let operations = change.get("operations").and_then(Transit::items).ok_or_else(|| invalid("'operations' is missing"))?;
        let Some(key) = container(change)? else { return Ok(()) };
        let Some(entry) = self.objects(Some(key))?.and_then(|objects| objects.entry_mut(id)) else { return Ok(()) };
        for operation in operations {
            let ignore = Ignore::read(operation);
            let shape = &mut entry.shape;
            let kind = shape.get("type").and_then(Transit::as_name).unwrap_or_default().to_owned();
            match name(operation, "type")? {
                "set" => {
                    let attr = name(operation, "attr")?;
                    let value = operation.get("val").cloned().unwrap_or_default();
                    entry.touched = shape::set_attr(shape, attr, normalize_attr(&kind, attr, value), ignore);
                }
                "assign" => {
                    let values = value(operation, "value")?.entries().ok_or_else(|| invalid("'value' is no map"))?;
                    for (attr, value) in values {
                        let attr = attr.as_name().ok_or_else(|| invalid("an attribute has no name"))?;
                        let value = normalize_attr(&kind, attr, value.clone());
                        if attr != "type" && !value.equals(shape.get(attr).unwrap_or(&Transit::Nil)) {
                            entry.touched = shape::set_attr(shape, attr, value, ignore);
                        }
                    }
                }
                "set-touched" => shape::set_touched(shape, operation.get("touched")),
                "set-remote-synced" => shape::set_remote_synced(shape, truthy(operation, "remote-synced")),
                other => return Err(invalid(format!("the operation '{other}' is unknown"))),
            }
        }
        if entry.touched {
            self.touched.push((key, Some(id)));
        }
        Ok(())
    }

    /// A component is modified when a shape of its main instance is touched.
    fn update_components(&mut self) -> Result<()> {
        let mut touched = std::mem::take(&mut self.touched);
        touched.dedup();
        for (container, id) in touched {
            let root = self.objects(Some(container))?.zip(id).and_then(|(objects, id)| objects.component_root(id));
            let main = root.filter(|root| root.get("main-instance") == Some(&Transit::Bool(true)));
            let component = match (main, container) {
                (Some(main), _) => main.get("component-id").and_then(Transit::as_uuid),
                (None, Container::Component(id)) => Some(id),
                (None, Container::Page(_)) => None,
            };
            if let Some(component) = component.and_then(|id| self.item("components", id)) {
                touch(component);
            }
        }
        Ok(())
    }

    // --- pages

    fn set_pages(&mut self, action: impl FnOnce(&mut Vec<Uuid>)) {
        let pages = self.data.get("pages").and_then(Transit::items);
        let mut pages: Vec<Uuid> = pages.into_iter().flatten().filter_map(Transit::as_uuid).collect();
        action(&mut pages);
        self.data.set("pages", Transit::Vector(pages.into_iter().map(Transit::Uuid).collect()));
    }

    fn add_page(&mut self, change: &Transit) -> Result<()> {
        let (id, name) = (optional_uuid(change, "id")?, change.get("name").and_then(Transit::as_str));
        let mut page = match (id, name, change.get_some("page")) {
            (Some(_), Some(_), Some(_)) => return Err(invalid("a new page needs a name or the page, not both")),
            (Some(id), Some(name), None) => empty_page(id, name),
            (_, _, Some(page)) => {
                let mut page = page.clone();
                let objects = page.remove("objects");
                let mut page = normalize(page);
                if let Some(objects) = objects {
                    page.set("objects", incoming_objects(&objects)?);
                }
                page
            }
            _ => return Err(invalid("a new page needs a name or the page")),
        };
        let id = uuid(&page, "id")?;
        let index = page.remove("index").and_then(|index| index.as_i64());
        self.set_pages(|pages| match index {
            _ if pages.contains(&id) => {}
            Some(index) => *pages = insert_at(pages, index, &[id]),
            None => pages.push(id),
        });
        self.containers.remove(&Container::Page(id));
        child(self.data, Transit::kw("pages-index"))?.set_key(Transit::Uuid(id), page);
        Ok(())
    }

    fn modify_page(&mut self, change: &Transit) -> Result<()> {
        let Some(page) = self.page(uuid(change, "id")?) else { return Ok(()) };
        if let Some(name) = change.get("name").and_then(Transit::as_str) {
            page.set("name", name);
        }
        for key in ["background", "background-token", "pixel-grid-color", "pixel-grid-opacity"] {
            match change.get(key) {
                Some(Transit::Nil) => {
                    page.remove(key);
                }
                Some(value) if value.as_str().is_some() || key == "pixel-grid-opacity" && value.as_f64().is_some() => {
                    page.set(key, value.clone());
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn set_page_item(&mut self, change: &Transit, attr: &str) -> Result<()> {
        let id = uuid(change, "id")?;
        let mut params = change.get_some("params").cloned().map(normalize);
        if let Some(params) = &mut params {
            params.set("id", id);
        }
        match self.page(uuid(change, "page-id")?) {
            Some(page) => set_or_remove(page, attr, Transit::Uuid(id), params),
            None => Ok(()),
        }
    }

    fn set_comment_position(&mut self, change: &Transit) -> Result<()> {
        const ATTR: &str = "comment-thread-positions";
        let thread = Transit::Uuid(uuid(change, "comment-thread-id")?);
        let Some(page) = self.page(uuid(change, "page-id")?) else { return Ok(()) };
        if let (Some(position), Some(frame)) = (change.get_some("position"), change.get_some("frame-id")) {
            let position = Transit::map([("frame-id", frame.clone()), ("position", normalize(position.clone()))]);
            child(page, Transit::kw(ATTR))?.set_key(thread, position);
        } else if let Some(positions) = page.get_mut(ATTR) {
            positions.remove_key(&thread);
        } else {
            page.set(ATTR, Transit::Nil);
        }
        Ok(())
    }

    fn set_plugin_data(&mut self, change: &Transit) -> Result<()> {
        let map = match name(change, "object-type")? {
            "file" => return set_plugin_data(self.data, change),
            "shape" => {
                let (id, page) = (uuid(change, "object-id")?, Container::Page(uuid(change, "page-id")?));
                let shape = self.objects(Some(page))?.and_then(|objects| objects.get_mut(id));
                return shape.map_or(Ok(()), |shape| set_plugin_data(shape, change));
            }
            "page" => "pages-index",
            "color" => "colors",
            "typography" => "typographies",
            "component" => "components",
            other => return Err(invalid(format!("'{other}' cannot have plugin data"))),
        };
        self.item(map, uuid(change, "object-id")?).map_or(Ok(()), |item| set_plugin_data(item, change))
    }

    // --- library

    fn set_asset(&mut self, map: &str, asset: &Transit, create: bool) -> Result<()> {
        let id = uuid(asset, "id")?;
        if create || self.item(map, id).is_some() {
            let mut asset = normalize(asset.clone());
            touch(&mut asset);
            child(self.data, Transit::kw(map))?.set_key(Transit::Uuid(id), asset);
        }
        Ok(())
    }

    fn delete_asset(&mut self, map: &str, change: &Transit) -> Result<()> {
        self.remove_item(map, uuid(change, "id")?);
        Ok(())
    }

    fn add_component(&mut self, change: &Transit) -> Result<()> {
        let id = uuid(change, "id")?;
        let mut component = Transit::Map(Vec::new());
        for key in ["id", "name", "path", "main-instance-id", "main-instance-page"] {
            component.set(key, change.get(key).cloned().unwrap_or_default());
        }
        for key in ["annotation", "variant-id", "variant-properties"] {
            if let Some(value) = change.get(key).filter(|value| value.is_truthy()) {
                component.set(key, value.clone());
            }
        }
        touch(&mut component);
        self.containers.remove(&Container::Component(id));
        child(self.data, Transit::kw("components"))?.set_key(Transit::Uuid(id), component);
        Ok(())
    }

    fn modify_component(&mut self, change: &Transit) -> Result<()> {
        let id = uuid(change, "id")?;
        self.put_back(Container::Component(id));
        let objects = change.get_some("objects").map(incoming_objects).transpose()?;
        let Some(component) = self.item("components", id) else { return Ok(()) };
        let mut modified = false;
        for key in ["name", "path", "main-instance-id", "main-instance-page"] {
            if let Some(value) = change.get_some(key) {
                modified |= !component.set(key, value.clone()).unwrap_or_default().equals(value);
            }
        }
        for key in ["modified-at", "annotation", "variant-id", "variant-properties"] {
            match change.get_some(key) {
                Some(value) => component.set(key, value.clone()),
                None if key != "modified-at" => component.remove(key),
                None => None,
            };
        }
        let old = match objects {
            Some(objects) => component.set("objects", objects),
            None => component.remove("objects"),
        };
        let ids = |objects: Option<&Transit>| {
            let entries = objects.and_then(Transit::entries).into_iter().flatten();
            let mut ids: Vec<Uuid> = entries.filter_map(|(key, _)| key.as_uuid()).collect();
            ids.sort_unstable();
            ids
        };
        if modified || ids(old.as_ref()) != ids(component.get("objects")) {
            touch(component);
        }
        Ok(())
    }

    /// A deleted component keeps the shapes of its main instance, so that it can be restored.
    fn delete_component(&mut self, change: &Transit) -> Result<()> {
        let id = uuid(change, "id")?;
        if truthy(change, "skip-undelete?") {
            self.containers.remove(&Container::Component(id));
            return self.delete_asset("components", change);
        }
        self.put_back(Container::Component(id));
        let Some(component) = self.item("components", id) else { return Ok(()) };
        let loaded = component.get_some("objects").is_some();
        let [page, main] =
            ["main-instance-page", "main-instance-id"].map(|key| component.get(key).and_then(Transit::as_uuid));
        let mut shapes = Vec::new();
        if let (false, Some(main)) = (loaded, main)
            && let Some(objects) = self.objects(page.map(Container::Page))?
        {
            for id in [main].into_iter().chain(objects.descendants(main)) {
                if let Some(shape) = objects.get(id) {
                    let mut shape = shape.clone();
                    shape::move_shape(&mut shape, change.get_some("delta"));
                    shapes.push((Transit::Uuid(id), shape));
                }
            }
        }
        if let Some(component) = self.item("components", id) {
            if !loaded {
                component.set("objects", Transit::Map(shapes));
            }
            touch(component);
            component.set("deleted", true);
        }
        Ok(())
    }

    fn restore_component(&mut self, change: &Transit) -> Result<()> {
        let (id, page_id) = (uuid(change, "id")?, optional_uuid(change, "page-id")?);
        self.containers.remove(&Container::Component(id));
        let Some(component) = self.item("components", id) else { return Ok(()) };
        component.remove("objects");
        component.remove("deleted");
        if let Some(page_id) = page_id {
            component.set("main-instance-page", page_id);
        }
        touch(component);
        if component.get_some("variant-id").is_some() {
            let [page, main] =
                ["main-instance-page", "main-instance-id"].map(|key| component.get(key).and_then(Transit::as_uuid));
            let objects = self.objects(page.map(Container::Page))?;
            let main = objects.zip(main).and_then(|(objects, main)| objects.get(main));
            let variant = main.and_then(|main| main.get("variant-id")).cloned().unwrap_or_default();
            if let Some(component) = self.item("components", id) {
                component.set("variant-id", variant);
            }
        }
        Ok(())
    }

    // --- tokens

    /// Works on the library of the file, which is created when there is none and the file does not use the library of
    /// another file.
    fn edit_tokens(&mut self, action: impl FnOnce(&mut TokensLib) -> Result<()>) -> Result<()> {
        if self.tokens.is_none() {
            let source = self.data.get_some("tokens-source").and_then(Transit::as_uuid);
            let own = source.is_none() || source == self.file_id();
            self.tokens = match self.data.get_some("tokens-lib") {
                Some(lib) => Some(TokensLib::from_transit(lib)?),
                None if own => Some(TokensLib::new()),
                None => None,
            };
        }
        if self.data.get_some("tokens-status").is_none() {
            self.data.set("tokens-status", tokens_status(None, None));
        }
        self.tokens.as_mut().map_or(Ok(()), action)
    }
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
