use super::*;
use batteryhub::history::Summary;
use draw::*;

fn timestamp(time: i64, fmt: &str) -> String {
    chrono::DateTime::from_timestamp(time, 0)
        .map(|t| t.with_timezone(&Local).format(fmt).to_string())
        .unwrap_or_default()
}

impl App {
    fn status(&self, d: &Device) -> &'static str {
        if !d.connected {
            self.t("已断开", "Offline")
        } else if d.asleep {
            self.t("休眠 · 上次读数", "Asleep · cached")
        } else if d.charging && d.percent == 100 {
            self.t("已充满", "Full")
        } else if d.charging {
            self.t("充电中", "Charging")
        } else if d.percent < 0 {
            self.t("无读数", "Unknown")
        } else if d.percent <= 20 {
            self.t("低电量", "Low")
        } else {
            self.t("已连接", "Connected")
        }
    }
    pub(super) fn dashboard(&self, c: &mut Canvas) {
        let p = c.palette;
        let t = |zh, en| self.t(zh, en);
        let m = &self.monitor;
        c.round(22, 20, 36, 36, 11, BLUE);
        c.glyph([22, 20, 36, 36], "\u{e945}", 24, WHITE);
        c.text([69, 16, 178, 42], "BatteryHub", 23, true, p.ink, LEFT);
        if m.demo {
            c.round(225, 25, 82, 25, 8, p.tint);
            c.text(
                [225, 25, 82, 25],
                t("演示数据", "Demo"),
                12,
                true,
                p.accent,
                CENTER,
            );
        }
        let updated = if self.poll.is_some() {
            t("正在检测设备…", "Checking devices…").to_string()
        } else if m.updated == 0 {
            String::new()
        } else {
            format!(
                "{}  {}",
                t("更新于", "Updated"),
                timestamp(m.updated, "%H:%M:%S")
            )
        };
        c.text([318, 19, 277, 38], &updated, 13, false, p.muted, RIGHT);
        c.button(
            [613, 20, 98, 36],
            t("刷新", "Refresh"),
            true,
            Action::Refresh,
        );
        c.button(
            [721, 20, 98, 36],
            t("设置", "Settings"),
            false,
            Action::Settings,
        );
        c.round(20, 76, 256, 440, 15, p.panel);
        c.text(
            [39, 88, 146, 30],
            t("我的设备", "My devices"),
            16,
            true,
            p.ink,
            LEFT,
        );
        let count = m.devices.iter().filter(|d| d.connected).count();
        c.text(
            [181, 88, 75, 30],
            &format!("{count} {}", t("在线", "online")),
            12,
            false,
            p.muted,
            RIGHT,
        );
        if m.devices.is_empty() {
            c.glyph([36, 199, 224, 54], "\u{e7f4}", 32, p.muted);
            c.text(
                [35, 260, 226, 30],
                if self.poll.is_some() {
                    t("正在查找设备", "Scanning…")
                } else {
                    t("未发现可读取的设备", "No devices found")
                },
                14,
                true,
                p.ink,
                CENTER,
            );
            if !m.demo {
                c.button(
                    [75, 309, 142, 34],
                    t("查看诊断报告", "Diagnostics"),
                    false,
                    Action::Report,
                )
            }
        }
        let offset = self.offset.min(m.devices.len().saturating_sub(5));
        for (i, d) in m.devices.iter().enumerate().skip(offset).take(5) {
            let y = 130 + (i - offset) as i32 * 68;
            let active = self.current().is_some_and(|x| x.key == d.key)
                && !matches!(self.page, Action::Mixer | Action::Compare);
            let hover = c.hit([31, y, 234, 62], Action::Select(i));
            if active || hover {
                c.round(31, y, 234, 62, 10, if active { p.tint } else { p.soft })
            }
            let color = p.charge(d, self.settings());
            c.glyph(
                [38, y + 8, 35, 33],
                symbol(d),
                21,
                if active { p.accent } else { p.muted },
            );
            c.text(
                [73, y + 5, 140, 26],
                self.settings().name(d),
                13,
                true,
                if active { p.accent } else { p.ink },
                LEFT,
            );
            c.text(
                [211, y + 5, 45, 26],
                &d.display_level().replace("⚡ ", "").replace("✓ ", ""),
                13,
                true,
                color,
                RIGHT,
            );
            let hidden = self.settings().pref(&d.key).hidden;
            c.text(
                [73, y + 27, 180, 23],
                if hidden {
                    t("已隐藏", "Hidden")
                } else {
                    self.status(d)
                },
                12,
                false,
                p.muted,
                LEFT,
            );
            c.round(73, y + 51, 180, 3, 2, p.border);
            c.round(73, y + 51, 180 * d.percent.max(0) / 100, 3, 2, color);
        }
        if m.devices.len() > 5 {
            c.button([34, 478, 52, 26], "▲", false, Action::Scroll(-1));
            c.text(
                [90, 478, 112, 26],
                &format!("{} – {} / {}", offset + 1, offset + 5, m.devices.len()),
                12,
                false,
                p.muted,
                CENTER,
            );
            c.button([210, 478, 52, 26], "▼", false, Action::Scroll(1));
        }
        c.round(290, 76, 530, 440, 15, p.panel);
        if self.page == Action::Catalog {
            self.catalog(c)
        } else if self.page == Action::Mixer {
            self.mixer(c)
        } else if self.page == Action::Compare {
            self.compare(c, offset)
        } else if let Some(d) = self.current() {
            self.details(c, d)
        } else {
            c.glyph([310, 185, 490, 60], "\u{e945}", 42, p.accent);
            c.text(
                [310, 254, 490, 32],
                t("等待外设上报电量", "Waiting for a battery reading"),
                18,
                true,
                p.ink,
                CENTER,
            );
            c.text(
                [310, 293, 490, 32],
                t(
                    "唤醒鼠标或键盘，确认接收器或蓝牙已连接后刷新。",
                    "Wake your device, check the connection and refresh.",
                ),
                13,
                false,
                p.muted,
                CENTER,
            );
        }
        let tabs = [
            (Action::Details, t("电量趋势", "History")),
            (Action::Sessions, t("充电记录", "Charging")),
            (Action::Health, t("电池详情", "Health")),
            (Action::Compare, t("设备对比", "Compare")),
            (Action::Mixer, t("应用音量", "Mixer")),
        ];
        for (i, (a, label)) in tabs.into_iter().enumerate() {
            if a == Action::Mixer && m.demo {
                continue;
            }
            let x = 20 + 92 * i as i32;
            let hovered = c.hit([x, 523, 88, 30], a);
            if self.page == a || hovered {
                c.round(x, 523, 88, 30, 8, p.tint)
            }
            c.text(
                [x, 523, 88, 30],
                label,
                13,
                self.page == a,
                if self.page == a { p.accent } else { p.muted },
                CENTER,
            );
        }
        let footer = if let Some(e) = &m.error {
            e.as_str()
        } else if !m.settings.record {
            t("历史记录已暂停", "Recording paused")
        } else {
            t(
                "关闭窗口后继续在托盘运行",
                "Closing the window keeps monitoring in the tray",
            )
        };
        c.text(
            [485, 522, 332, 32],
            footer,
            12,
            false,
            if m.error.is_some() { p.danger } else { p.muted },
            RIGHT,
        );
    }

    fn details(&self, c: &mut Canvas, d: &Device) {
        let p = c.palette;
        let t = |a, b| self.t(a, b);
        let now = if self.monitor.demo {
            self.monitor.updated
        } else {
            Utc::now().timestamp()
        };
        let summary = self.monitor.history.summary(d, now, self.days);
        if self.edit.is_null() {
            c.text(
                [314, 94, 371, 36],
                self.settings().name(d),
                20,
                true,
                p.ink,
                LEFT,
            );
            c.button(
                [691, 96, 106, 32],
                t("设备设置", "Device"),
                false,
                Action::Options,
            );
        } else {
            c.button([641, 97, 72, 34], t("保存", "Save"), true, Action::Save);
            c.button(
                [723, 97, 74, 34],
                t("取消", "Cancel"),
                false,
                Action::Cancel,
            );
        }
        let voltage = if d.millivolts > 0 {
            format!("   ·   {} mV", d.millivolts)
        } else {
            String::new()
        };
        let link = if self.locale == "zh-CN" && d.via == "2.4 GHz receiver" {
            "2.4 GHz 接收器"
        } else {
            &d.via
        };
        c.text(
            [315, 134, 480, 24],
            &format!("{}   ·   {}{}", link, self.status(d), voltage),
            13,
            false,
            p.muted,
            LEFT,
        );
        let color = p.charge(d, self.settings());
        let level = d.display_level().replace("⚡ ", "").replace("✓ ", "");
        c.text(
            [312, 158, 180, 62],
            &level,
            if level.len() > 6 { 28 } else { 40 },
            true,
            color,
            LEFT,
        );
        let target = self
            .settings()
            .pref(&d.key)
            .threshold
            .unwrap_or(self.settings().threshold);
        let extra = if !d.detail.is_empty() {
            d.detail.clone()
        } else if let Some(mins) = summary.minutes_to_full {
            format!("{} {mins} min", t("预计充满还需", "Until full"))
        } else if let Some(hours) = summary.remaining_hours {
            format!("{} {hours:.1} h", t("预计可用", "Estimated remaining"))
        } else if target > 0 {
            format!("{}  {target}%", t("低电量提醒", "Low battery alert"))
        } else {
            t("低电量提醒已关闭", "Low battery alerts off").to_string()
        };
        c.text([455, 170, 340, 36], &extra, 13, false, p.muted, RIGHT);
        c.round(315, 223, 480, 7, 4, p.soft);
        c.round(315, 223, 480 * d.percent.max(0) / 100, 7, 4, color);
        if self.page == Action::Health {
            self.health(c, d, &summary);
            return;
        }
        c.text(
            [315, 245, 180, 32],
            if self.page == Action::Sessions {
                t("充电记录", "Charging sessions")
            } else {
                t("电量趋势", "Battery history")
            },
            16,
            true,
            p.ink,
            LEFT,
        );
        for (i, (days, txt)) in [
            (1, t("24 小时", "24h")),
            (7, t("7 天", "7d")),
            (30, t("30 天", "30d")),
        ]
        .iter()
        .enumerate()
        {
            c.button(
                [568 + i as i32 * 78, 246, 71, 30],
                txt,
                self.days == *days,
                Action::Days(*days),
            )
        }
        if self.page == Action::Sessions {
            if summary.sessions.is_empty() {
                c.text(
                    [315, 338, 480, 52],
                    t(
                        "这段时间内没有充电记录",
                        "No charging sessions in this period",
                    ),
                    14,
                    false,
                    p.muted,
                    CENTER,
                )
            }
            for (i, s) in summary.sessions.iter().take(5).enumerate() {
                let y = 293 + i as i32 * 39;
                c.text(
                    [315, y, 152, 36],
                    &timestamp(s.start, "%m/%d  %H:%M"),
                    13,
                    false,
                    p.muted,
                    LEFT,
                );
                c.text(
                    [471, y, 140, 36],
                    &format!("{}%  →  {}%", s.from, s.to),
                    14,
                    true,
                    p.ink,
                    LEFT,
                );
                c.text(
                    [610, y, 88, 36],
                    &format!("{} min", (s.end - s.start).max(0) / 60),
                    12,
                    false,
                    p.muted,
                    RIGHT,
                );
                c.text(
                    [700, y, 95, 36],
                    if s.active {
                        t("充电中", "Charging")
                    } else if s.completed {
                        t("已充满", "Full")
                    } else {
                        t("已结束", "Ended")
                    },
                    12,
                    false,
                    p.ok,
                    RIGHT,
                );
            }
        } else {
            self.chart(c, &summary, now)
        }
    }
    fn health(&self, c: &mut Canvas, d: &Device, s: &Summary) {
        let p = c.palette;
        let t = |cn, en| self.t(cn, en);
        let capacity = |v: u32| {
            if v == 0 {
                "—".to_string()
            } else {
                format!("{v} mWh")
            }
        };
        let last = s.capacity.last();
        let health = d.health().or_else(|| last.map(|c| c.health));
        let stats = [
            (
                t("电池健康度", "Battery health"),
                health.map_or_else(
                    || t("设备未上报", "Not reported").into(),
                    |x| {
                        if d.health().is_none() {
                            format!("~{x}%")
                        } else if let Some(first) = s.capacity.first().filter(|v| v.health != x) {
                            format!("{x}%  ({:+})", x as i32 - first.health as i32)
                        } else {
                            format!("{x}%")
                        }
                    },
                ),
            ),
            (
                t("设计容量", "Design capacity"),
                capacity(if d.design_mwh > 0 {
                    d.design_mwh
                } else {
                    last.map_or(0, |v| v.design)
                }),
            ),
            (
                t("满充容量", "Full capacity"),
                capacity(if d.full_mwh > 0 {
                    d.full_mwh
                } else {
                    last.map_or(0, |v| v.full)
                }),
            ),
        ];
        for (i, (label, text)) in stats.iter().enumerate() {
            let x = 315 + i as i32 * 164;
            c.round(x, 249, 152, 71, 10, p.soft);
            c.text([x + 12, 254, 129, 24], label, 12, false, p.muted, LEFT);
            c.text([x + 12, 278, 129, 32], text, 16, true, p.ink, LEFT);
        }
        if d.batteries.is_empty() {
            let hours = |v: Option<f64>| v.map_or_else(|| "—".into(), |h| format!("{h:.1} h"));
            for (i, (name, value)) in [
                (
                    t("历史满电续航", "Full-charge runtime"),
                    hours(s.full_hours),
                ),
                (
                    t("平均耗电速度", "Average drain"),
                    s.percent_per_hour
                        .map_or_else(|| "—".into(), |v| format!("{v:.2}% / h")),
                ),
                (
                    t("按近期耗电速度预计剩余", "Estimated remaining"),
                    hours(s.remaining_hours),
                ),
                (
                    t("充满还需", "Until full"),
                    s.minutes_to_full
                        .map_or_else(|| "—".into(), |m| format!("{m} min")),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 335 + i as i32 * 40;
                c.text([315, y, 295, 32], name, 14, false, p.muted, LEFT);
                c.text([610, y, 185, 32], &value, 15, true, p.ink, RIGHT);
            }
        } else {
            for (i, b) in d.batteries.iter().take(4).enumerate() {
                let y = 336 + i as i32 * 40;
                let label = match b.name.as_str() {
                    "L" | "Left" => t("左耳", "Left"),
                    "R" | "Right" => t("右耳", "Right"),
                    "Case" => t("充电盒", "Case"),
                    s => s,
                };
                let status = if b.full {
                    "✓ "
                } else if b.charging {
                    "⚡ "
                } else {
                    ""
                };
                let value = if (0..=100).contains(&b.percent) {
                    format!("{status}{}%", b.percent)
                } else {
                    "—".into()
                };
                c.text([315, y, 120, 30], label, 14, true, p.ink, LEFT);
                c.round(448, y + 12, 238, 6, 3, p.soft);
                c.round(
                    448,
                    y + 12,
                    238 * b.percent.clamp(0, 100) / 100,
                    6,
                    3,
                    if b.percent <= 20 { p.danger } else { p.ok },
                );
                c.text([696, y, 99, 30], &value, 15, true, p.ink, RIGHT);
            }
        }
    }
    fn chart(&self, c: &mut Canvas, s: &Summary, now: i64) {
        let t = |a, b| self.t(a, b);
        let p = c.palette;
        let left = 352;
        let width = 434;
        let top = 298;
        let h = 104;
        let since = now - self.days * 86400;
        for k in 0..=2 {
            let y = top + h * k / 2;
            c.text(
                [308, y - 11, 36, 22],
                &format!("{}%", 100 - k * 50),
                11,
                false,
                p.muted,
                RIGHT,
            );
            c.fill(left, y, width, 1, p.border);
        }
        let mut last = None;
        for point in &s.points {
            let x = left + ((point.time - since) * i64::from(width) / (now - since)) as i32;
            let y = top + h - point.percent * h / 100;
            let col = if point.charging { p.ok } else { p.accent };
            if let Some(a) = last
                && !point.gap
            {
                c.line(a, (x, y), 2, col)
            }
            if s.count <= 64 || point.gap || last.is_none() {
                c.round(x - 2, y - 2, 4, 4, 2, col)
            }
            last = Some((x, y))
        }
        if let Some((x, y)) = last {
            c.round(x - 4, y - 4, 8, 8, 4, p.accent)
        }
        if s.count < 2 {
            let empty = if !self.settings().record {
                t("记录已暂停", "Recording paused")
            } else if s.count == 0 {
                t("暂无有效电量样本", "No battery samples yet")
            } else {
                t(
                    "已记录首个样本，等待下一次采样",
                    "First sample saved. Waiting for more data.",
                )
            };
            c.round(398, 333, 340, 34, 8, p.panel);
            c.text([398, 333, 340, 34], empty, 13, false, p.muted, CENTER);
        }
        for i in 0..=4 {
            let time = since + (now - since) * i / 4;
            let label = if i == 4 {
                t("现在", "Now").to_owned()
            } else {
                timestamp(time, if self.days == 1 { "%H:%M" } else { "%m/%d" })
            };
            c.text(
                [left + width * i as i32 / 4 - 26, 410, 52, 20],
                &label,
                11,
                false,
                p.muted,
                CENTER,
            )
        }
        let pct = |value: Option<i32>| value.map_or("—".into(), |x| format!("{x}%"));
        let values = [
            (t("最低", "Min"), pct(s.min)),
            (t("最高", "Max"), pct(s.max)),
            (
                t("变化", "Change"),
                s.change.map_or("—".into(), |v| format!("{v:+}%")),
            ),
            (t("样本数", "Samples"), s.count.to_string()),
        ];
        c.round(314, 446, 482, 54, 10, p.soft);
        for (i, (label, value)) in values.iter().enumerate() {
            let x = 315 + i as i32 * 120;
            if i > 0 {
                c.fill(x, 457, 1, 30, p.border)
            }
            c.text([x, 450, 120, 18], label, 11, false, p.muted, CENTER);
            c.text([x, 468, 120, 26], value, 15, true, p.ink, CENTER);
        }
    }
    fn compare(&self, c: &mut Canvas, offset: usize) {
        let p = c.palette;
        c.text(
            [315, 96, 440, 36],
            self.t("设备对比", "Device comparison"),
            20,
            true,
            p.ink,
            LEFT,
        );
        c.text(
            [315, 142, 210, 24],
            self.t("设备", "Device"),
            13,
            false,
            p.muted,
            LEFT,
        );
        c.text(
            [524, 142, 130, 24],
            self.t("每小时消耗", "Drain / hour"),
            13,
            false,
            p.muted,
            RIGHT,
        );
        c.text(
            [656, 142, 138, 24],
            self.t("历史满电续航", "Full runtime"),
            13,
            false,
            p.muted,
            RIGHT,
        );
        for (i, d) in self.monitor.devices.iter().enumerate().skip(offset).take(5) {
            let y = 178 + (i - offset) as i32 * 55;
            let s = self.monitor.history.summary(d, self.monitor.updated, 7);
            let hover = c.hit([310, y, 490, 54], Action::Select(i));
            if hover {
                c.round(310, y, 490, 54, 8, p.tint)
            }
            c.text(
                [315, y, 210, 52],
                self.settings().name(d),
                14,
                true,
                p.ink,
                LEFT,
            );
            c.text(
                [524, y, 130, 52],
                &s.percent_per_hour
                    .map_or("—".into(), |x| format!("{x:.2}%")),
                14,
                true,
                p.ink,
                RIGHT,
            );
            c.text(
                [656, y, 138, 52],
                &s.full_hours.map_or("—".into(), |x| format!("{x:.1} h")),
                14,
                true,
                p.ink,
                RIGHT,
            );
            c.fill(315, y + 53, 480, 1, p.border);
        }
        c.text(
            [315, 462, 482, 34],
            self.t(
                "样本不足或设备正在充电时，暂不估算续航。",
                "Estimates require a stable discharge history.",
            ),
            12,
            false,
            p.muted,
            LEFT,
        );
    }
    // Keyboard reference adapted from upstream hotkey_model.h (GPL-3.0-or-later).
    pub(super) fn shortcuts(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        let query = self.search.to_lowercase();
        include_str!("../lang/shortcuts.tsv")
            .lines()
            .filter(|line| {
                query
                    .split_whitespace()
                    .all(|q| line.to_lowercase().contains(q))
            })
            .filter_map(|line| {
                let (keys, rest) = line.split_once('\t')?;
                let (description, app) = rest.split_once('\t')?;
                Some((keys, description, app))
            })
            .collect()
    }
    fn catalog(&self, c: &mut Canvas) {
        let p = c.palette;
        let rows = self.shortcuts();
        c.text(
            [314, 89, 364, 34],
            self.t("系统与应用快捷键", "Keyboard shortcuts"),
            18,
            true,
            p.ink,
            LEFT,
        );
        c.button([687, 91, 48, 29], "▲", false, Action::CatalogScroll(-8));
        c.button([746, 91, 48, 29], "▼", false, Action::CatalogScroll(8));
        c.round(314, 129, 480, 32, 7, p.tint);
        c.text(
            [325, 129, 398, 32],
            if self.search.is_empty() {
                self.t(
                    "输入组合键、应用名或英文关键词",
                    "Type a shortcut, app or keyword",
                )
            } else {
                &self.search
            },
            14,
            false,
            p.accent,
            LEFT,
        );
        c.text(
            [720, 129, 60, 32],
            &rows.len().to_string(),
            13,
            true,
            p.muted,
            RIGHT,
        );
        for (i, (keys, description, app)) in rows
            .into_iter()
            .skip(self.search_offset)
            .take(8)
            .enumerate()
        {
            let y = 168 + i as i32 * 42;
            c.text([315, y, 257, 20], keys, 13, true, p.ink, LEFT);
            c.text([588, y, 205, 20], app, 12, true, p.accent, RIGHT);
            c.text(
                [315, y + 19, 480, 20],
                description,
                12,
                false,
                p.muted,
                LEFT,
            );
        }
    }
    fn mixer(&self, c: &mut Canvas) {
        let p = c.palette;
        c.text(
            [315, 96, 440, 36],
            self.t("应用音量", "App volumes"),
            20,
            true,
            p.ink,
            LEFT,
        );
        if self.audio.sessions.is_empty() {
            c.text(
                [315, 243, 482, 36],
                self.t("暂无音频会话", "No audio sessions"),
                14,
                false,
                p.muted,
                CENTER,
            )
        }
        let offset = self
            .audio
            .offset
            .min(self.audio.sessions.len().saturating_sub(7));
        if self.audio.sessions.len() > 7 {
            c.button([667, 96, 56, 32], "▲", false, Action::AudioScroll(-1));
            c.button([737, 96, 56, 32], "▼", false, Action::AudioScroll(1));
        }
        for (i, s) in self.audio.sessions.iter().enumerate().skip(offset).take(7) {
            let y = 151 + (i - offset) as i32 * 49;
            let name = match s.key.as_str() {
                "master" => self.t("主音量", "Master"),
                "system" => self.t("系统声音", "System sounds"),
                _ => &s.name,
            };
            c.text([315, y, 150, 36], name, 14, true, p.ink, LEFT);
            let volume = s.volume.clamp(0, 100);
            c.hit([480, y, 200, 36], Action::Volume(i, volume));
            c.round(480, y + 15, 200, 6, 3, p.border);
            c.round(
                480,
                y + 15,
                volume * 2,
                6,
                3,
                if s.muted { p.muted } else { p.accent },
            );
            c.round(473 + volume * 2, y + 11, 14, 14, 7, p.accent);
            c.text(
                [687, y, 45, 36],
                &format!("{volume}"),
                13,
                true,
                p.ink,
                CENTER,
            );
            c.button(
                [734, y + 1, 65, 34],
                if s.muted {
                    self.t("恢复", "Unmute")
                } else {
                    self.t("静音", "Mute")
                },
                s.muted,
                Action::Mute(i),
            );
        }
    }
}
