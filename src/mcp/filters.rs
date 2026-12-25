//! The accounts' filters for assistants (`nimbra_core::filters`): list them, make one, or
//! delete one. Kept in each account's store on this computer; they act on new mail as it
//! arrives while Nimbra is open.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::{Json, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::access::Level;
use super::tools::{Tools, blocking, date, within_limit};
use nimbra_core::filters::{self, Filter};
use nimbra_core::store::Store;

#[derive(Deserialize, JsonSchema)]
pub struct FiltersIn {
    /// The account's email address.
    pub account: String,
}

#[derive(Serialize, JsonSchema)]
pub struct FiltersOut {
    /// In order: when two would move a message to different folders, the first does.
    pub filters: Vec<FilterOut>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct FilterOut {
    pub id: String,
    /// The search new mail must match (search_threads' words).
    pub query: String,
    /// Skip the inbox (archive).
    #[serde(default)]
    pub archive: bool,
    #[serde(default)]
    pub mark_read: bool,
    #[serde(default)]
    pub star: bool,
    /// A label id (list_mailboxes) to add, where a message can have several.
    #[serde(default)]
    pub label_id: Option<String>,
    /// A folder id (list_mailboxes) to move to, where a message is in one folder.
    #[serde(default)]
    pub move_to_id: Option<String>,
    #[serde(default)]
    pub trash: bool,
    #[serde(default)]
    pub made: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct CreateFilterIn {
    /// The account's email address.
    pub account: String,
    /// The search new mail must match, in search_threads' words ("from:shop.example").
    pub query: String,
    #[serde(default)]
    pub archive: bool,
    #[serde(default)]
    pub mark_read: bool,
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub label_id: Option<String>,
    #[serde(default)]
    pub move_to_id: Option<String>,
    #[serde(default)]
    pub trash: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct DeleteFilterIn {
    /// The account's email address.
    pub account: String,
    /// The filter's id, from list_filters.
    pub id: String,
}

#[derive(Serialize, JsonSchema)]
pub struct DeletedOut {
    pub deleted: bool,
}

fn out(filter: Filter) -> FilterOut {
    FilterOut {
        id: filter.id,
        query: filter.query,
        archive: filter.archive,
        mark_read: filter.read,
        star: filter.star,
        label_id: filter.label,
        move_to_id: filter.move_to,
        trash: filter.trash,
        made: date(filter.made_ms),
    }
}

#[tool_router(router = filters_router, vis = "pub(super)")]
impl Tools {
    #[tool(
        description = "Lists an account's filters: each a search that new mail must match and what Nimbra then does to it (archive, mark read, star, add a label, move to a folder, or trash). Kept on this computer.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_filters(
        &self,
        Parameters(input): Parameters<FiltersIn>,
    ) -> Result<Json<FiltersOut>, String> {
        let result = async {
            let linked = self.account(&input.account, Level::Read).await?;
            let id = linked.id.clone();
            let list = blocking(move || Ok(filters::list(&Store::open_quietly(&id)?))).await?;
            Ok(Json(FiltersOut {
                filters: list.into_iter().map(out).collect(),
            }))
        }
        .await;
        self.logged("list_filters", &input.account, String::new(), result)
    }

    #[tool(
        description = "Makes a filter, as the user would in Nimbra › Settings › Filters: new mail arriving in the inbox after now that matches the search gets what it says done to it while Nimbra is open (mail already there is left as it is). label_id adds a label (Gmail, JMAP); move_to_id moves to one folder (IMAP); both are ids list_mailboxes gives. Needs the account's triage level.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_filter(
        &self,
        Parameters(input): Parameters<CreateFilterIn>,
    ) -> Result<Json<FilterOut>, String> {
        let detail = input.query.clone();
        let result = async {
            let linked = self.account(&input.account, Level::Triage).await?;
            within_limit(&linked.email, "change", 30)?;
            let (id, client) = (linked.id.clone(), linked.client.clone());
            let filter = Filter {
                query: input.query,
                archive: input.archive,
                read: input.mark_read,
                star: input.star,
                label: input.label_id,
                move_to: input.move_to_id,
                trash: input.trash,
                ..Filter::default()
            };
            let saved = blocking(move || {
                // Only a label the account has now: an old or made-up id is refused.
                let labels = client.labels()?;
                for place in filter.places() {
                    if !labels.iter().any(|l| l.id == place) {
                        anyhow::bail!("no label or folder {place} (list_mailboxes names them)");
                    }
                }
                filters::save(&Store::open_quietly(&id)?, filter)
            })
            .await?;
            Ok(Json(out(saved)))
        }
        .await;
        self.logged("create_filter", &input.account, detail, result)
    }

    #[tool(
        description = "Deletes one of an account's filters (id from list_filters). Mail it already sorted stays where it is. Needs the account's triage level.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn delete_filter(
        &self,
        Parameters(input): Parameters<DeleteFilterIn>,
    ) -> Result<Json<DeletedOut>, String> {
        let detail = input.id.clone();
        let result = async {
            let linked = self.account(&input.account, Level::Triage).await?;
            let (account, id) = (linked.id.clone(), input.id.clone());
            let deleted = blocking(move || {
                let store = Store::open_quietly(&account)?;
                let had = filters::list(&store).iter().any(|f| f.id == id);
                filters::delete(&store, &id)?;
                Ok(had)
            })
            .await?;
            Ok(Json(DeletedOut { deleted }))
        }
        .await;
        self.logged("delete_filter", &input.account, detail, result)
    }
}
