//! UI 流程测试的共享脚手架：隔离配置目录、离屏渲染与常用交互动作。
#![allow(dead_code, unused_imports)]

pub use std::collections::HashSet;
pub use std::path::PathBuf;

pub use cpui::accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId};
pub use cpui::{Context, Offscreen, Theme};
pub use rustdb_workbench::app::{DriverStatus, Workbench};
pub use rustdb_workbench::bridge::protocol::{
    ColumnInfo, ColumnMeta, DriverInfo, ErColumn, ErRelation, ErTable, QueryResult, ResultSetBlock,
    TableStat,
};
pub use rustdb_workbench::config::ConnectionProfile;
pub use rustdb_workbench::model::{
    ColumnEditMode, ColumnEditor, DataTab, DbNode, ErDiagramTab, NodeKind, SourceTab, SqlTab,
    StructureTab, Tab, TabKind,
};

// env vars are process-global, so isolate config dirs serially across tests.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Isolated {
    dir: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Isolated {
    pub fn new(tag: &'static str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rustdb-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", &dir);
        }
        #[cfg(windows)]
        unsafe {
            std::env::set_var("APPDATA", &dir);
        }
        Self { dir, _guard: guard }
    }
}
impl Drop for Isolated {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            std::env::remove_var("XDG_CONFIG_HOME");
        }
        #[cfg(windows)]
        unsafe {
            std::env::remove_var("APPDATA");
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn render(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench) {
    ctx.frame(target, wb);
    ctx.frame(target, wb);
}

pub fn click(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, id: NodeId) -> bool {
    let ok = ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    });
    render(ctx, target, wb);
    ok
}

pub fn pointer_click(
    ctx: &mut Context,
    target: &mut Offscreen,
    wb: &mut Workbench,
    x: f32,
    y: f32,
) {
    ctx.input.pointer = Some((x, y));
    ctx.input.pressed = true;
    ctx.frame(target, wb);
    ctx.input.pressed = false;
    ctx.input.released = true;
    ctx.frame(target, wb);
    ctx.input.released = false;
}

pub fn set_value(
    ctx: &mut Context,
    target: &mut Offscreen,
    wb: &mut Workbench,
    id: NodeId,
    value: &str,
) -> bool {
    let ok = ctx.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::Value(value.to_string().into())),
    });
    render(ctx, target, wb);
    ok
}

pub fn node_ids(ctx: &Context, label: &str, role: Option<Role>) -> Vec<NodeId> {
    ctx.accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| {
            let text = n.label();
            text == Some(label) && role.map(|r| n.role() == r).unwrap_or(true)
        })
        .map(|(id, _)| id)
        .collect()
}

pub fn click_label(
    ctx: &mut Context,
    target: &mut Offscreen,
    wb: &mut Workbench,
    label: &str,
    role: Option<Role>,
) -> bool {
    let Some(id) = node_ids(ctx, label, role).into_iter().next() else {
        panic!("widget not found: {label:?} role={role:?}");
    };
    click(ctx, target, wb, id)
}

pub fn colors_in_main(target: &Offscreen) -> usize {
    let snap = target.snapshot();
    let width = snap.width as usize;
    let mut colors = HashSet::new();
    for y in (140..700).step_by(12) {
        for x in (340..1240).step_by(12) {
            if let Some(&p) = snap.pixels.get(y * width + x) {
                colors.insert(p);
            }
        }
    }
    colors.len()
}

pub fn text_inputs(ctx: &Context) -> Vec<NodeId> {
    ctx.accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::TextInput)
        .map(|(id, _)| id)
        .collect()
}

/// 无障碍节点在离屏画布中的矩形范围（取整像素）。
pub fn node_bounds(ctx: &Context, id: NodeId) -> Option<(usize, usize, usize, usize)> {
    ctx.accessibility()
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .and_then(|(_, n)| n.bounds())
        .map(|b| {
            (
                b.x0.max(0.0) as usize,
                b.y0.max(0.0) as usize,
                b.x1.ceil().max(0.0) as usize,
                b.y1.ceil().max(0.0) as usize,
            )
        })
}

/// 统计离屏渲染中指定区域里接近目标 RGB 的像素数，用于验证图标确实被绘制。
pub fn count_pixels_near(
    target: &Offscreen,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    (r, g, b): (u8, u8, u8),
    tol: i32,
) -> usize {
    let snap = target.snapshot();
    let width = snap.width as usize;
    let height = snap.height as usize;
    let mut count = 0;
    for y in y0.min(height)..y1.min(height) {
        for x in x0.min(width)..x1.min(width) {
            let Some(&p) = snap.pixels.get(y * width + x) else {
                continue;
            };
            // Offscreen snapshot packs pixels as 0xAARRGGBB; little-endian bytes are B, G, R, A.
            let [pb, pg, pr, _] = p.to_le_bytes();
            if (pr as i32 - r as i32).abs() <= tol
                && (pg as i32 - g as i32).abs() <= tol
                && (pb as i32 - b as i32).abs() <= tol
            {
                count += 1;
            }
        }
    }
    count
}
