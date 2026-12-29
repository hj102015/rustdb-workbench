//! State for the two long-running transfer flows: "导出 SQL / CSV" and "导入 CSV / Excel".
//!
//! The dialog types and the column-matching rule live here so `Workbench` only keeps one
//! field for both flows. The orchestration that talks to the JDBC bridge stays in `app.rs`:
//! it needs `send`/`status`/`pending`, and moving it would mean passing the whole workbench
//! back in, which is worse than the current split.

use crate::bridge::protocol::ColumnInfo;
use crate::import::ImportSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Sql,
    Csv,
}

/// State of the "导出 SQL / CSV" dialog for a schema/catalog or a single table.
#[derive(Debug, Clone)]
pub struct ExportSqlDialog {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    /// Object-tree node whose `objects` response fills `tables` when it was not loaded yet.
    pub parent_id: String,
    /// (table name, object type) pairs.
    pub tables: Vec<(String, String)>,
    pub selected: std::collections::BTreeSet<String>,
    pub include_schema: bool,
    pub include_data: bool,
    pub format: ExportFormat,
    pub gzip: bool,
    pub insert_batch: usize,
    /// True while the table list is still being fetched from JDBC metadata.
    pub loading: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStage {
    Configure,
    Running,
    Done,
}

/// State of the CSV / Excel → table import wizard.
pub struct ImportDialog {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub target_columns: Vec<ColumnInfo>,
    pub source: Option<ImportSource>,
    pub has_header: bool,
    pub sheet: String,
    pub empty_as_null: bool,
    /// Source column index -> target column index; `usize::MAX` means ignore.
    pub mapping: Vec<usize>,
    /// True once the user picked a mapping by hand, so a late `columns` response must not
    /// overwrite it with the automatic guess.
    pub mapping_touched: bool,
    pub batch_size: usize,
    pub stop_on_error: bool,
    pub stage: ImportStage,
    pub sent_rows: usize,
    pub inserted: usize,
    pub failed: usize,
    pub errors: Vec<String>,
    pub cancel_requested: bool,
    pub message: String,
}

/// Both dialogs plus their one-shot "request in flight" flags.
#[derive(Default)]
pub struct TransferState {
    pub export: Option<ExportSqlDialog>,
    pub export_pending: bool,
    pub import: Option<ImportDialog>,
    pub import_open_pending: bool,
}

/// Prefills the mapping: match by column name first, then fill the remaining targets in order.
pub fn auto_map_import(dialog: &mut ImportDialog) {
    let Some(source) = dialog.source.as_ref() else {
        return;
    };
    let mut mapping = vec![usize::MAX; source.headers.len()];
    let mut used = vec![false; dialog.target_columns.len()];
    for (i, name) in source.headers.iter().enumerate() {
        let key = name.trim().to_ascii_lowercase();
        if let Some(dst) = dialog
            .target_columns
            .iter()
            .position(|c| c.name.to_ascii_lowercase() == key)
        {
            mapping[i] = dst;
            used[dst] = true;
        }
    }
    let mut next = 0;
    for (i, slot) in mapping.iter_mut().enumerate() {
        if *slot != usize::MAX {
            continue;
        }
        while next < used.len() && used[next] {
            next += 1;
        }
        if next < used.len() {
            *slot = next;
            used[next] = true;
        } else if i < dialog.target_columns.len() && !used[i] {
            *slot = i;
            used[i] = true;
        }
    }
    dialog.mapping = mapping;
}
