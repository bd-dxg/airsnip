// SPDX-License-Identifier: GPL-3.0-only
//! 工具栏色块配置的兼容反序列化（EDT-19）：旧格式是 5 个纯色，新格式是 2 个。

use serde::Deserialize;

/// 默认纯色块（红 / 橙黄）。
pub fn default_swatches() -> [[u8; 4]; crate::editor::SOLID_COUNT] {
    crate::editor::DEFAULT_COLORS
}

/// 兼容旧配置：旧格式是 5 个纯色，新格式是 2 个（EDT-19）。
pub fn de_swatches<'de, D>(d: D) -> Result<[[u8; 4]; crate::editor::SOLID_COUNT], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Vec<[u8; 4]> = Vec::deserialize(d)?;
    Ok(migrate_swatches(raw))
}

/// 纯色块迁移：旧 5 项（白 / 红 / 橙 / 绿 / 蓝）取第 2、3 项（红 / 橙黄），
/// 新格式原样取两项；样本不足时用默认值。
fn migrate_swatches(raw: Vec<[u8; 4]>) -> [[u8; 4]; crate::editor::SOLID_COUNT] {
    match raw.len() {
        2 => [raw[0], raw[1]],
        n if n >= 3 => [raw[1], raw[2]],
        _ => crate::editor::DEFAULT_COLORS,
    }
}
