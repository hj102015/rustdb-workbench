//! 数据网格的视图布局、本地筛选、选区提取与批量编辑辅助逻辑。
//!
//! 这些逻辑不依赖 UI，便于单元测试；渲染层只负责把结果展示出来。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bridge::protocol::ResultSetBlock;
use crate::dialect::Dialect;

/// 每张表的列视图布局（按 `连接ID/库.表` 持久化）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GridLayout {
    /// 展示顺序，元素为 `block.columns` 的下标；为空时按原始顺序。
    pub order: Vec<usize>,
    /// 隐藏的列下标。
    pub hidden: BTreeSet<usize>,
    /// 固定在左侧展示的列数（按展示顺序置前并高亮表头）。
    pub frozen: usize,
    /// 隐藏当前页中全为 NULL 或空字符串的列。
    pub hide_empty_columns: bool,
    /// 转置视图（列为字段，行为数据行）。
    pub transposed: bool,
    /// 自动刷新间隔（秒）；0 表示关闭。
    pub auto_refresh_secs: u64,
    /// 列宽（含最左侧行号列，单位 px）；为空时使用默认宽度。
    pub column_widths: Vec<f32>,
}

impl GridLayout {
    /// 规范化顺序，保证是 `0..len` 的一个排列（兼容配置变更或列数变化）。
    fn normalized_order(&self, len: usize) -> Vec<usize> {
        let mut order: Vec<usize> = self.order.iter().copied().filter(|&i| i < len).collect();
        let mut seen = BTreeSet::new();
        order.retain(|i| seen.insert(*i));
        for i in 0..len {
            if seen.insert(i) {
                order.push(i);
            }
        }
        order
    }

    /// 固定列置前，再按用户顺序排列。
    pub fn display_order(&self, len: usize) -> Vec<usize> {
        let mut order = self.normalized_order(len);
        let frozen = self.frozen.min(order.len());
        if frozen > 0 {
            let pinned: Vec<usize> = order.drain(..frozen).collect();
            order.splice(0..0, pinned);
        }
        order
    }

    /// 最终可见列（排除隐藏列和全空列）。
    pub fn visible_columns(&self, block: &ResultSetBlock) -> Vec<usize> {
        let len = block.columns.len();
        let mut order = self.display_order(len);
        let mut hidden = self.hidden.clone();
        if self.hide_empty_columns && !block.rows.is_empty() {
            for col in 0..len {
                let all_empty = block.rows.iter().all(|row| {
                    row.get(col)
                        .and_then(|v| v.as_deref())
                        .is_none_or(|s| s.is_empty())
                });
                if all_empty {
                    hidden.insert(col);
                }
            }
            // 避免把整张表全部隐藏导致无法操作。
            if hidden.len() >= len {
                hidden.clear();
            }
        }
        order.retain(|i| !hidden.contains(i));
        if order.is_empty() {
            order = (0..len).collect();
        }
        order
    }

    pub fn move_column(&mut self, len: usize, col: usize, left: bool) {
        let mut order = self.display_order(len);
        if let Some(pos) = order.iter().position(|&c| c == col) {
            let target = if left {
                pos.saturating_sub(1)
            } else {
                (pos + 1).min(order.len() - 1)
            };
            order.swap(pos, target);
            self.order = order;
            self.frozen = 0;
        }
    }

    pub fn pin_column(&mut self, len: usize, col: usize) {
        let mut order = self.display_order(len);
        if let Some(pos) = order.iter().position(|&c| c == col) {
            let item = order.remove(pos);
            order.insert(0, item);
            let len = order.len();
            self.order = order;
            self.frozen = (self.frozen + 1).min(len);
        }
    }

    pub fn auto_fit_widths(&self, block: &ResultSetBlock, cols: &[usize]) -> Vec<f32> {
        let mut widths = vec![160.0; block.columns.len() + 1];
        widths[0] = 52.0;
        for &col in cols {
            let header = block
                .columns
                .get(col)
                .map(|c| {
                    if c.label.is_empty() {
                        c.name.as_str()
                    } else {
                        c.label.as_str()
                    }
                })
                .unwrap_or("");
            let mut max_chars = header.chars().count();
            for row in &block.rows {
                if let Some(Some(v)) = row.get(col) {
                    max_chars = max_chars.max(v.chars().take(80).count());
                }
            }
            // 中文按约 2 个字符宽度估算，并限制在合理区间。
            let visual: usize = header
                .chars()
                .map(|c| if c.is_ascii() { 1 } else { 2 })
                .sum();
            let body: usize = block
                .rows
                .iter()
                .filter_map(|r| r.get(col).and_then(|v| v.as_deref()))
                .take(200)
                .map(|s| {
                    s.chars()
                        .take(80)
                        .map(|c| if c.is_ascii() { 1 } else { 2 })
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0);
            let _ = max_chars;
            widths[col + 1] = (visual.max(body) as f32 * 8.0 + 24.0).clamp(72.0, 480.0);
        }
        widths
    }
}

/// 本地筛选条件（不重新查询数据库，只过滤当前已加载页）。
#[derive(Debug, Clone, Default)]
pub struct LocalFilters {
    /// 全文搜索：匹配任意单元格。
    pub search: String,
    /// 列级筛选：`值` 包含、`=值` 精确、`!值` 不包含、`>值` / `<值` 数值比较。
    pub columns: BTreeMap<usize, String>,
}

fn match_cell(value: Option<&str>, needle: &str) -> bool {
    let Some(raw) = value else {
        return needle.eq_ignore_ascii_case("NULL");
    };
    if needle.eq_ignore_ascii_case("NULL") {
        return raw.is_empty();
    }
    if let Some(rest) = needle.strip_prefix('=') {
        raw.eq_ignore_ascii_case(rest)
    } else if let Some(rest) = needle.strip_prefix('!') {
        !raw.to_ascii_lowercase()
            .contains(&rest.to_ascii_lowercase())
    } else if let Some(rest) = needle.strip_prefix('>') {
        match (raw.parse::<f64>(), rest.trim().parse::<f64>()) {
            (Ok(a), Ok(b)) => a > b,
            _ => raw
                .to_ascii_lowercase()
                .contains(&rest.trim().to_ascii_lowercase()),
        }
    } else if let Some(rest) = needle.strip_prefix('<') {
        match (raw.parse::<f64>(), rest.trim().parse::<f64>()) {
            (Ok(a), Ok(b)) => a < b,
            _ => raw
                .to_ascii_lowercase()
                .contains(&rest.trim().to_ascii_lowercase()),
        }
    } else {
        raw.to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase())
    }
}

/// 返回当前页中满足本地筛选的行下标。
pub fn filter_rows(block: &ResultSetBlock, filters: &LocalFilters) -> Vec<usize> {
    let search = filters.search.trim();
    (0..block.rows.len())
        .filter(|&r| {
            let row = &block.rows[r];
            if !search.is_empty() {
                let hit = row.iter().any(|v| match_cell(v.as_deref(), search));
                if !hit {
                    return false;
                }
            }
            filters.columns.iter().all(|(&col, needle)| {
                let needle = needle.trim();
                if needle.is_empty() {
                    return true;
                }
                match_cell(row.get(col).and_then(|v| v.as_deref()), needle)
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyFormat {
    Tsv,
    Csv,
    Json,
    Markdown,
    Insert,
    Update,
}

impl CopyFormat {
    pub const ALL: [CopyFormat; 6] = [
        CopyFormat::Tsv,
        CopyFormat::Csv,
        CopyFormat::Json,
        CopyFormat::Markdown,
        CopyFormat::Insert,
        CopyFormat::Update,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CopyFormat::Tsv => "TSV",
            CopyFormat::Csv => "CSV",
            CopyFormat::Json => "JSON",
            CopyFormat::Markdown => "Markdown",
            CopyFormat::Insert => "INSERT",
            CopyFormat::Update => "UPDATE",
        }
    }
}

/// 生成选区（为空时取整页可见行）的复制文本。
pub fn format_selection(
    block: &ResultSetBlock,
    visible_rows: &[usize],
    selected: &BTreeSet<usize>,
    visible_cols: &[usize],
    format: CopyFormat,
    table: &str,
) -> String {
    let headers: Vec<String> = visible_cols
        .iter()
        .map(|&c| {
            block
                .columns
                .get(c)
                .map(|col| {
                    if col.label.is_empty() {
                        col.name.clone()
                    } else {
                        col.label.clone()
                    }
                })
                .unwrap_or_default()
        })
        .collect();
    let rows: Vec<&[Option<String>]> = visible_rows
        .iter()
        .filter(|r| selected.is_empty() || selected.contains(r))
        .filter_map(|&r| block.rows.get(r).map(Vec::as_slice))
        .collect();
    match format {
        CopyFormat::Tsv => {
            let mut out = vec![headers.join("\t")];
            for row in &rows {
                let cells: Vec<String> = visible_cols
                    .iter()
                    .map(|&c| {
                        row.get(c)
                            .cloned()
                            .flatten()
                            .unwrap_or_default()
                            .replace(['\t', '\n', '\r'], " ")
                    })
                    .collect();
                out.push(cells.join("\t"));
            }
            out.join("\n")
        }
        CopyFormat::Csv => {
            let mut writer = csv::WriterBuilder::new()
                .has_headers(false)
                .from_writer(Vec::new());
            let _ = writer.write_record(&headers);
            for row in &rows {
                let cells: Vec<String> = visible_cols
                    .iter()
                    .map(|&c| row.get(c).cloned().flatten().unwrap_or_default())
                    .collect();
                let _ = writer.write_record(&cells);
            }
            let bytes = writer.into_inner().unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        CopyFormat::Json => {
            let objects: Vec<serde_json::Map<String, Value>> = rows
                .iter()
                .map(|row| {
                    let mut obj = serde_json::Map::new();
                    for (&c, name) in visible_cols.iter().zip(&headers) {
                        obj.insert(
                            name.clone(),
                            row.get(c)
                                .and_then(|v| v.as_deref())
                                .map(|s| Value::String(s.to_string()))
                                .unwrap_or(Value::Null),
                        );
                    }
                    obj
                })
                .collect();
            serde_json::to_string_pretty(&Value::Array(
                objects.into_iter().map(Value::Object).collect(),
            ))
            .unwrap_or_default()
        }
        CopyFormat::Markdown => {
            let escape = |s: &str| s.replace('|', "\\|").replace(['\n', '\r'], " ");
            let header_cells: Vec<String> = headers.iter().map(|h| escape(h)).collect();
            let mut out = vec![
                format!("| {} |", header_cells.join(" | ")),
                format!("| {} |", vec!["---"; headers.len()].join(" | ")),
            ];
            for row in &rows {
                let cells: Vec<String> = visible_cols
                    .iter()
                    .map(|&c| escape(&row.get(c).cloned().flatten().unwrap_or_default()))
                    .collect();
                out.push(format!("| {} |", cells.join(" | ")));
            }
            out.join("\n")
        }
        CopyFormat::Insert => {
            let quoted: Vec<String> = headers
                .iter()
                .map(|h| format!("\"{}\"", h.replace('"', "\"\"")))
                .collect();
            let mut out = Vec::new();
            for row in &rows {
                let vals: Vec<String> = visible_cols
                    .iter()
                    .map(|&c| match row.get(c).and_then(|v| v.as_deref()) {
                        None => "NULL".into(),
                        Some(s) => format!("'{}'", s.replace('\'', "''")),
                    })
                    .collect();
                out.push(format!(
                    "INSERT INTO \"{table}\" ({}) VALUES ({});",
                    quoted.join(", "),
                    vals.join(", ")
                ));
            }
            out.join("\n")
        }
        CopyFormat::Update => {
            let mut out = Vec::new();
            for row in &rows {
                let sets: Vec<String> = visible_cols
                    .iter()
                    .zip(&quoted_ident_headers(&headers))
                    .map(|(&c, q)| {
                        format!(
                            "{} = {}",
                            q,
                            sql_value(row.get(c).and_then(|v| v.as_deref()))
                        )
                    })
                    .collect();
                let wheres: Vec<String> = visible_cols
                    .iter()
                    .zip(&quoted_ident_headers(&headers))
                    .map(|(&c, q)| match row.get(c).and_then(|v| v.as_deref()) {
                        None => format!("{q} IS NULL"),
                        Some(_) => format!(
                            "{} = {}",
                            q,
                            sql_value(row.get(c).and_then(|v| v.as_deref()))
                        ),
                    })
                    .collect();
                out.push(format!(
                    "UPDATE \"{table}\"\nSET {}\nWHERE {};",
                    sets.join(", "),
                    wheres.join(" AND ")
                ));
            }
            out.join("\n")
        }
    }
}

fn quoted_ident_headers(headers: &[String]) -> Vec<String> {
    headers
        .iter()
        .map(|h| format!("\"{}\"", h.replace('"', "\"\"")))
        .collect()
}

fn sql_value(v: Option<&str>) -> String {
    match v {
        None => "NULL".into(),
        Some(s) => format!("'{}'", s.replace('\'', "''")),
    }
}

/// 多选中数值列的计数与求和摘要。
pub fn selection_summary(block: &ResultSetBlock, selected: &BTreeSet<usize>) -> String {
    if selected.is_empty() {
        return String::new();
    }
    let mut parts = vec![crate::i18n::tr_args("s0885", &[("arg0", &selected.len())])];
    for (c, meta) in block.columns.iter().enumerate() {
        let mut count = 0usize;
        let mut sum = 0.0f64;
        for &r in selected {
            if let Some(Some(s)) = block.rows.get(r).and_then(|row| row.get(c))
                && let Ok(n) = s.trim().parse::<f64>()
            {
                sum += n;
                count += 1;
            }
        }
        if count > 0 && count == selected.len() {
            let name = if meta.label.is_empty() {
                meta.name.as_str()
            } else {
                meta.label.as_str()
            };
            parts.push(crate::i18n::tr_args(
                "s0964",
                &[("name", &(name)), ("sum", &(format_number(sum)))],
            ));
        }
    }
    parts.join(" · ")
}

fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n:.4}")
    }
}

/// 解析从电子表格粘贴的 TSV 文本；空单元格按 NULL 处理。
pub fn parse_tsv_paste(text: &str) -> Vec<Vec<Option<String>>> {
    text.trim_end_matches(['\r', '\n'])
        .lines()
        .map(|line| {
            line.split('\t')
                .map(|cell| {
                    let v = cell.trim();
                    if v.is_empty() {
                        None
                    } else {
                        Some(v.to_string())
                    }
                })
                .collect()
        })
        .filter(|row: &Vec<Option<String>>| row.iter().any(|v| v.is_some()))
        .collect()
}

/// 按当前筛选生成批量 `UPDATE ... WHERE <条件>`，供执行前预览。
pub fn build_where_update_sql(
    dialect: Dialect,
    quote: &str,
    full_table: &str,
    column: &str,
    value: Option<&str>,
    where_clause: &str,
) -> Result<String, String> {
    let where_clause = where_clause.trim();
    if where_clause.is_empty() {
        return Err(crate::i18n::tr("s0399"));
    }
    let mysql = dialect == Dialect::Mysql || quote == "`";
    let lit = match value {
        None => "NULL".into(),
        Some(v) => {
            let escaped = if mysql {
                v.replace('\\', "\\\\")
            } else {
                v.to_string()
            };
            format!("'{}'", escaped.replace('\'', "''"))
        }
    };
    let close = if quote == "[" { "]" } else { quote };
    let ident = format!(
        "{quote}{}{close}",
        column.replace(close, &format!("{close}{close}"))
    );
    Ok(format!(
        "UPDATE {full_table}\nSET {ident} = {lit}\nWHERE {where_clause};"
    ))
}

/// 单元格详情的 JSON 格式化；不是合法 JSON 时原样返回。
pub fn format_json_if_valid(text: &str) -> String {
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return text.to_string();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.to_string()),
        Err(_) => text.to_string(),
    }
}

/// 识别常见图像格式的十六进制内容，供单元格详情预览。
pub fn image_kind_from_hex(hex: &str) -> Option<&'static str> {
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
        .collect();
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"BM") {
        Some("bmp")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::protocol::ColumnMeta;

    fn sample_block() -> ResultSetBlock {
        ResultSetBlock {
            columns: vec![
                ColumnMeta {
                    name: "id".into(),
                    label: "id".into(),
                    ..Default::default()
                },
                ColumnMeta {
                    name: "name".into(),
                    label: "姓名".into(),
                    ..Default::default()
                },
                ColumnMeta {
                    name: "empty".into(),
                    label: "empty".into(),
                    ..Default::default()
                },
            ],
            rows: vec![
                vec![Some("1".into()), Some("Alice".into()), None],
                vec![Some("2".into()), Some("Bob".into()), None],
                vec![Some("3".into()), Some("Alice Smith".into()), None],
            ],
            ..Default::default()
        }
    }

    #[test]
    fn layout_pins_hides_and_fits() {
        let block = sample_block();
        let mut layout = GridLayout {
            order: vec![1, 0, 2],
            hidden: BTreeSet::from([2]),
            frozen: 1,
            hide_empty_columns: true,
            ..Default::default()
        };
        assert_eq!(layout.display_order(3), vec![1, 0, 2]);
        assert_eq!(layout.visible_columns(&block), vec![1, 0]);
        layout.move_column(3, 0, true);
        assert_eq!(layout.order.first(), Some(&0));
        layout.pin_column(3, 2);
        assert_eq!(layout.frozen, 1);
        assert_eq!(layout.display_order(3).first(), Some(&2));
        let widths = layout.auto_fit_widths(&block, &layout.visible_columns(&block));
        assert!(widths[0] >= 50.0 && widths.iter().all(|&w| w > 0.0));
    }

    #[test]
    fn local_filters_support_fulltext_and_operators() {
        let block = sample_block();
        let mut filters = LocalFilters::default();
        assert_eq!(filter_rows(&block, &filters), vec![0, 1, 2]);
        filters.search = "alice".into();
        assert_eq!(filter_rows(&block, &filters), vec![0, 2]);
        filters.search.clear();
        filters.columns.insert(1, "=Alice".into());
        assert_eq!(filter_rows(&block, &filters), vec![0]);
        filters.columns.clear();
        filters.columns.insert(0, ">1".into());
        assert_eq!(filter_rows(&block, &filters), vec![1, 2]);
        filters.columns.insert(1, "!Alice".into());
        assert_eq!(filter_rows(&block, &filters), vec![1]);
    }

    #[test]
    fn selection_formats_and_summary() {
        let block = sample_block();
        let selected = BTreeSet::from([0, 1]);
        let cols = vec![0, 1];
        assert_eq!(
            format_selection(&block, &[0, 1, 2], &selected, &cols, CopyFormat::Tsv, "t"),
            "id\t姓名\n1\tAlice\n2\tBob"
        );
        assert!(
            format_selection(&block, &[0, 1, 2], &selected, &cols, CopyFormat::Json, "t")
                .contains("Alice")
        );
        assert!(
            format_selection(
                &block,
                &[0, 1, 2],
                &selected,
                &cols,
                CopyFormat::Markdown,
                "t"
            )
            .starts_with("| id | 姓名 |")
        );
        assert_eq!(
            format_selection(
                &block,
                &[0, 1, 2],
                &selected,
                &cols,
                CopyFormat::Insert,
                "t"
            ),
            "INSERT INTO \"t\" (\"id\", \"姓名\") VALUES ('1', 'Alice');\nINSERT INTO \"t\" (\"id\", \"姓名\") VALUES ('2', 'Bob');"
        );
        assert!(
            format_selection(
                &block,
                &[0, 1, 2],
                &selected,
                &cols,
                CopyFormat::Update,
                "t"
            )
            .contains("SET \"id\" = '1'")
        );
        assert_eq!(
            selection_summary(&block, &selected),
            "已选 2 行 · id 求和 3"
        );
    }

    #[test]
    fn paste_and_where_update_and_json_detail() {
        assert_eq!(
            parse_tsv_paste("1\tAlice\n2\t\n"),
            vec![
                vec![Some("1".into()), Some("Alice".into())],
                vec![Some("2".into()), None],
            ]
        );
        assert!(build_where_update_sql(Dialect::Mysql, "`", "`t`", "name", Some("X"), "").is_err());
        assert_eq!(
            build_where_update_sql(
                Dialect::Mysql,
                "`",
                "`t`",
                "name",
                Some("O'Brien"),
                "id = 1"
            )
            .unwrap(),
            "UPDATE `t`\nSET `name` = 'O''Brien'\nWHERE id = 1;"
        );
        assert!(format_json_if_valid("{\"a\":1}").contains("\n  \"a\": 1"));
        assert_eq!(format_json_if_valid("not json"), "not json");
        assert_eq!(image_kind_from_hex("89504E470D0A1A0A0000"), Some("png"));
        assert_eq!(image_kind_from_hex("4142"), None);
    }
}
