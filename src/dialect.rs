//! 数据库方言能力表：集中维护主流与信创数据库的语法 / 元数据差异。
//!
//! Rust UI 与 Java `JdbcBridge` 使用同一套方言归类，避免连接建立前后的判断分裂
//! （例如 OceanBase 的 `dbProduct` 不是 MySQL，但 DDL 必须使用 MySQL 的 `MODIFY COLUMN`）。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Mysql,
    Postgres,
    Oracle,
    Dameng,
    SqlServer,
    Db2,
    Informix,
    Sqlite,
    H2,
    ClickHouse,
    Generic,
}

impl Dialect {
    /// Stable lowercase identifier shared with Java `Session.dialectFor`.
    pub fn as_str(self) -> &'static str {
        match self {
            Dialect::Mysql => "mysql",
            Dialect::Postgres => "postgres",
            Dialect::Oracle => "oracle",
            Dialect::Dameng => "dameng",
            Dialect::SqlServer => "sqlserver",
            Dialect::Db2 => "db2",
            Dialect::Informix => "informix",
            Dialect::Sqlite => "sqlite",
            Dialect::H2 => "h2",
            Dialect::ClickHouse => "clickhouse",
            Dialect::Generic => "generic",
        }
    }

    /// Identifier quote character reported by JDBC for this family.
    pub fn quote_char(self) -> &'static str {
        match self {
            Dialect::Mysql => "`",
            _ => "\"",
        }
    }

    /// Whether `CREATE TABLE / VIEW IF NOT EXISTS` is accepted.
    pub fn supports_if_not_exists(self) -> bool {
        matches!(
            self,
            Dialect::Mysql
                | Dialect::Postgres
                | Dialect::Dameng
                | Dialect::Sqlite
                | Dialect::H2
                | Dialect::ClickHouse
        )
    }

    /// Whether column modification uses `ALTER TABLE ... MODIFY COLUMN ...`.
    pub fn uses_mysql_alter(self) -> bool {
        self == Dialect::Mysql
    }

    /// Whether a catalog part may appear in a qualified object name.
    ///
    /// PostgreSQL、Oracle、达梦、DB2 等只接受 `schema.table`；写成
    /// `catalog.schema.table` 会直接报语法错误，所以必须按方言裁剪。
    pub fn qualifies_with_catalog(self) -> bool {
        !matches!(
            self,
            Dialect::Postgres
                | Dialect::Oracle
                | Dialect::Dameng
                | Dialect::Db2
                | Dialect::Informix
                | Dialect::Sqlite
        )
    }

    /// Whether the driver exposes databases as catalogs, making a schema part a duplicate.
    ///
    /// MySQL 系列的 schema 与 catalog 是同一个库，同时拼两段会得到非法的 `db.db.table`。
    pub fn schema_duplicates_catalog(self) -> bool {
        matches!(self, Dialect::Mysql | Dialect::ClickHouse)
    }

    /// Whether JDBC `Integer.MIN_VALUE` fetch size enables streaming.
    pub fn streams_with_min_fetch_size(self) -> bool {
        self == Dialect::Mysql
    }

    /// Additional system schemas to hide from the object tree and ER diagram.
    pub fn system_schemas(self) -> &'static [&'static str] {
        match self {
            Dialect::Oracle | Dialect::Dameng => &[
                "SYS",
                "SYSTEM",
                "SYSAUX",
                "OUTLN",
                "DBSNMP",
                "XDB",
                "AUDSYS",
                "APPQOSSYS",
                "GSMADMIN_INTERNAL",
                "CTXSYS",
                "MDSYS",
                "ORDSYS",
                "WMSYS",
                "SYSDBA",
                "SYSAUDITOR",
                "SYSSSO",
                "SYSMANAGER",
            ],
            Dialect::Postgres => &[
                "INFORMATION_SCHEMA",
                "PG_CATALOG",
                "PG_TOAST",
                "PG_TOAST_TEMP_REL",
                "PG_TEMP",
                "SYS_CATALOG",
                "SYS",
            ],
            Dialect::Mysql => &[
                "INFORMATION_SCHEMA",
                "PERFORMANCE_SCHEMA",
                "MYSQL",
                "SYS",
                "OCEANBASE",
            ],
            Dialect::Informix => &["SYSMASTER", "SYSUSER", "INFORMIX", "INFORMATION_SCHEMA"],
            Dialect::SqlServer => &["INFORMATION_SCHEMA", "SYS", "GUEST"],
            _ => COMMON_SYSTEM_SCHEMAS,
        }
    }

    /// Session-level schema switch SQL when `Connection.setSchema` is unsupported.
    pub fn schema_switch_sql(self, schema: &str) -> Option<String> {
        match self {
            Dialect::Postgres => Some(format!("SET search_path TO {}", quote_simple(schema, "\""))),
            Dialect::Oracle | Dialect::Dameng => {
                Some(format!("ALTER SESSION SET CURRENT_SCHEMA = {schema}"))
            }
            Dialect::Mysql | Dialect::Informix | Dialect::Generic => {
                Some(format!("USE {}", quote_simple(schema, "`")))
            }
            _ => None,
        }
    }
}

/// Schemas hidden regardless of the detected dialect.
pub const COMMON_SYSTEM_SCHEMAS: &[&str] = &[
    "INFORMATION_SCHEMA",
    "SYS",
    "SYSTEM",
    "SYSCAT",
    "SYSIBM",
    "PG_CATALOG",
    "PG_TOAST",
    "PERFORMANCE_SCHEMA",
    "MYSQL",
    "SQLJ",
    "SQLITE_MASTER",
    "SYSDBA",
    "SYSAUDITOR",
    "SYSSSO",
    "SYSMASTER",
    "SYSUSER",
    "OCEANBASE",
];

fn quote_simple(name: &str, q: &str) -> String {
    format!("{q}{}{q}", name.replace(q, &format!("{q}{q}")))
}

/// Classifies a live JDBC `DatabaseMetaData::getDatabaseProductName()` value.
pub fn dialect_for_product(product: &str) -> Dialect {
    let p = product.to_ascii_lowercase();
    if p.contains("gbase 8s") || p.contains("informix") {
        return Dialect::Informix;
    }
    if p.contains("dameng") || p.contains("dm dbms") || p.contains("dmdbms") {
        return Dialect::Dameng;
    }
    if p.contains("xugu") {
        return Dialect::Oracle;
    }
    if p.contains("gbase 8c") {
        return Dialect::Postgres;
    }
    if p.contains("postgres")
        || p.contains("opengauss")
        || p.contains("gaussdb")
        || p.contains("kingbase")
        || p.contains("oscar")
        || p.contains("greenplum")
        || (p.contains("polardb") && p.contains("pg"))
    {
        return Dialect::Postgres;
    }
    if p.contains("oceanbase")
        || p.contains("tidb")
        || p.contains("doris")
        || p.contains("starrocks")
        || p.contains("tdsql")
        || p.contains("gbase")
        || p.contains("mysql")
        || p.contains("mariadb")
    {
        return Dialect::Mysql;
    }
    if p.contains("oracle") {
        return Dialect::Oracle;
    }
    if p.contains("microsoft")
        || p.contains("sql server")
        || p.contains("sqlserver")
        || p.contains("sybase")
    {
        return Dialect::SqlServer;
    }
    if p.contains("db2") {
        return Dialect::Db2;
    }
    if p.contains("sqlite") {
        return Dialect::Sqlite;
    }
    if p.contains("h2") {
        return Dialect::H2;
    }
    if p.contains("clickhouse") {
        return Dialect::ClickHouse;
    }
    Dialect::Generic
}

/// Classifies a configured connection preset label, including before connecting.
pub fn dialect_for_db_type(db_type: &str) -> Dialect {
    let t = db_type.to_ascii_lowercase();
    if t.contains("gbase 8s") {
        return Dialect::Informix;
    }
    if t.contains("dameng") || t.contains("达梦") {
        return Dialect::Dameng;
    }
    if t.contains("oracle") || t.contains("xugu") {
        return Dialect::Oracle;
    }
    if t.contains("opengauss")
        || t.contains("gaussdb")
        || t.contains("kingbase")
        || t.contains("金仓")
        || t.contains("oscar")
        || t.contains("神通")
        || t.contains("postgresql")
        || t.contains("gbase 8c")
    {
        return Dialect::Postgres;
    }
    if t.contains("mysql")
        || t.contains("mariadb")
        || t.contains("oceanbase")
        || t.contains("tidb")
        || t.contains("doris")
        || t.contains("gbase 8a")
        || t.contains("tdsql")
    {
        return Dialect::Mysql;
    }
    if t.contains("sql server") || t.contains("sqlserver") {
        return Dialect::SqlServer;
    }
    if t.contains("db2") {
        return Dialect::Db2;
    }
    if t.contains("sqlite") {
        return Dialect::Sqlite;
    }
    if t == "h2" {
        return Dialect::H2;
    }
    if t.contains("clickhouse") {
        return Dialect::ClickHouse;
    }
    Dialect::Generic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_domestic_product_names() {
        assert_eq!(dialect_for_product("DM DBMS"), Dialect::Dameng);
        assert_eq!(dialect_for_product("Dameng"), Dialect::Dameng);
        assert_eq!(dialect_for_product("KingbaseES"), Dialect::Postgres);
        assert_eq!(dialect_for_product("openGauss"), Dialect::Postgres);
        assert_eq!(dialect_for_product("GaussDB"), Dialect::Postgres);
        assert_eq!(dialect_for_product("Oscar"), Dialect::Postgres);
        assert_eq!(dialect_for_product("OceanBase"), Dialect::Mysql);
        assert_eq!(dialect_for_product("TiDB"), Dialect::Mysql);
        assert_eq!(dialect_for_product("GBase 8s"), Dialect::Informix);
        assert_eq!(dialect_for_product("GBase 8a"), Dialect::Mysql);
        assert_eq!(dialect_for_product("GBase 8c"), Dialect::Postgres);
        assert_eq!(dialect_for_product("MySQL"), Dialect::Mysql);
        assert_eq!(dialect_for_product("PostgreSQL"), Dialect::Postgres);
        assert_eq!(dialect_for_product("Oracle"), Dialect::Oracle);
        assert_eq!(dialect_for_product("Unknown DB"), Dialect::Generic);
    }

    #[test]
    fn classifies_preset_labels_even_before_connecting() {
        assert_eq!(dialect_for_db_type("达梦 Dameng"), Dialect::Dameng);
        assert_eq!(
            dialect_for_db_type("人大金仓 KingbaseES"),
            Dialect::Postgres
        );
        assert_eq!(dialect_for_db_type("神通 Oscar"), Dialect::Postgres);
        assert_eq!(dialect_for_db_type("南大通用 GBase 8s"), Dialect::Informix);
        assert_eq!(dialect_for_db_type("OceanBase"), Dialect::Mysql);
        assert_eq!(dialect_for_db_type("TiDB"), Dialect::Mysql);
        assert_eq!(dialect_for_db_type("Apache Doris"), Dialect::Mysql);
        assert_eq!(dialect_for_db_type("自定义 JDBC URL"), Dialect::Generic);
    }

    #[test]
    fn dialect_capabilities_match_dialect_families() {
        assert!(dialect_for_db_type("OceanBase").uses_mysql_alter());
        assert!(!dialect_for_db_type("达梦 Dameng").uses_mysql_alter());
        assert!(dialect_for_product("DM DBMS").supports_if_not_exists());
        assert!(!dialect_for_db_type("Oracle").supports_if_not_exists());
        assert!(
            dialect_for_db_type("Oracle")
                .system_schemas()
                .contains(&"SYSDBA")
        );
        assert!(
            dialect_for_product("OceanBase")
                .system_schemas()
                .contains(&"OCEANBASE")
        );
        assert_eq!(
            dialect_for_db_type("人大金仓 KingbaseES").schema_switch_sql("sales"),
            Some("SET search_path TO \"sales\"".into())
        );
        assert_eq!(
            dialect_for_db_type("达梦 Dameng").schema_switch_sql("SALES"),
            Some("ALTER SESSION SET CURRENT_SCHEMA = SALES".into())
        );
    }

    #[test]
    fn qualification_rules_follow_the_dialect() {
        // PostgreSQL / Oracle / 达梦 / DB2 只接受 schema.table
        for d in [
            dialect_for_product("PostgreSQL"),
            dialect_for_product("openGauss"),
            dialect_for_product("Oracle"),
            dialect_for_product("DM DBMS"),
            dialect_for_db_type("南大通用 GBase 8s"),
        ] {
            assert!(!d.qualifies_with_catalog(), "{d:?}");
            assert!(!d.schema_duplicates_catalog(), "{d:?}");
        }
        // MySQL 系列把库同时暴露成 catalog 与 schema，只能取一段
        for d in [
            dialect_for_product("MySQL"),
            dialect_for_product("OceanBase"),
            dialect_for_product("ClickHouse"),
        ] {
            assert!(d.qualifies_with_catalog(), "{d:?}");
            assert!(d.schema_duplicates_catalog(), "{d:?}");
        }
        // SQL Server / H2 / 未知驱动保留三段式
        for d in [
            dialect_for_product("Microsoft SQL Server"),
            dialect_for_product("H2"),
            dialect_for_product("Unknown DB"),
        ] {
            assert!(d.qualifies_with_catalog(), "{d:?}");
            assert!(!d.schema_duplicates_catalog(), "{d:?}");
        }
    }
}
