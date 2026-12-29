//! Replaces orphaned instances with the components of a shared library.
use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    args::{RelinkInstances, RelinkMode, RelinkPair},
    plain_name,
};
use crate::{
    error::{Result, StudioError},
    fig_importer::relinker::{self, Candidate},
    mcp::{bridge::CanvasStatus, server::StudioMcp},
};

/// Pairs per canvas call: Penpot replaces about ten instances per second and a call may take one minute.
const CHUNK: usize = 50;
/// Items in one answer; a page of a design system can have thousands of orphans.
const MAX_ITEMS: usize = 200;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Library {
    pub id: Uuid,
    pub name: String,
    /// Connected to the file that is open. Only then its components are known.
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Status {
    Suggested,
    NoMatch,
    BelowMinScore,
    LibraryNotConnected,
    NotAnOrphan,
    Relinked,
    ComponentNotFound,
    NodeNotFound,
    Failed,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelinkItem {
    pub node_id: Uuid,
    pub node_name: String,
    pub component_id: Option<Uuid>,
    pub component_name: Option<String>,
    /// 0 to 1. 1 is the exact component id from a .fig import, or a pair from the arguments.
    pub score: Option<f32>,
    /// component-key, exact-name, ambiguous-name, similar-name, chosen, import-record or no-match.
    pub reason: String,
    pub status: Status,
    /// Penpot replaces a relinked node, so it has a new id. node_id does not exist any more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_node_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RelinkReport {
    pub mode: RelinkMode,
    pub library: Option<Library>,
    /// Libraries to choose from, when library_id is missing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub libraries: Vec<Library>,
    pub orphan_count: usize,
    pub relinked_count: usize,
    /// Best matches first.
    pub items: Vec<RelinkItem>,
    /// Items that were left out of this answer.
    pub omitted: usize,
    pub next_step: String,
}

#[derive(Deserialize)]
struct Libraries {
    libraries: Vec<Library>,
}
#[derive(Deserialize)]
struct Scan {
    orphans: Vec<FoundOrphan>,
}
#[derive(Debug, Clone, Deserialize)]
struct FoundOrphan {
    id: Uuid,
    name: String,
}
#[derive(Deserialize)]
struct Components {
    components: Vec<Candidate>,
}
#[derive(Deserialize)]
struct Outcomes {
    results: Vec<Outcome>,
}
#[derive(Deserialize)]
struct Outcome {
    node_id: Uuid,
    status: String,
    #[serde(default)]
    new_node_id: Option<Uuid>,
    #[serde(default)]
    detail: Option<String>,
}

/// The design file that is scanned, shown to the user and then changed. The canvas bridge picks the window
/// again for every call, and a click or the dialog itself can bring another file to the front in between.
struct Target {
    workspace: Uuid,
    /// `None`: no file is open, and the first call reports what the user has to do.
    file: Option<CanvasStatus>,
}

impl Target {
    /// Fails when the next call would reach another file.
    fn check(&self, now: Option<&CanvasStatus>) -> Result<()> {
        let id = |status: &CanvasStatus| status.file_id.clone();
        match now {
            Some(now) if self.file.as_ref().map(id) != Some(id(now)) => Err(StudioError::Canvas(format!(
                "FILE_CHANGED: \"{}\" is in front now, not \"{}\", and was not changed",
                plain_name(&now.file_name),
                self.file_name()
            ))),
            _ => Ok(()),
        }
    }

    fn file_name(&self) -> String {
        self.file.as_ref().map(|f| plain_name(&f.file_name)).unwrap_or_default()
    }
}

/// One item per orphan. `components` is `None` while the library is not connected.
fn plan(
    orphans: &[FoundOrphan],
    records: &HashMap<Uuid, Uuid>,
    components: Option<&[Candidate]>,
    pairs: &[RelinkPair],
) -> Vec<RelinkItem> {
    let chosen: HashMap<Uuid, Uuid> = pairs.iter().map(|p| (p.node_id, p.component_id)).collect();
    let name_of = |id: Uuid| components.unwrap_or_default().iter().find(|c| c.id == id).map(|c| c.name.clone());

    let mut items: Vec<RelinkItem> = orphans
        .iter()
        .map(|orphan| {
            let recorded = records.get(&orphan.id).copied();
            let item = |component: Option<Uuid>, name, score, reason: &str, status| RelinkItem {
                node_id: orphan.id,
                node_name: orphan.name.clone(),
                component_id: component,
                component_name: name,
                score,
                reason: reason.to_owned(),
                status,
                new_node_id: None,
                detail: None,
            };
            if let Some(&component) = chosen.get(&orphan.id) {
                let name = name_of(component);
                let status = match components {
                    None => Status::LibraryNotConnected,
                    Some(_) if name.is_none() => Status::ComponentNotFound,
                    Some(_) => Status::Suggested,
                };
                return item(Some(component), name, Some(1.0), "chosen", status);
            }
            let Some(components) = components else {
                let reason = if recorded.is_some() { "import-record" } else { "no-match" };
                return item(recorded, None, None, reason, Status::LibraryNotConnected);
            };
            match relinker::best_match(&orphan.name, recorded, components) {
                Some(m) => item(Some(m.component_id), Some(m.component_name), Some(m.score), m.reason, Status::Suggested),
                None => item(None, None, None, "no-match", Status::NoMatch),
            }
        })
        .collect();
    items.extend(pairs.iter().filter(|p| !orphans.iter().any(|o| o.id == p.node_id)).map(|p| RelinkItem {
        node_id: p.node_id,
        node_name: String::new(),
        component_id: Some(p.component_id),
        component_name: name_of(p.component_id),
        score: None,
        reason: "chosen".into(),
        status: Status::NotAnOrphan,
        new_node_id: None,
        detail: Some("only orphaned instances of the page that is open can be relinked".into()),
    }));
    items.sort_by(|a, b| b.score.unwrap_or(-1.0).total_cmp(&a.score.unwrap_or(-1.0)));
    items
}

/// Keeps `Suggested` only on the items that `apply` may replace.
fn select(items: &mut [RelinkItem], min_score: Option<f32>) {
    for item in items.iter_mut().filter(|i| i.status == Status::Suggested && i.reason != "chosen") {
        if min_score.is_none_or(|limit| item.score.unwrap_or_default() < limit) {
            item.status = Status::BelowMinScore;
        }
    }
}

fn next_step(mode: RelinkMode, library: &Library, items: &[RelinkItem]) -> String {
    let count = |status| items.iter().filter(|i| i.status == status).count();
    if items.is_empty() {
        return "The page that is open has no orphaned instances. Other pages are scanned when the user opens them.".into();
    }
    match mode {
        RelinkMode::Suggest if !library.connected => format!(
            "The library is not connected to this file, so names cannot be compared yet. {} instances have an exact component id from a \
             .fig import. Ask the user to connect the library in Penpot (Assets > Libraries) and run suggest again, or run apply with \
             min_score 0.95 to connect it and replace exact matches only.",
            items.iter().filter(|i| i.component_id.is_some()).count()
        ),
        RelinkMode::Suggest => "Show the matches to the user. Scores of 0.95 and more are exact and safe to apply with min_score 0.95. For the \
             others let the user decide and pass the confirmed ones as pairs."
            .into(),
        RelinkMode::Apply => format!(
            "{} replaced, {} not. Check the result with export_node_screenshot, then run suggest again for what is left.",
            count(Status::Relinked),
            items.len() - count(Status::Relinked)
        ),
    }
}

impl StudioMcp {
    pub(super) async fn relink(&self, workspace: Option<Uuid>, args: RelinkInstances) -> Result<RelinkReport> {
        let apply = args.mode == RelinkMode::Apply;
        if apply && args.pairs.is_empty() && args.min_score.is_none() {
            return Err(StudioError::InvalidInput("apply needs pairs or min_score, so that it is clear what may be replaced".into()));
        }
        // Resolved once: the user may activate another workspace while the dialog is open.
        let workspace = self.workspace(workspace)?;
        let target = &Target { workspace: workspace.id, file: self.ctx.bridge.status(workspace.id) };

        let Libraries { libraries } = self.canvas_in(target, "list_libraries", json!({})).await?;
        let Scan { orphans } = self.canvas_in(target, "scan_orphans", json!({})).await?;
        let Some(library_id) = args.library_id else {
            if apply {
                return Err(StudioError::InvalidInput("apply needs library_id; suggest without library_id lists the libraries".into()));
            }
            return Ok(RelinkReport {
                mode: args.mode,
                library: None,
                next_step: if libraries.is_empty() {
                    "This team has no shared library. Ask the user to import the library file into Penpot and to publish it as a shared library.".into()
                } else {
                    "Choose the library that has the missing components and call this tool again with its id as library_id.".into()
                },
                libraries,
                orphan_count: orphans.len(),
                relinked_count: 0,
                items: Vec::new(),
                omitted: 0,
            });
        };
        let mut library = libraries.into_iter().find(|l| l.id == library_id).ok_or_else(|| {
            StudioError::Canvas(format!("LIBRARY_NOT_FOUND: {library_id} is not a shared library that this file can use"))
        })?;

        let records = self.ctx.host.import_records();
        // Reading the components of a library that is already connected changes nothing.
        let mut components = if library.connected { Some(self.components(target, library_id).await?) } else { None };
        let mut items = plan(&orphans, &records, components.as_deref(), &args.pairs);

        if apply {
            select(&mut items, args.min_score);
            let possible = items.iter().filter(|i| matches!(i.status, Status::Suggested | Status::LibraryNotConnected)).count();
            if possible > 0 {
                let amount = if library.connected { possible.to_string() } else { format!("up to {possible}") };
                self.approve(format!(
                    "An MCP client wants to replace {amount} orphaned instances on the open page of the file \"{}\" (workspace \"{}\") with \
                     components of the library \"{}\". The library gets connected to that file.",
                    target.file_name(),
                    plain_name(&workspace.name),
                    plain_name(&library.name)
                ))
                .await?;
                if components.is_none() {
                    let connected = self.components(target, library_id).await?;
                    library.connected = true;
                    items = plan(&orphans, &records, Some(&connected), &args.pairs);
                    select(&mut items, args.min_score);
                    components = Some(connected);
                }
                tracing::debug!(components = components.map_or(0, |c| c.len()), "relinking");
                self.replace(target, library_id, &mut items).await?;
            }
        }

        let next_step = next_step(args.mode, &library, &items);
        let relinked_count = items.iter().filter(|i| i.status == Status::Relinked).count();
        let omitted = items.len().saturating_sub(MAX_ITEMS);
        items.truncate(MAX_ITEMS);
        Ok(RelinkReport { mode: args.mode, library: Some(library), libraries: Vec::new(), orphan_count: orphans.len(), relinked_count, items, omitted, next_step })
    }

    async fn canvas_in<T: DeserializeOwned>(&self, target: &Target, op: &str, mut args: Value) -> Result<T> {
        target.check(self.ctx.bridge.status(target.workspace).as_ref())?;
        // For the page, which knows a change of the file before the bridge does.
        args["file_id"] = json!(target.file.as_ref().map(|f| &f.file_id));
        self.canvas_as(Some(target.workspace), op, args).await
    }

    /// Connects the library when it is not connected yet.
    async fn components(&self, target: &Target, library_id: Uuid) -> Result<Vec<Candidate>> {
        let answer: Components = self.canvas_in(target, "connect_library", json!({ "library_id": library_id })).await?;
        Ok(answer.components)
    }

    async fn replace(&self, target: &Target, library_id: Uuid, items: &mut [RelinkItem]) -> Result<()> {
        let mut selected: Vec<&mut RelinkItem> = items.iter_mut().filter(|i| i.status == Status::Suggested).collect();
        let mut failure: Option<String> = None;
        for (index, chunk) in selected.chunks_mut(CHUNK).enumerate() {
            if let Some(reason) = &failure {
                chunk.iter_mut().for_each(|item| fail(item, format!("not tried, because an earlier step failed: {reason}")));
                continue;
            }
            let pairs: Vec<Value> = chunk.iter().map(|i| json!({ "node_id": i.node_id, "component_id": i.component_id })).collect();
            match self.canvas_in::<Outcomes>(target, "relink", json!({ "library_id": library_id, "pairs": pairs })).await {
                Ok(outcomes) => {
                    let outcomes: HashMap<Uuid, Outcome> = outcomes.results.into_iter().map(|r| (r.node_id, r)).collect();
                    for item in chunk {
                        match outcomes.get(&item.node_id) {
                            Some(outcome) => {
                                item.status = match outcome.status.as_str() {
                                    "relinked" => Status::Relinked,
                                    "component_not_found" => Status::ComponentNotFound,
                                    "node_not_found" => Status::NodeNotFound,
                                    _ => Status::Failed,
                                };
                                item.new_node_id = outcome.new_node_id;
                                item.detail.clone_from(&outcome.detail);
                            }
                            None => fail(item, "the canvas did not report a result".into()),
                        }
                    }
                }
                // Nothing was changed yet, or it is unknown: the error itself says what to do.
                Err(error) if index == 0 => return Err(error),
                Err(error) => {
                    chunk.iter_mut().for_each(|item| fail(item, error.to_string()));
                    failure = Some(error.to_string());
                }
            }
        }
        Ok(())
    }
}

fn fail(item: &mut RelinkItem, detail: String) {
    item.status = Status::Failed;
    item.detail = Some(detail);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }
    fn orphan(n: u128, name: &str) -> FoundOrphan {
        FoundOrphan { id: id(n), name: name.into() }
    }
    fn component(n: u128, name: &str) -> Candidate {
        Candidate { id: id(n), name: name.into(), path: String::new() }
    }

    #[test]
    fn explicit_pairs_win_and_only_orphans_are_touched() {
        let orphans = [orphan(1, "Button"), orphan(2, "Card"), orphan(3, "Zebra")];
        let library = [component(11, "Button"), component(12, "Card"), component(13, "Chip")];
        let pairs = [
            RelinkPair { node_id: id(1), component_id: id(13) },
            RelinkPair { node_id: id(2), component_id: id(99) },
            RelinkPair { node_id: id(77), component_id: id(11) },
        ];
        let items = plan(&orphans, &HashMap::new(), Some(&library), &pairs);
        let of = |n| items.iter().find(|i| i.node_id == id(n)).unwrap();
        assert_eq!((of(1).component_id, of(1).status), (Some(id(13)), Status::Suggested));
        assert_eq!(of(2).status, Status::ComponentNotFound);
        assert_eq!(of(3).status, Status::NoMatch);
        assert_eq!(of(77).status, Status::NotAnOrphan);
    }

    #[test]
    fn min_score_limits_automatic_matches_but_not_chosen_ones() {
        let orphans = [orphan(1, "Button"), orphan(2, "Card"), orphan(3, "Renamed")];
        let library = [component(11, "Button"), component(12, "Card"), component(13, "Chip")];
        let records = HashMap::from([(id(3), id(13))]);
        let pairs = [RelinkPair { node_id: id(2), component_id: id(12) }];
        let mut items = plan(&orphans, &records, Some(&library), &pairs);
        select(&mut items, Some(0.95));
        let of = |n| items.iter().find(|i| i.node_id == id(n)).unwrap().status;
        assert_eq!((of(1), of(2), of(3)), (Status::BelowMinScore, Status::Suggested, Status::Suggested));
        select(&mut items, None);
        let left: Vec<_> = items.iter().filter(|i| i.status == Status::Suggested).map(|i| i.node_id).collect();
        assert_eq!(left, [id(2)], "without min_score only the pairs count");
    }

    #[test]
    fn an_unconnected_library_gives_only_import_records() {
        let records = HashMap::from([(id(1), id(11))]);
        let items = plan(&[orphan(1, "Button"), orphan(2, "Card")], &records, None, &[]);
        assert!(items.iter().all(|i| i.status == Status::LibraryNotConnected && i.score.is_none()));
        assert_eq!(items.iter().filter(|i| i.component_id == Some(id(11))).count(), 1);
    }
}
