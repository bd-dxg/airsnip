// SPDX-License-Identifier: GPL-3.0-only
//! 帧推进：定位、固定页眉/页脚检测、粘滞列调度与拼入。

use super::super::stitch::{self, Signs};
use super::{Canvas, FAIL_CHANGED_MIN, Step};

/// 检测粘滞侧栏所需的最小滚动位移（像素）：位移太小时「静止列」与「滚动列」分不开。
const MIN_MASK_SHIFT: u32 = 16;

impl Canvas {
    /// 首次出现真实滚动时：先按「检测出的页眉/页脚」定位，成功才采纳；
    /// 失败则退回不排除固定区域的定位。
    fn locate_first(&mut self, ns: &Signs, h: u32) -> stitch::Match {
        let p = self.params;
        let (t, b) = stitch::fixed_regions(&self.prev_sigs, ns, h, &p);
        // 单边不超过 1/3 屏高：内容大面积同色时不至于把整屏吞成页眉。
        let cap = h / 3;
        if (t > 0 || b > 0) && t <= cap && b <= cap && t + b < h {
            let m = stitch::locate(&self.prev_sigs, ns, h, t, b, &p);
            // 必须是真实位移才采纳；offset==0 多半是动画 / 同色区域导致的误检。
            if m.confident && m.offset != 0 {
                self.adopt_fixed(t, b);
                self.fixed_done = true;
                return m;
            }
        }
        let m = stitch::locate(&self.prev_sigs, ns, h, 0, 0, &p);
        if m.confident && m.offset != 0 {
            self.fixed_done = true;
        }
        m
    }

    /// 把画布（此时只有首帧）顶部 `t` 行、底部 `b` 行划为页眉/页脚。
    fn adopt_fixed(&mut self, t: u32, b: u32) {
        let stride = self.w as usize * 4;
        if t > 0 {
            self.header = self.prev[..t as usize * stride].to_vec();
            self.header_h = t;
            self.rows.remove_top(t);
        }
        if b > 0 {
            self.footer = self.prev[self.prev.len() - b as usize * stride..].to_vec();
            self.footer_h = b;
            self.rows.remove_bottom(b);
        }
        self.content_rows = self.rows.height();
    }

    pub(super) fn push_inner(&mut self, frame: &[u8], h: u32) -> Step {
        let params = self.params;
        self.pushes = self.pushes.wrapping_add(1);
        let ns = Signs::new(frame, self.w, h);
        let m = if self.fixed_done {
            stitch::locate(&self.prev_sigs, &ns, h, self.header_h, self.footer_h, &params)
        } else {
            self.locate_first(&ns, h)
        };
        // 调试：每拍的定位结果、分数分母（有信息量行）与画面变化占比。
        // 文本日志常开（每拍一行、几 KB、不含画面，ADR 0046）；`chg` 同时是
        // 「画面变了却判没动」的判据，所以总得算。
        let chg = self.prev_sigs.changed_ratio(&ns, h);
        super::super::debug::log(&format!(
            "push: offset={} start={} end={} confident={} fixed_top={} fixed_bottom={} info={} changed={:.0}%",
            m.offset,
            m.start,
            m.end,
            m.confident,
            self.header_h,
            self.footer_h,
            self.prev_sigs.info_rows(h),
            chg * 100.0
        ));
        // 每 25 拍的抽样落盘成本高（全屏 PNG 编码几十 ms/张），只在开发者的
        // `AIRSNIP_DEBUG` 下做；异常帧落盘不受影响。
        if super::super::debug::verbose() && self.pushes.is_multiple_of(25) {
            super::super::debug::dump_pair("seq", &self.prev, frame, self.w, h);
        }
        // 画面明显变了却判「没动」：把两帧落盘，区分「页面真没滚」与「抓到的是旧帧」。
        if m.confident && m.offset == 0 && chg > 0.5 {
            super::super::debug::log("still-but-changed: 画面在变但判无位移"); // i18n:keep（日志，ADR 0047）
            super::super::debug::dump_pair("still", &self.prev, frame, self.w, h);
        }
        if !m.confident {
            super::super::debug::dump_pair("failed", &self.prev, frame, self.w, h);
        }
        // 不确定：保持 prev 不变（它必须始终是「最后一次成功拼入的帧」），
        // 用户下一拍继续滚动或动画停在某个状态时还能接上。
        if !m.confident {
            // 画面一直在变却一直定位不上：这不是「用户没滚」，多半是抓到的帧根本不可比
            // （半透明窗口的内容由系统合成，见 docs/longshot-known-issues.md）。
            if chg > FAIL_CHANGED_MIN {
                self.fail_changed_run += 1;
            } else {
                self.fail_changed_run = 0;
            }
            return Step::Failed;
        }
        // 无位移：同样不更新 prev，避免动画把参考帧一点点带偏。
        if m.offset == 0 {
            self.still_run += 1;
            self.fail_changed_run = 0;
            return Step::Still;
        }
        self.still_run = 0;
        self.fail_changed_run = 0;

        // 追加/前置新增内容（m.start/m.end 为全天坐标，已剔除固定区域）。
        let rows = (m.end - m.start) as u32;
        if rows == 0 {
            self.prev = frame.to_vec();
            self.prev_sigs = ns;
            return Step::Still;
        }
        if self.content_rows + rows > self.max_height {
            self.prev = frame.to_vec();
            self.prev_sigs = ns;
            return Step::Limit;
        }
        let prepend = m.offset < 0;
        // 粘滞侧栏（论坛的话题侧栏、时间轴、聊天窗左右栏）：真实滚过一大段后检测一次，
        // 之后拼入的行把那几列用相邻背景填平，否则侧栏会随每一段重复一遍。
        if self.masks.is_empty() && self.mask_tries < 3 && m.offset.unsigned_abs() >= MIN_MASK_SHIFT {
            self.mask_tries += 1;
            self.masks = stitch::static_columns(&self.prev, frame, self.w, h, self.header_h, self.footer_h);
        }
        if prepend {
            self.rows.prepend_masked(frame, m.start, m.end, &self.masks);
        } else {
            self.rows.append_masked(frame, m.start, m.end, &self.masks);
        }
        self.content_rows = self.rows.height();
        self.segments.push((prepend, rows));
        self.prev = frame.to_vec();
        self.prev_sigs = ns;
        Step::Appended { offset: m.offset, rows }
    }
}
