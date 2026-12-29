//! 结构标签页：表设计器与字段 / 索引 / 外键 / DDL 展示。
//!
//! - `design`：类型下拉映射与 ALTER 语句生成
//! - `render`：界面渲染

mod design;
pub mod object_dialog;
pub mod objects;
mod render;
#[cfg(test)]
mod tests;

pub(crate) use design::default_type_idx;
pub use design::type_options;
pub use render::render;
