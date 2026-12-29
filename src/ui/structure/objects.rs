//! 数据库对象与索引 / 外键 / 注释 / 字符集的可审查 DDL 生成。
//!
//! 所有函数只生成 SQL 文本，绝不直接执行；由调用方放入「变更 SQL」或 SQL 编辑器供人工审查。

use crate::dialect::Dialect;
use crate::util::{qualified_ident, quote_ident, sql_literal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Database,
    Schema,
    View,
    Procedure,
    Function,
    Trigger,
}

impl ObjectKind {
    pub const ALL: [ObjectKind; 6] = [
        ObjectKind::Database,
        ObjectKind::Schema,
        ObjectKind::View,
        ObjectKind::Procedure,
        ObjectKind::Function,
        ObjectKind::Trigger,
    ];

    pub fn label(self) -> String {
        match self {
            ObjectKind::Database => crate::i18n::tr("s0713"),
            ObjectKind::Schema => "Schema".to_string(),
            ObjectKind::View => crate::i18n::tr("s0022"),
            ObjectKind::Procedure => crate::i18n::tr("s0714"),
            ObjectKind::Function => crate::i18n::tr("s0665"),
            ObjectKind::Trigger => crate::i18n::tr("s0715"),
        }
    }
}

/// 为一个新对象生成可编辑的创建模板（不同方言使用各自语法）。
pub fn create_object_template(
    kind: ObjectKind,
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    name: &str,
    quote: &str,
) -> String {
    let name = name.trim();
    let q = |s: &str| quote_ident(s, quote);
    let scope = schema.as_deref().or(catalog.as_deref()).unwrap_or("");
    match kind {
        ObjectKind::Database => format!("CREATE DATABASE {};", q(name)),
        ObjectKind::Schema => format!("CREATE SCHEMA {};", q(name)),
        ObjectKind::View => {
            let target = if scope.is_empty() {
                q(name)
            } else {
                format!("{}.{}", q(scope), q(name))
            };
            format!("CREATE OR REPLACE VIEW {target} AS\nSELECT 1 AS id;")
        }
        ObjectKind::Procedure => match dialect {
            Dialect::Mysql => format!(
                "DELIMITER $$\nCREATE PROCEDURE {}{}()\nBEGIN\n  SELECT 1;\nEND$$\nDELIMITER ;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            Dialect::Postgres => format!(
                "CREATE OR REPLACE PROCEDURE {}{}()\nLANGUAGE plpgsql\nAS $$\nBEGIN\n  RAISE NOTICE 'hello';\nEND;\n$$;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            Dialect::SqlServer => format!(
                "CREATE PROCEDURE {}{} AS\nBEGIN\n  SELECT 1;\nEND;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            _ => format!(
                "CREATE OR REPLACE PROCEDURE {}{}\nIS\nBEGIN\n  NULL;\nEND;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
        },
        ObjectKind::Function => match dialect {
            Dialect::Mysql => format!(
                "DELIMITER $$\nCREATE FUNCTION {}{}() RETURNS INT\nDETERMINISTIC\nBEGIN\n  RETURN 1;\nEND$$\nDELIMITER ;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            Dialect::Postgres => format!(
                "CREATE OR REPLACE FUNCTION {}{}() RETURNS integer\nLANGUAGE plpgsql\nAS $$\nBEGIN\n  RETURN 1;\nEND;\n$$;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            Dialect::SqlServer => format!(
                "CREATE FUNCTION {}{}() RETURNS int\nAS\nBEGIN\n  RETURN 1;\nEND;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
            _ => format!(
                "CREATE OR REPLACE FUNCTION {}{} RETURN NUMBER\nIS\nBEGIN\n  RETURN 1;\nEND;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
        },
        ObjectKind::Trigger => match dialect {
            Dialect::Mysql => crate::i18n::tr_args("s0926", &[("arg0", &q(name))]),
            Dialect::Postgres => format!(
                "CREATE OR REPLACE FUNCTION {}() RETURNS trigger AS $$\nBEGIN\n  RETURN NEW;\nEND;\n$$ LANGUAGE plpgsql;\nCREATE TRIGGER {} BEFORE INSERT ON table_name FOR EACH ROW EXECUTE FUNCTION {}();",
                q(&format!("{name}_fn")),
                q(name),
                q(&format!("{name}_fn"))
            ),
            Dialect::SqlServer => format!(
                "CREATE TRIGGER {} ON dbo.table_name AFTER INSERT AS\nBEGIN\n  SELECT 1;\nEND;",
                q(name)
            ),
            _ => format!(
                "CREATE OR REPLACE TRIGGER {}{} BEFORE INSERT ON table_name FOR EACH ROW\nBEGIN\n  NULL;\nEND;",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}.", q(scope))
                },
                q(name)
            ),
        },
    }
}

pub fn drop_object_sql(
    kind: ObjectKind,
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: Option<&str>,
    name: &str,
    quote: &str,
) -> String {
    let q = |s: &str| quote_ident(s, quote);
    let scope = schema.as_deref().or(catalog.as_deref()).unwrap_or("");
    let qualified = if scope.is_empty() {
        q(name)
    } else {
        format!("{}.{}", q(scope), q(name))
    };
    match kind {
        ObjectKind::Database => format!("DROP DATABASE {};", q(name)),
        ObjectKind::Schema => format!("DROP SCHEMA {};", qualified),
        ObjectKind::View => format!("DROP VIEW {};", qualified),
        ObjectKind::Procedure => match dialect {
            Dialect::Postgres => format!("DROP PROCEDURE {}();", qualified),
            _ => format!("DROP PROCEDURE {};", qualified),
        },
        ObjectKind::Function => match dialect {
            Dialect::Postgres => format!("DROP FUNCTION {}();", qualified),
            _ => format!("DROP FUNCTION {};", qualified),
        },
        ObjectKind::Trigger => match (dialect, table) {
            (Dialect::Mysql, Some(t)) => format!("DROP TRIGGER IF EXISTS {} ON {};", q(name), q(t)),
            (Dialect::SqlServer, Some(t)) => format!("DROP TRIGGER {} ON {};", qualified, q(t)),
            _ => format!("DROP TRIGGER {};", qualified),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create_index_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    name: &str,
    columns: &[String],
    unique: bool,
    quote: &str,
) -> Result<String, String> {
    let cols: Vec<String> = columns
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .map(|c| quote_ident(c, quote))
        .collect();
    if cols.is_empty() || name.trim().is_empty() {
        return Err(crate::i18n::tr("s0716"));
    }
    let full = qualified_ident(dialect, catalog, schema, table, quote);
    // MySQL 的索引名在表内唯一，不能带库名；标准 SQL 允许 schema.index_name。
    let idx_name = if dialect.uses_mysql_alter() {
        quote_ident(name.trim(), quote)
    } else {
        let prefix = match (catalog, schema) {
            (_, Some(s)) if !dialect.qualifies_with_catalog() => {
                format!("{}.", quote_ident(s, quote))
            }
            (Some(c), Some(s))
                if dialect.qualifies_with_catalog() && !dialect.schema_duplicates_catalog() =>
            {
                format!("{}.", quote_ident(s, quote))
            }
            _ => String::new(),
        };
        format!("{prefix}{}", quote_ident(name.trim(), quote))
    };
    Ok(format!(
        "CREATE {}INDEX {} ON {} ({});",
        if unique { "UNIQUE " } else { "" },
        idx_name,
        full,
        cols.join(", ")
    ))
}

pub fn drop_index_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    name: &str,
    quote: &str,
) -> String {
    let full = qualified_ident(dialect, catalog, schema, table, quote);
    if dialect.uses_mysql_alter() {
        format!(
            "ALTER TABLE {full} DROP INDEX {};",
            quote_ident(name, quote)
        )
    } else {
        format!("DROP INDEX {};", quote_ident(name, quote))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn add_foreign_key_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    name: &str,
    fk_column: &str,
    pk_table: &str,
    pk_column: &str,
    pk_schema: &Option<String>,
    quote: &str,
) -> Result<String, String> {
    if name.trim().is_empty()
        || fk_column.trim().is_empty()
        || pk_table.trim().is_empty()
        || pk_column.trim().is_empty()
    {
        return Err(crate::i18n::tr("s0717"));
    }
    let target = qualified_ident(dialect, catalog, pk_schema, pk_table, quote);
    Ok(format!(
        "ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({});",
        qualified_ident(dialect, catalog, schema, table, quote),
        quote_ident(name.trim(), quote),
        quote_ident(fk_column.trim(), quote),
        target,
        quote_ident(pk_column.trim(), quote)
    ))
}

pub fn drop_foreign_key_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    name: &str,
    quote: &str,
) -> String {
    let full = qualified_ident(dialect, catalog, schema, table, quote);
    if dialect.uses_mysql_alter() {
        format!(
            "ALTER TABLE {full} DROP FOREIGN KEY {};",
            quote_ident(name, quote)
        )
    } else {
        format!(
            "ALTER TABLE {full} DROP CONSTRAINT {};",
            quote_ident(name, quote)
        )
    }
}

/// 表或列注释；SQL Server 不支持 COMMENT ON，由调用方提示手工编辑。
pub fn comment_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    column: Option<(&str, &str)>,
    comment: &str,
    quote: &str,
) -> Option<String> {
    let text = sql_literal(comment, dialect.uses_mysql_alter());
    let full = qualified_ident(dialect, catalog, schema, table, quote);
    if dialect.uses_mysql_alter() {
        return match column {
            None => Some(format!("ALTER TABLE {full} COMMENT = {text};")),
            Some((col, ty)) if !col.trim().is_empty() => Some(format!(
                "ALTER TABLE {full} MODIFY COLUMN {} {} COMMENT {text};",
                quote_ident(col.trim(), quote),
                if ty.trim().is_empty() {
                    "VARCHAR(255)"
                } else {
                    ty.trim()
                }
            )),
            _ => None,
        };
    }
    if matches!(
        dialect,
        Dialect::Postgres | Dialect::Oracle | Dialect::Dameng | Dialect::Informix
    ) {
        return match column {
            None => Some(format!("COMMENT ON TABLE {full} IS {text};")),
            Some((col, _)) if !col.trim().is_empty() => Some(format!(
                "COMMENT ON COLUMN {full}.{} IS {text};",
                quote_ident(col.trim(), quote)
            )),
            _ => None,
        };
    }
    None
}

/// MySQL 系列表级字符集与排序规则。
pub fn table_options_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    charset: &str,
    collation: &str,
    quote: &str,
) -> Option<String> {
    if !dialect.uses_mysql_alter() {
        return None;
    }
    let mut parts = Vec::new();
    if !charset.trim().is_empty() {
        parts.push(format!("DEFAULT CHARACTER SET {}", charset.trim()));
    }
    if !collation.trim().is_empty() {
        parts.push(format!("COLLATE {}", collation.trim()));
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "ALTER TABLE {} {};",
        qualified_ident(dialect, catalog, schema, table, quote),
        parts.join(" ")
    ))
}

/// 触发器启用 / 禁用 / 编译（方言支持时）。
pub fn trigger_control_sql(
    dialect: Dialect,
    name: &str,
    action: &str,
    quote: &str,
) -> Option<String> {
    let q = quote_ident(name, quote);
    match dialect {
        Dialect::Oracle | Dialect::Dameng => match action {
            "enable" => Some(format!("ALTER TRIGGER {q} ENABLE;")),
            "disable" => Some(format!("ALTER TRIGGER {q} DISABLE;")),
            "compile" => Some(format!("ALTER TRIGGER {q} COMPILE;")),
            _ => None,
        },
        Dialect::Postgres => match action {
            "enable" => Some(crate::i18n::tr_args("s0976", &[("q", &(q))])),
            "disable" => Some(crate::i18n::tr_args("s0977", &[("q", &(q))])),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_and_fk_sql_by_dialect() {
        let cat = Some("db".into());
        let sch = Some("public".into());
        assert_eq!(
            create_index_sql(
                Dialect::Mysql,
                &cat,
                &None,
                "users",
                "idx_name",
                &["name".into()],
                true,
                "`"
            )
            .unwrap(),
            "CREATE UNIQUE INDEX `idx_name` ON `db`.`users` (`name`);"
        );
        assert_eq!(
            drop_index_sql(Dialect::Mysql, &None, &None, "users", "idx_name", "`"),
            "ALTER TABLE `users` DROP INDEX `idx_name`;"
        );
        assert!(
            create_index_sql(Dialect::Postgres, &cat, &sch, "users", "", &[], false, "\"").is_err()
        );
        assert_eq!(
            add_foreign_key_sql(
                Dialect::Postgres,
                &None,
                &sch,
                "orders",
                "fk_u",
                "user_id",
                "users",
                "id",
                &sch,
                "\""
            )
            .unwrap(),
            "ALTER TABLE \"public\".\"orders\" ADD CONSTRAINT \"fk_u\" FOREIGN KEY (\"user_id\") REFERENCES \"public\".\"users\" (\"id\");"
        );
        assert_eq!(
            drop_foreign_key_sql(Dialect::Mysql, &None, &None, "orders", "fk_u", "`"),
            "ALTER TABLE `orders` DROP FOREIGN KEY `fk_u`;"
        );
    }

    #[test]
    fn comments_charset_and_object_templates() {
        assert_eq!(
            comment_sql(
                Dialect::Mysql,
                &None,
                &None,
                "t",
                Some(("c", "VARCHAR(20)")),
                "备注",
                "`"
            ),
            Some("ALTER TABLE `t` MODIFY COLUMN `c` VARCHAR(20) COMMENT '备注';".into())
        );
        assert_eq!(
            comment_sql(
                Dialect::Postgres,
                &None,
                &Some("s".into()),
                "t",
                None,
                "表注",
                "\""
            ),
            Some("COMMENT ON TABLE \"s\".\"t\" IS '表注';".into())
        );
        assert_eq!(
            table_options_sql(
                Dialect::Mysql,
                &None,
                &None,
                "t",
                "utf8mb4",
                "utf8mb4_general_ci",
                "`"
            ),
            Some(
                "ALTER TABLE `t` DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci;".into()
            )
        );
        assert!(
            create_object_template(
                ObjectKind::View,
                Dialect::Mysql,
                &None,
                &Some("db".into()),
                "v1",
                "`"
            )
            .contains("CREATE OR REPLACE VIEW `db`.`v1`")
        );
        assert!(
            create_object_template(
                ObjectKind::Procedure,
                Dialect::Mysql,
                &None,
                &None,
                "p1",
                "`"
            )
            .contains("DELIMITER $$")
        );
        assert_eq!(
            trigger_control_sql(Dialect::Oracle, "trg_1", "enable", "\""),
            Some("ALTER TRIGGER \"trg_1\" ENABLE;".into())
        );
    }

    /// MySQL 的 COMMENT 字面量必须转义反斜杠，否则 `a\'` 会提前闭合字面量。
    #[test]
    fn mysql_comment_escapes_backslashes() {
        assert_eq!(
            comment_sql(Dialect::Mysql, &None, &None, "t", None, "a\\'", "`"),
            Some("ALTER TABLE `t` COMMENT = 'a\\\\''';".into())
        );
        assert_eq!(
            comment_sql(Dialect::Postgres, &None, &None, "t", None, "a\\'", "\""),
            Some("COMMENT ON TABLE \"t\" IS 'a\\''';".into())
        );
    }
}
