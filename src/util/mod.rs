//! 通用的 SQL 文本处理、DDL 生成与 IO 辅助。
//!
//! - `sql_text`：关键字识别、只读 / 危险语句判断、语句拆分与格式化
//! - `ddl`：标识符与字面量转义、列定义、建表 / 改表 SQL 生成
//! - `io`：CSV 转义与导出、打开外部链接

mod ddl;
pub mod external_connections;
mod io;
mod sql_text;
pub mod sql_library;
#[cfg(test)]
mod tests;

pub use ddl::*;
pub use io::*;
pub use sql_text::*;


