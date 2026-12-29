#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub cmd: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default, rename = "sqlState")]
    pub sql_state: Option<String>,
    #[serde(default, rename = "vendorCode")]
    pub vendor_code: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DriverInfo {
    /// Database type / driver group this driver was loaded for.
    #[serde(default, alias = "dbType")]
    pub group: String,
    #[serde(default)]
    pub jar: String,
    #[serde(default)]
    pub class_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub jdbc_major: i32,
    #[serde(default)]
    pub jdbc_minor: i32,
    #[serde(default)]
    pub jdbc_compliant: bool,
    #[serde(default)]
    pub url_template: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BridgeInfo {
    #[serde(default)]
    pub bridge_version: String,
    #[serde(default)]
    pub java_version: String,
    #[serde(default)]
    pub java_vendor: String,
    #[serde(default)]
    pub java_home: String,
    #[serde(default)]
    pub os_name: String,
    #[serde(default)]
    pub os_arch: String,
    #[serde(default)]
    pub drivers: Vec<DriverInfo>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectInfo {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub catalog: Option<String>,
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub auto_commit: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub driver_name: String,
    #[serde(default)]
    pub driver_version: String,
    #[serde(default)]
    pub db_product: String,
    #[serde(default)]
    pub db_version: String,
    #[serde(default)]
    pub identifier_quote: Option<String>,
    #[serde(default)]
    pub supports_transactions: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMeta {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub type_name: String,
    #[serde(default)]
    pub jdbc_type: i32,
    #[serde(default)]
    pub nullable: bool,
    #[serde(default)]
    pub precision: i32,
    #[serde(default)]
    pub scale: i32,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResultSetBlock {
    #[serde(default)]
    pub sql: String,
    #[serde(default)]
    pub columns: Vec<ColumnMeta>,
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    #[serde(default)]
    pub row_count: usize,
    #[serde(default)]
    pub update_count: i64,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    #[serde(default)]
    pub statements: Vec<ResultSetBlock>,
    #[serde(default)]
    pub elapsed_ms: i64,
    #[serde(default)]
    pub update_count: i64,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DbObject {
    #[serde(default, rename = "type")]
    pub object_type: String,
    #[serde(default)]
    pub catalog: Option<String>,
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub remark: String,
}

/// One row of the object browser: table/view with best-effort metadata estimates.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableStat {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub object_type: String,
    /// Estimated row count from database metadata; `None` when unavailable.
    #[serde(default)]
    pub rows: Option<i64>,
    /// Estimated size in bytes from database metadata; `None` when unavailable.
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default)]
    pub remark: String,
}

impl TableStat {
    pub fn is_view(&self) -> bool {
        self.object_type.to_ascii_uppercase().contains("VIEW")
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ErColumn {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub type_name: String,
    #[serde(default)]
    pub primary_key: bool,
    #[serde(default)]
    pub nullable: bool,
    #[serde(default)]
    pub remark: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ErTable {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub columns: Vec<ErColumn>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ErRelation {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub from_table: String,
    #[serde(default)]
    pub from_column: String,
    #[serde(default)]
    pub to_table: String,
    #[serde(default)]
    pub to_column: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ErModel {
    #[serde(default)]
    pub tables: Vec<ErTable>,
    #[serde(default)]
    pub relations: Vec<ErRelation>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    #[serde(default)]
    pub ordinal: i32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub type_name: String,
    #[serde(default)]
    pub jdbc_type: i32,
    #[serde(default)]
    pub size: i32,
    #[serde(default)]
    pub decimal_digits: i32,
    #[serde(default)]
    pub nullable: bool,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub auto_increment: bool,
    #[serde(default)]
    pub primary_key: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub column: String,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub ordinal: i32,
    #[serde(default)]
    pub r#type: i16,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub fk_column: String,
    #[serde(default)]
    pub pk_catalog: Option<String>,
    #[serde(default)]
    pub pk_schema: Option<String>,
    #[serde(default)]
    pub pk_table: String,
    #[serde(default)]
    pub pk_column: String,
}

impl QueryResult {
    pub fn first_grid(&self) -> Option<&ResultSetBlock> {
        self.statements.iter().find(|s| !s.columns.is_empty())
    }
}

pub fn parse_query(data: &Value) -> QueryResult {
    serde_json::from_value(data.clone()).unwrap_or_default()
}

pub fn parse_list<T: for<'de> Deserialize<'de>>(data: &Value) -> Vec<T> {
    serde_json::from_value(data.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_camel_case_bridge_payloads() {
        let objects = parse_list::<DbObject>(&json!([
            {"type": "SYSTEM VIEW", "catalog": "information_schema", "name": "TABLES", "remark": ""}
        ]));
        assert_eq!(objects[0].object_type, "SYSTEM VIEW");
        assert_eq!(objects[0].name, "TABLES");

        let info: ConnectInfo = serde_json::from_value(json!({
            "dbProduct": "MySQL", "dbVersion": "8.0", "identifierQuote": "`"
        }))
        .unwrap();
        assert_eq!(info.db_product, "MySQL");
        assert_eq!(info.identifier_quote.as_deref(), Some("`"));

        let result = parse_query(&json!({
            "statements": [{"columns": [{"name": "id", "typeName": "BIGINT"}],
                            "rows": [["1"]], "rowCount": 1}],
            "elapsedMs": 12, "updateCount": 0, "truncated": false
        }));
        assert_eq!(result.elapsed_ms, 12);
        assert_eq!(result.statements[0].columns[0].type_name, "BIGINT");
        assert_eq!(result.statements[0].row_count, 1);
    }
}
