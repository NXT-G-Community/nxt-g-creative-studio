// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/types/shape_tree.cljc and files/changes.cljc.

//! The shapes of one page or component and the changes of their tree (`common/types/shape_tree.cljc` and
//! `common/files/changes.cljc` of Penpot 2.20.0).

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::super::transit::Transit;
use super::path;
use super::shape::{in_copy, is_kind, normalize_shape, truthy};
use crate::error::{Result, StudioError};

const LAZY_MAP_TAG: &str = "penpot/objects-map/v2";

pub struct Entry {
    pub shape: Transit,
    /// The last attribute change of the shape counts as touched.
    pub touched: bool,
}

/// Shapes by id, in the order of the original map.
#[derive(Default)]
pub struct Objects {
    entries: Vec<Option<(Uuid, Entry)>>,
    index: HashMap<Uuid, usize>,
    /// The container has an objects map, even if it is empty.
    pub present: bool,
}

fn child_ids(shape: &Transit) -> impl Iterator<Item = Uuid> {
    shape.get("shapes").and_then(Transit::items).into_iter().flatten().filter_map(Transit::as_uuid)
}

fn id_of(shape: &Transit, key: &str) -> Option<Uuid> {
    shape.get(key).and_then(Transit::as_uuid)
}

fn id_vector(ids: impl IntoIterator<Item = Uuid>) -> Transit {
    Transit::Vector(ids.into_iter().map(Transit::Uuid).collect())
}

/// `d/insert-at-index`: the new elements leave their old places. An index outside the list means its end or start.
pub fn insert_at(list: &[Uuid], index: i64, new: &[Uuid]) -> Vec<Uuid> {
    let index = usize::try_from(index).unwrap_or(0).min(list.len());
    let old = |part: &[Uuid]| part.iter().copied().filter(|id| !new.contains(id)).collect::<Vec<_>>();
    [old(&list[..index]), new.to_vec(), old(&list[index..])].concat()
}

impl Objects {
    /// Reads a plain map of shapes or the lazy form of the backend, where every shape is an encoded string.
    pub fn read(value: Transit) -> Result<Self> {
        if value.is_nil() {
            return Ok(Self::default());
        }
        let lazy = value.tag() == Some(LAZY_MAP_TAG);
        let map = match value {
            Transit::Tagged(_, inner) => *inner,
            other => other,
        };
        let Transit::Map(entries) = map else {
            return Err(StudioError::InvalidInput("the shapes of a page are no map".into()));
        };
        let mut objects = Self { present: true, ..Self::default() };
        for (key, shape) in entries {
            let id = key.as_uuid().ok_or_else(|| StudioError::InvalidInput("a shape id is no UUID".into()))?;
            let shape = match shape {
                Transit::Str(text) if lazy => Transit::decode(text.as_bytes())?,
                other => other,
            };
            objects.insert(id, shape);
        }
        Ok(objects)
    }

    pub fn into_transit(self) -> Transit {
        Transit::Map(self.entries.into_iter().flatten().map(|(id, entry)| (Transit::Uuid(id), entry.shape)).collect())
    }

    pub fn contains(&self, id: Uuid) -> bool {
        self.index.contains_key(&id)
    }

    pub fn get(&self, id: Uuid) -> Option<&Transit> {
        let entry = self.entries.get(*self.index.get(&id)?)?.as_ref()?;
        Some(&entry.1.shape)
    }

    pub fn entry_mut(&mut self, id: Uuid) -> Option<&mut Entry> {
        let entry = self.entries.get_mut(*self.index.get(&id)?)?.as_mut()?;
        Some(&mut entry.1)
    }

    pub fn get_mut(&mut self, id: Uuid) -> Option<&mut Transit> {
        self.entry_mut(id).map(|entry| &mut entry.shape)
    }

    pub fn insert(&mut self, id: Uuid, shape: Transit) {
        self.present = true;
        let entry = Some((id, Entry { shape, touched: false }));
        match self.index.get(&id) {
            Some(&slot) => self.entries[slot] = entry,
            None => {
                self.index.insert(id, self.entries.len());
                self.entries.push(entry);
            }
        }
    }

    pub fn update_all(&mut self, update: impl Fn(Transit) -> Transit) {
        for (_, entry) in self.entries.iter_mut().flatten() {
            entry.shape = update(std::mem::take(&mut entry.shape));
        }
    }

    fn remove(&mut self, id: Uuid) {
        if let Some(slot) = self.index.remove(&id) {
            self.entries[slot] = None;
        }
    }

    /// All shapes below `id`, without itself.
    pub fn descendants(&self, id: Uuid) -> Vec<Uuid> {
        let mut result = Vec::new();
        let mut seen = HashSet::from([id]);
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            for child in self.get(id).into_iter().flat_map(child_ids) {
                if seen.insert(child) {
                    result.push(child);
                    pending.push(child);
                }
            }
        }
        result
    }

    /// The parents of a shape, from the inside to the outside. The last one does not need to exist.
    fn parents(&self, id: Uuid) -> Vec<Uuid> {
        let mut result = Vec::new();
        let mut current = id;
        while let Some(parent) = self.get(current).and_then(|shape| id_of(shape, "parent-id")) {
            if parent == current || result.contains(&parent) {
                break;
            }
            result.push(parent);
            current = parent;
        }
        result
    }

    /// `get-component-shape` with `allow-main?`: the shape at the top of the component that contains `id`.
    pub fn component_root(&self, id: Uuid) -> Option<&Transit> {
        let mut shape = self.get(id)?;
        for _ in 0..=self.entries.len() {
            if is_kind(shape, "frame") && id_of(shape, "id") == Some(Uuid::nil()) {
                return None;
            }
            if shape.get("component-root") == Some(&Transit::Bool(true)) {
                return Some(shape);
            }
            let parent = id_of(shape, "parent-id").and_then(|id| self.get(id));
            if shape.get_some("component-id").is_some() && !parent.is_some_and(in_copy) {
                return Some(shape);
            }
            shape = parent?;
        }
        None
    }

    // --- changes

    pub fn add(&mut self, id: Uuid, shape: &Transit, change: &Transit) {
        let known = |objects: &Self, id: Option<Uuid>| id.filter(|id| objects.contains(*id)).unwrap_or_default();
        let frame_id = id_of(change, "frame-id");
        let parent_id = known(self, id_of(change, "parent-id").or(frame_id));
        let mut shape = normalize_shape(shape.clone());
        shape.set("frame-id", known(self, frame_id));
        shape.set("parent-id", parent_id);
        shape.set("id", id);
        self.insert(id, shape);
        if id == parent_id {
            return;
        }
        if let Some(parent) = self.get_mut(parent_id) {
            let mut children: Vec<Uuid> = child_ids(parent).collect();
            if !children.contains(&id) {
                match change.get("index").and_then(Transit::as_i64) {
                    Some(index) => children = insert_at(&children, index, &[id]),
                    None => children.push(id),
                }
            }
            parent.set("shapes", id_vector(children));
            if in_copy(parent) && !truthy(change, "ignore-touched") {
                parent.remove("remote-synced");
            }
        }
    }

    pub fn delete(&mut self, id: Uuid, ignore_touched: bool) {
        let Some(target) = self.get(id) else { return };
        let parent_id = id_of(target, "parent-id").or_else(|| id_of(target, "frame-id"));
        for child in self.descendants(id) {
            self.remove(child);
        }
        self.remove(id);
        if let Some(parent) = parent_id.and_then(|id| self.get_mut(id)) {
            let children = id_vector(child_ids(parent).filter(|child| *child != id));
            parent.set("shapes", children);
            if in_copy(parent) && !ignore_touched {
                parent.remove("remote-synced");
            }
        }
    }

    /// `:fix-obj`: forgets children that do not exist.
    pub fn fix_children(&mut self, id: Uuid) {
        let Some(shape) = self.get(id).filter(|shape| shape.get("shapes").is_some()) else { return };
        let children = id_vector(child_ids(shape).filter(|child| self.contains(*child)));
        if let Some(shape) = self.get_mut(id) {
            shape.set("shapes", children);
        }
    }

    /// Returns whether the order changed.
    pub fn reorder(&mut self, parent_id: Uuid, order: &[Uuid], allow_copies: bool) -> bool {
        let Some(parent) = self.get_mut(parent_id).filter(|parent| parent.get_some("shapes").is_some()) else {
            return false;
        };
        if in_copy(parent) && !allow_copies {
            return false;
        }
        let old: Vec<Uuid> = child_ids(parent).collect();
        let mut new = old.clone();
        // Unknown children come first.
        new.sort_by_key(|id| order.iter().position(|other| other == id));
        if new == old {
            return false;
        }
        parent.set("shapes", id_vector(new));
        true
    }

    fn may_move(&self, id: Uuid, parent_id: Uuid, allow_copies: bool) -> bool {
        let Some(shape) = self.get(id) else { return false };
        let descendants = self.descendants(id);
        if id == parent_id || descendants.contains(&parent_id) {
            return false;
        }
        let component = |id: &Uuid| self.get(*id).and_then(|shape| shape.get_some("component-id"));
        let inner: Vec<&Transit> = descendants.iter().chain([&id]).filter_map(component).collect();
        let nested = !inner.is_empty()
            && self.parents(parent_id).iter().chain([&parent_id]).filter_map(component).any(|id| inner.contains(&id));
        let copy = |id: Option<Uuid>| id.and_then(|id| self.get(id)).is_some_and(in_copy);
        !nested && (allow_copies || !copy(id_of(shape, "parent-id")) && !copy(Some(parent_id)))
    }

    /// `:mov-objects`. A move that is not valid changes nothing, because it can meet a deletion on its way.
    pub fn relocate(&mut self, change: &Transit) {
        let Some(parent_id) = id_of(change, "parent-id") else { return };
        let shapes = change.get("shapes").and_then(Transit::items).cloned().unwrap_or_default();
        let ids: Vec<Uuid> = shapes.iter().filter_map(Transit::as_uuid).collect();
        let allow_copies = truthy(change, "allow-altering-copies") || truthy(change, "syncing");
        let valid = !ids.is_empty()
            && ids.len() == shapes.len()
            && ids.iter().all(|id| self.may_move(*id, parent_id, allow_copies));
        let Some(parent) = self.get(parent_id).filter(|_| valid) else { return };

        let mut children: Vec<Uuid> = child_ids(parent).collect();
        let after = id_of(change, "after-shape").and_then(|after| children.iter().position(|id| *id == after));
        let index = after.map(|index| index as i64 + 1).or_else(|| change.get("index").and_then(Transit::as_i64));
        let frame_id = if is_kind(parent, "frame") { parent.get("id") } else { parent.get("frame-id") };
        let frame_id = frame_id.cloned().unwrap_or(Transit::Nil);
        match index {
            Some(index) => {
                let mut unique = Vec::with_capacity(ids.len());
                for id in &ids {
                    if !unique.contains(id) {
                        unique.push(*id);
                    }
                }
                children = insert_at(&children, index, &unique);
            }
            None => {
                for id in &ids {
                    if !children.contains(id) {
                        children.push(*id);
                    }
                }
            }
        }
        if let Some(parent) = self.get_mut(parent_id) {
            parent.set("shapes", id_vector(children));
        }
        for id in ids {
            let old_parent = self.get_mut(id).and_then(|shape| shape.set("parent-id", parent_id));
            let old_parent = old_parent.and_then(|value| value.as_uuid()).filter(|id| *id != parent_id);
            if let Some(old_parent) = old_parent.and_then(|id| self.get_mut(id))
                && old_parent.get("shapes").is_some()
            {
                let children = id_vector(child_ids(old_parent).filter(|child| *child != id));
                old_parent.set("shapes", children);
            }
            self.set_frame(id, &frame_id);
        }
    }

    /// Shapes point to the frame around them. Below a frame nothing changes.
    fn set_frame(&mut self, id: Uuid, frame_id: &Transit) {
        let mut pending = vec![id];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop().filter(|_| seen.len() <= self.entries.len()) {
            let Some(shape) = self.get_mut(id).filter(|_| seen.insert(id)) else { continue };
            shape.set("frame-id", frame_id.clone());
            if !is_kind(shape, "frame") {
                pending.extend(child_ids(shape));
            }
        }
    }

    /// `:reg-objects`: calculates the geometry of the groups and boolean shapes around the given shapes again.
    pub fn update_groups(&mut self, ids: &[Uuid]) -> Result<()> {
        let mut groups: Vec<(usize, Uuid)> = Vec::new();
        for id in ids {
            for id in [*id].into_iter().chain(self.parents(*id)) {
                let group = self.get(id).is_some_and(|shape| is_kind(shape, "group") || is_kind(shape, "bool"));
                if group && !groups.iter().any(|(_, other)| *other == id) {
                    groups.push((self.parents(id).len(), id));
                }
            }
        }
        // Inner groups come first. The order is stable otherwise.
        groups.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        for (_, id) in groups {
            let attrs = self.group_attrs(id).ok_or_else(|| {
                StudioError::InvalidInput(format!("the geometry of the group {id} cannot be calculated"))
            })?;
            if let Some(shape) = self.get_mut(id) {
                for (attr, value) in attrs {
                    shape.set(attr, value);
                }
            }
        }
        Ok(())
    }

    fn group_attrs(&self, id: Uuid) -> Option<Vec<(&'static str, Transit)>> {
        let group = self.get(id)?;
        let mut children = child_ids(group).peekable();
        if children.peek().is_none() {
            return Some(Vec::new());
        }
        if is_kind(group, "bool") {
            let lookup = |id: &Transit| self.get(id.as_uuid()?);
            return Some(Vec::from(path::bool_geometry(group, &lookup)?));
        }
        if truthy(group, "masked-group") {
            let mask = self.get(children.next()?);
            let get = |key: &str| mask.and_then(|mask| mask.get(key)).cloned().unwrap_or(Transit::Nil);
            let selrect = get("selrect");
            let side = |key: &str| selrect.get(key).cloned().unwrap_or(Transit::Nil);
            return Some(vec![
                ("x", side("x")),
                ("y", side("y")),
                ("width", side("width")),
                ("height", side("height")),
                ("points", get("points")),
                ("flip-x", get("flip-x")),
                ("flip-y", get("flip-y")),
                ("selrect", selrect),
            ]);
        }
        let children: Vec<&Transit> = children.filter_map(|id| self.get(id)).collect();
        path::group_geometry(group, &children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u128) -> Uuid {
        Uuid::from_u128(number)
    }

    fn add(objects: &mut Objects, number: u128, kind: &str, parent: u128, index: Option<i64>) {
        let mut change = Transit::map([("frame-id", Uuid::nil()), ("parent-id", id(parent))]);
        change.set("index", index);
        objects.add(id(number), &Transit::map([("type", Transit::kw(kind))]), &change);
    }

    fn children(objects: &Objects, number: u128) -> Vec<u128> {
        objects.get(id(number)).into_iter().flat_map(child_ids).map(|id| id.as_u128()).collect()
    }

    fn tree() -> Objects {
        let mut objects = Objects::default();
        add(&mut objects, 0, "frame", 0, None);
        add(&mut objects, 1, "frame", 0, None);
        add(&mut objects, 2, "group", 1, None);
        add(&mut objects, 3, "rect", 2, None);
        add(&mut objects, 4, "rect", 2, Some(0));
        add(&mut objects, 5, "rect", 99, Some(50));
        objects
    }

    fn relocate(objects: &mut Objects, ids: &[u128], parent: u128, index: Option<i64>) {
        let mut change = Transit::map([("parent-id", id(parent))]);
        change.set("shapes", id_vector(ids.iter().map(|number| id(*number))));
        change.set("index", index);
        objects.relocate(&change);
    }

    #[test]
    fn adds_and_deletes() {
        let mut objects = tree();
        assert_eq!(children(&objects, 0), [1, 5]);
        assert_eq!(children(&objects, 2), [4, 3]);
        objects.delete(id(2), false);
        assert_eq!(children(&objects, 1), []);
        assert!(!objects.contains(id(3)) && !objects.contains(id(4)));
        objects.delete(id(2), false);
        let again = Objects::read(objects.into_transit()).unwrap();
        assert!(again.contains(id(5)) && !again.contains(id(4)));
    }

    #[test]
    fn moves() {
        let mut objects = tree();
        relocate(&mut objects, &[2], 3, None);
        assert_eq!(children(&objects, 1), [2], "a shape cannot move into itself");
        relocate(&mut objects, &[2, 5], 0, Some(0));
        assert_eq!(children(&objects, 0), [2, 5, 1]);
        assert_eq!(children(&objects, 1), []);
        relocate(&mut objects, &[2], 1, None);
        assert_eq!(id_of(objects.get(id(3)).unwrap(), "frame-id"), Some(id(1)));
        assert!(!objects.reorder(id(2), &[id(3)], false), "unknown shapes come first");
        assert!(objects.reorder(id(2), &[id(3), id(4)], false));
        assert_eq!(children(&objects, 2), [3, 4]);
    }

    #[test]
    fn broken_trees_end() {
        let mut objects = tree();
        objects.get_mut(id(3)).unwrap().set("shapes", id_vector([id(2), id(77)]));
        assert_eq!(objects.descendants(id(2)).len(), 3);
        objects.fix_children(id(3));
        assert_eq!(children(&objects, 3), [2]);
        relocate(&mut objects, &[2], 0, None);
        objects.delete(id(2), false);
        assert!(!objects.contains(id(3)));
        assert!(Objects::read(Transit::Int(1)).is_err());
    }
}
