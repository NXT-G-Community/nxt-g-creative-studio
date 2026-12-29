// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/types/tokens_lib.cljc and files/tokens.cljc.

//! The design tokens library of a file (`common/types/tokens_lib.cljc` and `files/tokens.cljc` of Penpot 2.20.0).
//!
//! Sets live in a tree of ordered maps whose keys carry a prefix: `G-` for a group of sets, `S-` for a set. The order
//! of every map is meaningful, it decides which token wins.

use uuid::Uuid;

use super::super::transit::Transit;
use crate::error::{Result, StudioError};

const LIB_TAG: &str = "penpot/tokens-lib";
const SET_TAG: &str = "penpot/token-set";
const THEME_TAG: &str = "penpot/token-theme";
const TOKEN_TAG: &str = "penpot/token";
const STATUS_TAG: &str = "penpot/tokens-status";
const ORDERED_MAP_TAG: &str = "ordered-map";

const HIDDEN_THEME_GROUP: &str = "";
const HIDDEN_THEME_NAME: &str = "__PENPOT__HIDDEN__TOKEN__THEME__";

fn invalid(text: impl std::fmt::Display) -> StudioError {
    StudioError::InvalidInput(format!("design tokens: {text}"))
}

// --- ordered maps

/// An insertion-ordered map with string keys. `assoc` keeps the place of an existing key.
#[derive(Clone, Debug)]
struct Ordered<V>(Vec<(String, V)>);

impl<V> Ordered<V> {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.0.iter().position(|(k, _)| k == key)
    }

    fn get(&self, key: &str) -> Option<&V> {
        self.position(key).map(|index| &self.0[index].1)
    }

    fn assoc(&mut self, key: &str, value: V) {
        match self.position(key) {
            Some(index) => self.0[index].1 = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }

    fn dissoc(&mut self, key: &str) -> Option<V> {
        self.position(key).map(|index| self.0.remove(index).1)
    }

    /// Places `key` just before `before`, or at the end when `before` does not exist.
    fn assoc_before(&mut self, before: &str, key: &str, value: V) {
        let Some(index) = self.position(before) else { return self.assoc(key, value) };
        match self.position(key) {
            // The old value of a key that comes later wins, as when the rest of the map is added again.
            Some(current) if current >= index => {
                let entry = self.0.remove(current);
                self.0.insert(index, entry);
            }
            Some(current) => self.0[current].1 = value,
            None => self.0.insert(index, (key.to_owned(), value)),
        }
    }

    fn values(&self) -> impl Iterator<Item = &V> {
        self.0.iter().map(|(_, value)| value)
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, value)| value)
    }
}

/// A map of maps; the nesting is what `assoc-in` and friends of the original walk through.
trait Nested: Sized {
    fn empty() -> Self;
    fn children(&mut self) -> Option<&mut Ordered<Self>>;
    fn children_ref(&self) -> Option<&Ordered<Self>>;
}

fn get_in<'a, V: Nested>(map: &'a Ordered<V>, path: &[String]) -> Option<&'a V> {
    let (first, rest) = path.split_first()?;
    let value = map.get(first)?;
    if rest.is_empty() { Some(value) } else { get_in(value.children_ref()?, rest) }
}

fn child_map<'a, V: Nested>(map: &'a mut Ordered<V>, key: &str) -> Option<&'a mut Ordered<V>> {
    if map.get(key).is_none_or(|value| value.children_ref().is_none()) {
        map.assoc(key, V::empty());
    }
    let index = map.position(key)?;
    map.0[index].1.children()
}

fn assoc_in<V: Nested>(map: &mut Ordered<V>, path: &[String], value: V) {
    match path {
        [] => {}
        [last] => map.assoc(last, value),
        [first, rest @ ..] => {
            if let Some(children) = child_map(map, first) {
                assoc_in(children, rest, value);
            }
        }
    }
}

fn assoc_in_before<V: Nested>(map: &mut Ordered<V>, before: &[String], path: &[String], value: V) {
    let Some((key, rest)) = path.split_first() else { return };
    let index = before.first().and_then(|key| map.position(key));
    let (Some(before_key), Some(index)) = (before.first(), index) else { return assoc_in(map, path, value) };
    let current = map.position(key);
    if !rest.is_empty() {
        if let Some(children) = child_map(map, key) {
            assoc_in_before(children, &before[1..], rest, value);
        }
        // A group that was created just now sits at the end.
        if key != before_key {
            let from = current.or_else(|| map.position(key));
            if let Some(from) = from {
                let entry = map.0.remove(from);
                map.0.insert(if from < index { index - 1 } else { index }, entry);
            }
        }
    } else if key == before_key {
        map.assoc(key, value);
    } else {
        map.dissoc(key);
        let place = if current.is_some_and(|current| current < index) { index - 1 } else { index };
        map.0.insert(place, (key.clone(), value));
    }
}

/// Also removes the groups that become empty.
fn dissoc_in<V: Nested>(map: &mut Ordered<V>, path: &[String]) {
    match path {
        [] => {}
        [last] => {
            map.dissoc(last);
        }
        [first, rest @ ..] => {
            let Some(index) = map.position(first) else { return };
            if let Some(children) = map.0[index].1.children() {
                dissoc_in(children, rest);
                if children.0.is_empty() {
                    map.0.remove(index);
                }
            }
        }
    }
}

/// Moves an existing key inside its own map.
fn reorder_before<V: Nested>(map: &mut Ordered<V>, group: &[String], key: &str, value: V, before: Option<&str>) {
    if let Some((first, rest)) = group.split_first() {
        if let Some(children) = child_map(map, first) {
            reorder_before(children, rest, key, value, before);
        }
        return;
    }
    if before == Some(key) {
        return;
    }
    map.dissoc(key);
    match before.and_then(|before| map.position(before)) {
        Some(index) => map.0.insert(index, (key.to_owned(), value)),
        None => map.0.push((key.to_owned(), value)),
    }
}

// --- the library

#[derive(Clone, Debug)]
struct TokenSet {
    id: Uuid,
    name: String,
    description: Transit,
    modified_at: Transit,
    tokens: Ordered<Transit>,
}

#[derive(Clone, Debug)]
enum SetNode {
    Group(Ordered<SetNode>),
    Set(TokenSet),
}

impl Nested for SetNode {
    fn empty() -> Self {
        Self::Group(Ordered::new())
    }
    fn children(&mut self) -> Option<&mut Ordered<Self>> {
        match self {
            Self::Group(children) => Some(children),
            Self::Set(_) => None,
        }
    }
    fn children_ref(&self) -> Option<&Ordered<Self>> {
        match self {
            Self::Group(children) => Some(children),
            Self::Set(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
enum ThemeNode {
    Group(Ordered<ThemeNode>),
    Theme(Transit),
}

impl Nested for ThemeNode {
    fn empty() -> Self {
        Self::Group(Ordered::new())
    }
    fn children(&mut self) -> Option<&mut Ordered<Self>> {
        match self {
            Self::Group(children) => Some(children),
            Self::Theme(_) => None,
        }
    }
    fn children_ref(&self) -> Option<&Ordered<Self>> {
        match self {
            Self::Group(children) => Some(children),
            Self::Theme(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TokensLib {
    sets: Ordered<SetNode>,
    themes: Ordered<ThemeNode>,
    active_themes: Vec<String>,
}

fn split_path(name: &str) -> Vec<String> {
    name.split('/').map(str::trim).filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

fn normalize_set_name(name: &str) -> String {
    split_path(name).join("/")
}

fn group_path(path: &[String]) -> Vec<String> {
    path.iter().map(|part| format!("G-{part}")).collect()
}

fn set_path(path: &[String]) -> Vec<String> {
    let Some((last, groups)) = path.split_last() else { return vec!["S-".into()] };
    let mut result = group_path(groups);
    result.push(format!("S-{last}"));
    result
}

fn prefixed_name(name: &str) -> Vec<String> {
    set_path(&split_path(name))
}

fn strings(value: Option<&Transit>) -> Vec<String> {
    value.and_then(Transit::items).into_iter().flatten().filter_map(|item| item.as_str().map(str::to_owned)).collect()
}

/// Entries of an `ordered-map` (pairs) or of a plain map with string keys.
fn ordered_entries(value: &Transit) -> Result<Vec<(String, &Transit)>> {
    let text = |key: &Transit| key.as_name().map(str::to_owned).ok_or_else(|| invalid("a key is no string"));
    match value {
        Transit::Nil => Ok(Vec::new()),
        Transit::Tagged(tag, inner) if tag == ORDERED_MAP_TAG && inner.items().is_some() => inner
            .items()
            .into_iter()
            .flatten()
            .map(|pair| match pair.items().map(Vec::as_slice) {
                Some([key, value]) => Ok((text(key)?, value)),
                _ => Err(invalid("an ordered map has an entry that is no pair")),
            })
            .collect(),
        _ => value
            .entries()
            .ok_or_else(|| invalid("expected a map"))?
            .iter()
            .map(|(key, value)| Ok((text(key)?, value)))
            .collect(),
    }
}

fn ordered_value(entries: impl Iterator<Item = (String, Transit)>) -> Transit {
    let pairs: Vec<Transit> = entries.map(|(key, value)| Transit::Vector(vec![Transit::Str(key), value])).collect();
    Transit::tagged(ORDERED_MAP_TAG, Transit::Vector(pairs))
}

fn or_empty_text(value: Option<&Transit>) -> Transit {
    value.filter(|value| !value.is_nil()).cloned().unwrap_or_else(|| Transit::str(""))
}

fn or_now(value: Option<&Transit>) -> Transit {
    value.filter(|value| value.is_truthy()).cloned().unwrap_or_else(Transit::now)
}

/// A record writes its own fields always, also when they are nil.
fn with_fields(value: &Transit, tag: &str, fields: &[&str]) -> Transit {
    let mut map = Transit::Map(value.entries().cloned().unwrap_or_default());
    for field in fields {
        if map.get(field).is_none() {
            map.set(field, Transit::Nil);
        }
    }
    Transit::tagged(tag, map)
}

fn valid_token_name(name: &str) -> bool {
    let part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "$_-".contains(c));
    !name.starts_with('$') && name.split('.').all(part)
}

fn make_token(attrs: &Transit) -> Result<Transit> {
    let mut token = with_fields(attrs, TOKEN_TAG, &["id", "name", "type", "value", "description", "modified-at"]);
    if token.get_some("id").is_none() {
        token.set("id", Uuid::new_v4());
    }
    token.set("modified-at", or_now(attrs.get("modified-at")));
    token.set("description", or_empty_text(attrs.get("description")));
    if !token.get("name").and_then(Transit::as_str).is_some_and(valid_token_name) {
        return Err(invalid("a token needs a valid name"));
    }
    if attrs.get("value").is_none() {
        return Err(invalid("a token needs a value"));
    }
    match token.get("type") {
        Some(Transit::Keyword(_)) => {}
        Some(Transit::Str(text)) => {
            let keyword = Transit::Keyword(super::super::transit::kebab(text));
            token.set("type", keyword);
        }
        _ => return Err(invalid("a token needs a type")),
    }
    Ok(token)
}

fn make_theme(attrs: &Transit) -> Result<Transit> {
    let mut theme = with_fields(
        attrs,
        THEME_TAG,
        &["id", "name", "group", "description", "is-source", "external-id", "modified-at", "sets"],
    );
    let new_id = Uuid::new_v4();
    theme.set("id", attrs.get("id").and_then(Transit::as_uuid).unwrap_or(new_id));
    theme.set("group", or_empty_text(attrs.get("group")));
    theme.set("description", or_empty_text(attrs.get("description")));
    theme.set("is-source", attrs.get_some("is-source").cloned().unwrap_or(Transit::Bool(false)));
    let external = attrs.get("external-id").filter(|value| value.is_truthy()).cloned();
    theme.set("external-id", external.unwrap_or_else(|| Transit::Str(new_id.to_string())));
    theme.set("modified-at", or_now(attrs.get("modified-at")));
    theme.set("sets", string_set(strings(attrs.get("sets")).iter().map(|name| normalize_set_name(name))));
    if theme.get("name").and_then(Transit::as_str).is_none() {
        return Err(invalid("a theme needs a name"));
    }
    Ok(theme)
}

fn string_set(names: impl Iterator<Item = String>) -> Transit {
    let mut result: Vec<Transit> = Vec::new();
    for name in names {
        let name = Transit::Str(name);
        if !result.contains(&name) {
            result.push(name);
        }
    }
    Transit::Set(result)
}

fn set_theme_sets(theme: &mut Transit, names: impl Iterator<Item = String>) {
    let sets = string_set(names);
    theme.set("sets", sets);
    theme.set("modified-at", Transit::now());
}

fn theme_text(theme: &Transit, key: &str) -> String {
    theme.get(key).and_then(Transit::as_str).unwrap_or_default().to_owned()
}

fn theme_path(group: &str, name: &str) -> String {
    format!("{group}/{name}")
}

impl TokenSet {
    fn new(attrs: &Transit) -> Result<Self> {
        let id = match attrs.get_some("id") {
            None => Uuid::new_v4(),
            Some(id) => id.as_uuid().ok_or_else(|| invalid("the id of a set is no UUID"))?,
        };
        let name = attrs.get("name").and_then(Transit::as_str).ok_or_else(|| invalid("a set needs a name"))?;
        let mut tokens = Ordered::new();
        if let Some(value) = attrs.get("tokens") {
            for (name, token) in ordered_entries(value)? {
                tokens.assoc(&name, token.clone());
            }
        }
        Ok(Self {
            id,
            name: normalize_set_name(name),
            description: or_empty_text(attrs.get("description")),
            modified_at: or_now(attrs.get("modified-at")),
            tokens,
        })
    }

    fn renamed(&self, name: String) -> Self {
        Self { name, modified_at: Transit::now(), ..self.clone() }
    }

    fn into_transit(self) -> Transit {
        Transit::tagged(
            SET_TAG,
            Transit::map([
                ("id", Transit::Uuid(self.id)),
                ("name", Transit::Str(self.name)),
                ("description", self.description),
                ("modified-at", self.modified_at),
                ("tokens", ordered_value(self.tokens.0.into_iter())),
            ]),
        )
    }

    fn token_index(&self, id: Uuid) -> Option<usize> {
        self.tokens.0.iter().position(|(_, token)| token.get("id").and_then(Transit::as_uuid) == Some(id))
    }

    fn add_token(&mut self, attrs: &Transit) -> Result<()> {
        let token = make_token(attrs)?;
        self.tokens.assoc(&theme_text(&token, "name"), token);
        self.modified_at = Transit::now();
        Ok(())
    }

    fn update_token(&mut self, index: usize, attrs: &Transit) -> Result<()> {
        let (old_name, previous) = &self.tokens.0[index];
        let old_name = old_name.clone();
        let mut merged = previous.clone();
        for (key, value) in attrs.entries().into_iter().flatten() {
            merged.set_key(key.clone(), value.clone());
        }
        let mut token = make_token(&merged)?;
        if token.equals(previous) {
            return Ok(());
        }
        token.set("modified-at", Transit::now());
        let name = theme_text(&token, "name");
        if name == old_name {
            self.tokens.0[index].1 = token;
        } else {
            self.tokens.assoc_before(&old_name, &name, token);
            self.tokens.dissoc(&old_name);
        }
        self.modified_at = Transit::now();
        Ok(())
    }

    fn delete_token(&mut self, id: Uuid) {
        if let Some(index) = self.token_index(id) {
            self.tokens.0.remove(index);
        }
        self.modified_at = Transit::now();
    }
}

fn read_set_node(value: &Transit) -> Result<SetNode> {
    if value.tag() == Some(SET_TAG) {
        return Ok(SetNode::Set(TokenSet::new(value)?));
    }
    let mut children = Ordered::new();
    for (key, child) in ordered_entries(value)? {
        children.assoc(&key, read_set_node(child)?);
    }
    Ok(SetNode::Group(children))
}

fn write_set_node(node: SetNode) -> Transit {
    match node {
        SetNode::Set(set) => set.into_transit(),
        SetNode::Group(children) => {
            ordered_value(children.0.into_iter().map(|(key, child)| (key, write_set_node(child))))
        }
    }
}

fn collect_sets<'a>(node: &'a SetNode, result: &mut Vec<&'a TokenSet>) {
    match node {
        SetNode::Set(set) => result.push(set),
        SetNode::Group(children) => children.values().for_each(|child| collect_sets(child, result)),
    }
}

fn rename_sets(node: &mut SetNode, rename: &impl Fn(&str) -> String) {
    match node {
        SetNode::Set(set) => *set = set.renamed(rename(&set.name)),
        SetNode::Group(children) => children.values_mut().for_each(|child| rename_sets(child, rename)),
    }
}

impl TokensLib {
    pub fn new() -> Self {
        let mut lib =
            Self { sets: Ordered::new(), themes: Ordered::new(), active_themes: vec![theme_path("", HIDDEN_THEME_NAME)] };
        lib.ensure_hidden_theme();
        lib
    }

    /// The hidden theme holds the sets that are active without a theme of the user. Penpot expects that it exists.
    fn ensure_hidden_theme(&mut self) {
        let path = [HIDDEN_THEME_GROUP.to_owned(), HIDDEN_THEME_NAME.to_owned()];
        if get_in(&self.themes, &path).is_none() {
            let theme = Transit::tagged(
                THEME_TAG,
                Transit::map([
                    ("id", Transit::Uuid(Uuid::nil())),
                    ("name", Transit::str(HIDDEN_THEME_NAME)),
                    ("group", Transit::str(HIDDEN_THEME_GROUP)),
                    ("description", Transit::str("")),
                    ("is-source", Transit::Bool(false)),
                    ("external-id", Transit::str("")),
                    ("modified-at", Transit::now()),
                    ("sets", Transit::Set(Vec::new())),
                ]),
            );
            assoc_in(&mut self.themes, &path, ThemeNode::Theme(theme));
        }
    }

    pub fn from_transit(value: &Transit) -> Result<Self> {
        if value.entries().is_none() {
            return Err(invalid("the library is no map"));
        }
        let mut lib = Self::new();
        if let Some(sets) = value.get_some("sets") {
            match read_set_node(sets)? {
                SetNode::Group(children) => lib.sets = children,
                SetNode::Set(_) => return Err(invalid("the sets are no map")),
            }
        }
        if let Some(themes) = value.get_some("themes") {
            lib.themes = Ordered::new();
            for (group, themes) in ordered_entries(themes)? {
                let mut children = Ordered::new();
                for (name, theme) in ordered_entries(themes)? {
                    children.assoc(&name, ThemeNode::Theme(theme.clone()));
                }
                lib.themes.assoc(&group, ThemeNode::Group(children));
            }
            lib.ensure_hidden_theme();
        }
        if let Some(active) = value.get_some("active-themes") {
            lib.active_themes = strings(Some(active));
        }
        Ok(lib)
    }

    pub fn into_transit(self) -> Transit {
        let sets = write_set_node(SetNode::Group(self.sets));
        let themes = ordered_value(self.themes.0.into_iter().map(|(group, node)| {
            let children = match node {
                ThemeNode::Group(children) => children,
                ThemeNode::Theme(_) => Ordered::new(),
            };
            let themes = children.0.into_iter().filter_map(|(name, node)| match node {
                ThemeNode::Theme(theme) => Some((name, theme)),
                ThemeNode::Group(_) => None,
            });
            (group, ordered_value(themes))
        }));
        let active = Transit::Set(self.active_themes.into_iter().map(Transit::Str).collect());
        Transit::tagged(LIB_TAG, Transit::map([("sets", sets), ("themes", themes), ("active-themes", active)]))
    }

    fn themes_mut(&mut self) -> impl Iterator<Item = &mut Transit> {
        self.themes.values_mut().filter_map(Nested::children).flat_map(|group| {
            group.values_mut().filter_map(|node| match node {
                ThemeNode::Theme(theme) => Some(theme),
                ThemeNode::Group(_) => None,
            })
        })
    }

    fn sets_at(&self, path: &[String]) -> Vec<&TokenSet> {
        let mut result = Vec::new();
        match (path.is_empty(), get_in(&self.sets, &group_path(path))) {
            (true, _) => self.sets.values().for_each(|node| collect_sets(node, &mut result)),
            (false, Some(node)) => collect_sets(node, &mut result),
            (false, None) => {}
        }
        result
    }

    fn set(&self, id: Uuid) -> Option<&TokenSet> {
        self.sets_at(&[]).into_iter().find(|set| set.id == id)
    }

    fn rename_in_themes(&mut self, old: &str, new: &str) {
        for theme in self.themes_mut() {
            let sets = strings(theme.get("sets"));
            if sets.iter().any(|name| name == old) {
                let names = sets.into_iter().filter(|name| name != old).chain([new.to_owned()]);
                set_theme_sets(theme, names.collect::<Vec<_>>().into_iter());
            }
        }
    }

    /// Stores the new version of the set that is called `old_name` now.
    fn replace_set(&mut self, old_name: &str, set: TokenSet) {
        let old_path = prefixed_name(old_name);
        let (name, path) = (set.name.clone(), prefixed_name(&set.name));
        if name == old_name {
            assoc_in(&mut self.sets, &old_path, SetNode::Set(set));
        } else {
            assoc_in_before(&mut self.sets, &old_path, &path, SetNode::Set(set));
            dissoc_in(&mut self.sets, &old_path);
            self.rename_in_themes(old_name, &name);
        }
    }

    fn delete_set(&mut self, id: Uuid) {
        let deleted = self.set(id).map(|set| set.name.clone());
        if let Some(name) = &deleted {
            dissoc_in(&mut self.sets, &prefixed_name(name));
        }
        for theme in self.themes_mut() {
            let names = strings(theme.get("sets")).into_iter().filter(|name| Some(name) != deleted.as_ref());
            set_theme_sets(theme, names.collect::<Vec<_>>().into_iter());
        }
    }

    /// `set-token`: adds, merges or (without `attrs`) deletes a token.
    pub fn change_token(&mut self, set_id: Uuid, token_id: Uuid, attrs: Option<&Transit>) -> Result<()> {
        let Some(mut set) = self.set(set_id).cloned() else { return Ok(()) };
        let name = set.name.clone();
        match (attrs, set.token_index(token_id)) {
            (None, _) => set.delete_token(token_id),
            (Some(attrs), None) => set.add_token(attrs)?,
            (Some(attrs), Some(index)) => set.update_token(index, attrs)?,
        }
        self.replace_set(&name, set);
        Ok(())
    }

    /// `set-token-set`: adds, replaces or (without `attrs`) deletes a set.
    pub fn change_set(&mut self, id: Uuid, attrs: Option<&Transit>) -> Result<()> {
        let Some(attrs) = attrs else {
            self.delete_set(id);
            return Ok(());
        };
        let set = TokenSet::new(attrs)?;
        match self.set(id).map(|set| set.name.clone()) {
            Some(old_name) => self.replace_set(&old_name, set),
            None => assoc_in(&mut self.sets, &prefixed_name(&set.name), SetNode::Set(set)),
        }
        Ok(())
    }

    /// `set-token-theme`: adds, merges or (without `attrs`) deletes a theme.
    pub fn change_theme(&mut self, id: Uuid, attrs: Option<&Transit>) -> Result<()> {
        let previous = self.themes_mut().find(|theme| theme.get("id").and_then(Transit::as_uuid) == Some(id)).cloned();
        let path = |theme: &Transit| [theme_text(theme, "group"), theme_text(theme, "name")];
        match (previous, attrs) {
            (None, None) => {}
            (None, Some(attrs)) => {
                let theme = make_theme(attrs)?;
                assoc_in(&mut self.themes, &path(&theme), ThemeNode::Theme(theme));
            }
            (Some(theme), None) => {
                let path = path(&theme);
                dissoc_in(&mut self.themes, &path);
                self.active_themes.retain(|active| *active != theme_path(&path[0], &path[1]));
            }
            (Some(previous), Some(attrs)) => {
                let mut merged = previous.clone();
                for (key, value) in attrs.entries().into_iter().flatten() {
                    merged.set_key(key.clone(), value.clone());
                }
                let mut theme = make_theme(&merged)?;
                if theme.equals(&previous) {
                    return Ok(());
                }
                theme.set("modified-at", Transit::now());
                let (old, new) = (path(&previous), path(&theme));
                if old == new {
                    assoc_in(&mut self.themes, &new, ThemeNode::Theme(theme));
                } else {
                    assoc_in_before(&mut self.themes, &old, &new, ThemeNode::Theme(theme));
                    dissoc_in(&mut self.themes, &old);
                    self.active_themes.retain(|active| *active != theme_path(&old[0], &old[1]));
                }
            }
        }
        Ok(())
    }

    /// `rename-token-set-group`: gives the last group of `path` a new name.
    pub fn rename_group(&mut self, path: &[String], name: &str) {
        let from = path.join("/");
        let mut to = path.to_vec();
        to.pop();
        to.push(name.to_owned());
        let to = to.join("/");
        let sets: Vec<TokenSet> = self.sets_at(path).into_iter().cloned().collect();
        for set in sets {
            let name = set.name.strip_prefix(from.as_str()).unwrap_or(&set.name);
            let renamed = set.renamed(format!("{to}{name}"));
            self.replace_set(&set.name, renamed);
        }
    }

    /// `move-token-set`: `from`, `to` and `before` are paths that end with the name of a set; `before` is the path of
    /// a group when `before_group` is set.
    pub fn move_set(&mut self, from: &[String], to: &[String], before: Option<&[String]>, before_group: bool) {
        let from_path = set_path(from);
        let Some(SetNode::Set(previous)) = get_in(&self.sets, &from_path) else { return };
        let (old_name, set) = (previous.name.clone(), previous.renamed(to.join("/")));
        let (to_path, name) = (set_path(to), set.name.clone());
        let before = before.map(|path| if before_group { group_path(path) } else { set_path(path) });
        self.place(&from_path, &to_path, before.as_deref(), SetNode::Set(set));
        if from_path != to_path {
            self.rename_in_themes(&old_name, &name);
        }
    }

    /// `move-token-set-group`: like [`TokensLib::move_set`] for a whole group.
    pub fn move_group(&mut self, from: &[String], to: &[String], before: Option<&[String]>, before_group: bool) {
        let from_path = group_path(from);
        let Some(group) = get_in(&self.sets, &from_path).cloned() else { return };
        let (from_text, to_text, to_path) = (from.join("/"), to.join("/"), group_path(to));
        let rename = |name: &str| format!("{to_text}{}", name.strip_prefix(from_text.as_str()).unwrap_or(name));
        let old_names: Vec<String> = self.sets_at(from).iter().map(|set| set.name.clone()).collect();
        let before = before.map(|path| if before_group { group_path(path) } else { set_path(path) });
        self.place(&from_path, &to_path, before.as_deref(), group);
        if from_path == to_path {
            return;
        }
        if let Some(mut moved) = get_in(&self.sets, &to_path).cloned() {
            rename_sets(&mut moved, &rename);
            assoc_in(&mut self.sets, &to_path, moved);
        }
        for theme in self.themes_mut() {
            let names = strings(theme.get("sets")).into_iter();
            let names = names.map(|name| if old_names.contains(&name) { rename(&name) } else { name });
            let names = string_set(names);
            theme.set("sets", names);
        }
    }

    fn place(&mut self, from: &[String], to: &[String], before: Option<&[String]>, node: SetNode) {
        if from == to {
            if let Some((last, group)) = from.split_last() {
                let before = before.and_then(|path| path.last()).map(String::as_str);
                reorder_before(&mut self.sets, group, last, node, before);
            }
            return;
        }
        match before {
            Some(before) => assoc_in_before(&mut self.sets, before, to, node),
            None => assoc_in(&mut self.sets, to, node),
        }
        dissoc_in(&mut self.sets, from);
    }
}

/// `penpot/tokens-status`: which themes and sets are active.
pub fn tokens_status(theme_ids: Option<&Transit>, set_ids: Option<&Transit>) -> Transit {
    let ids = |value: Option<&Transit>| {
        let mut result: Vec<Transit> = Vec::new();
        for id in value.and_then(Transit::items).into_iter().flatten().filter_map(Transit::as_uuid) {
            if !result.contains(&Transit::Uuid(id)) {
                result.push(Transit::Uuid(id));
            }
        }
        Transit::Set(result)
    };
    Transit::tagged(
        STATUS_TAG,
        Transit::map([("active-theme-ids", ids(theme_ids)), ("active-set-ids", ids(set_ids))]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib_with(names: &[&str]) -> TokensLib {
        let mut lib = TokensLib::new();
        for (index, name) in names.iter().enumerate() {
            let id = Uuid::from_u128(index as u128 + 1);
            lib.change_set(id, Some(&Transit::map([("id", Transit::Uuid(id)), ("name", Transit::str(*name))]))).unwrap();
        }
        lib
    }

    fn names(lib: &TokensLib) -> Vec<String> {
        lib.sets_at(&[]).iter().map(|set| set.name.clone()).collect()
    }

    fn path(text: &str) -> Vec<String> {
        split_path(text)
    }

    #[test]
    fn keeps_the_order_of_sets() {
        let mut lib = lib_with(&["a", "g/b", " g / c ", "d"]);
        assert_eq!(names(&lib), ["a", "g/b", "g/c", "d"]);
        lib.move_set(&path("d"), &path("d"), Some(&path("a")), false);
        assert_eq!(names(&lib), ["d", "a", "g/b", "g/c"]);
        lib.move_set(&path("a"), &path("g/a"), Some(&path("g/c")), false);
        assert_eq!(names(&lib), ["d", "g/b", "g/a", "g/c"]);
        lib.move_group(&path("g"), &path("g"), Some(&path("d")), false);
        assert_eq!(names(&lib), ["g/b", "g/a", "g/c", "d"]);
        lib.move_group(&path("g"), &path("h/g"), None, false);
        assert_eq!(names(&lib), ["d", "h/g/b", "h/g/a", "h/g/c"]);
        lib.rename_group(&path("h/g"), "i");
        assert_eq!(names(&lib), ["d", "h/i/b", "h/i/a", "h/i/c"]);
    }

    #[test]
    fn themes_follow_renamed_and_deleted_sets() {
        let mut lib = lib_with(&["a", "b"]);
        let id = Uuid::from_u128(50);
        let attrs = Transit::map([
            ("id", Transit::Uuid(id)),
            ("name", Transit::str("Dark")),
            ("group", Transit::str("Mode")),
            ("sets", Transit::set_of(["a", "b"])),
        ]);
        lib.change_theme(id, Some(&attrs)).unwrap();
        lib.change_set(
            Uuid::from_u128(1),
            Some(&Transit::map([("id", Transit::Uuid(Uuid::from_u128(1))), ("name", Transit::str("x/a"))])),
        )
        .unwrap();
        lib.change_set(Uuid::from_u128(2), None).unwrap();
        let theme = lib.themes_mut().find(|theme| theme_text(theme, "name") == "Dark").cloned().unwrap();
        assert_eq!(strings(theme.get("sets")), ["x/a"]);
        let again = TokensLib::from_transit(&lib.clone().into_transit()).unwrap();
        assert!(again.into_transit().equals(&lib.clone().into_transit()));
        lib.change_theme(id, None).unwrap();
        assert_eq!(lib.themes.0.len(), 1);
        lib.change_set(id, None).unwrap();
        lib.change_token(id, id, Some(&Transit::map([("name", "a")]))).unwrap();
        assert_eq!(names(&lib), ["x/a"]);
    }

    #[test]
    fn tokens_keep_their_place_when_renamed() {
        let mut lib = lib_with(&["a"]);
        let set = Uuid::from_u128(1);
        for (id, name) in [(10, "one"), (11, "two"), (12, "three")] {
            let attrs = Transit::map([
                ("name", Transit::str(name)),
                ("id", Transit::Uuid(Uuid::from_u128(id))),
                ("type", Transit::kw("color")),
                ("value", Transit::str("#fff")),
            ]);
            lib.change_token(set, Uuid::from_u128(id), Some(&attrs)).unwrap();
        }
        lib.change_token(set, Uuid::from_u128(11), Some(&Transit::map([("name", "deux")]))).unwrap();
        lib.change_token(set, Uuid::from_u128(12), None).unwrap();
        let tokens: Vec<String> = lib.set(set).unwrap().tokens.0.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(tokens, ["one", "deux"]);
        let bad = Transit::map([("name", "$bad"), ("value", "1")]);
        assert!(lib.change_token(set, Uuid::from_u128(13), Some(&bad)).is_err());
    }
}
