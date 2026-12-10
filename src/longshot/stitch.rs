// SPDX-License-Identifier: GPL-3.0-only
//! 条带拼接（LNG-4）：用「上一帧底部/顶部条带」在「新帧」中做行哈希匹配，求纵向像素偏移，
//! 定位重叠区并去除重复。纯函数、无窗口依赖，便于单测覆盖多种滚动场景。
//!
//! 术语：`offset` > 0 = 内容上移（向下滚动，LNG-2）；< 0 = 内容下移（向上滚动，LNG-10）。
//! 固定页眉/页脚（LNG-5）由调用方跨帧检测后传入，定位时从模板与新增区间中排除。
//!
//! **容错（issue #157 / #196）**：整行一个哈希要求像素完全一致，视口里只要有轮播图 / GIF /
//! 闪烁光标 / 进度条，这些行就整行不匹配；阈值又硬，动画占内容区一成以上就必然定位失败。
//! 现在每行切成 8 段各算哈希，**8 段里有 5 段一致就算这行相同**；计分只数「与上一行不同」
//! 的有信息量行（空白 / 纯色行不灌水）；所有候选位移都算分取最高（平手取更小位移），
//! 不再「第一个达标就停」。
//!
//! 分工：`sig` 行签名、`locate` 位移择优、`fixed` 页眉页脚检测、`sticky` 粘滞列检测。

mod fixed;
mod locate;
mod sig;
mod sticky;

#[cfg(test)]
mod tests;

pub use fixed::fixed_regions;
pub use locate::{Match, Params, locate};
pub use sig::Signs;
pub use sticky::static_columns;
