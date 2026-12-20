use super::*;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "BatteryHubRust";
fn startup() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>(NAME))
        .is_ok()
}
fn toggle_startup() -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if startup() {
        key.delete_value(NAME)
    } else {
        key.set_value(
            NAME,
            &format!("\"{}\" --tray", std::env::current_exe()?.display()),
        )
    }
}
struct Menu(HMENU);
impl Menu {
    fn new() -> Self {
        Self(unsafe { CreatePopupMenu() })
    }
    fn item(&self, id: usize, s: &str, checked: bool) {
        let flags = if checked { MF_CHECKED } else { 0 } | if id == 0 { MF_GRAYED } else { 0 };
        unsafe {
            AppendMenuW(self.0, flags, id, wide(&s.replace('&', "&&")).as_ptr());
        }
    }
    fn sep(&self) {
        unsafe {
            AppendMenuW(self.0, MF_SEPARATOR, 0, null());
        }
    }
    fn sub(&self, s: &str, m: Self) {
        unsafe {
            AppendMenuW(self.0, MF_POPUP, m.0 as usize, wide(s).as_ptr());
        }
    }
    fn show(self, owner: HWND) -> usize {
        unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(owner);
            let choice = TrackPopupMenu(
                self.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                owner,
                null(),
            );
            DestroyMenu(self.0);
            PostMessageW(owner, WM_NULL, 0, 0);
            choice as usize
        }
    }
}

impl App {
    pub(super) fn bind_keys(&self) {
        unsafe {
            for (id, key) in [(1, b'M'), (2, b'H'), (3, b'V')] {
                UnregisterHotKey(self.window, id);
                if self.settings().hotkeys
                    && !self.monitor.demo
                    && RegisterHotKey(
                        self.window,
                        id,
                        MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                        key as u32,
                    ) == 0
                {
                    self.notify(
                        "BatteryHub",
                        &format!(
                            "{} Ctrl+Alt+Shift+{}",
                            self.t("快捷键冲突", "Hotkey unavailable"),
                            key as char
                        ),
                    );
                }
            }
        }
    }
    pub(super) fn hotkey(&mut self, id: usize) {
        if self.monitor.demo {
            return;
        }
        if id == 3 {
            self.action(Action::Mixer);
            show(self.window);
            return;
        }
        let key = if id == 1 { "mic" } else { "master" };
        if crate::audio::toggle_mute(key) {
            let muted = if id == 1 {
                crate::audio::mic_muted()
            } else {
                crate::audio::sessions().first().map(|s| s.muted)
            };
            self.notify(
                if id == 1 {
                    self.t("麦克风", "Microphone")
                } else {
                    self.t("系统音量", "Playback")
                },
                if muted == Some(true) {
                    self.t("已静音", "Muted")
                } else {
                    self.t("已取消静音", "Unmuted")
                },
            );
        }
    }
    fn thresholds(&self, value: Option<i32>, local: bool) -> Menu {
        let sub = Menu::new();
        if local {
            sub.item(90, self.t("使用全局设置", "Use default"), value.is_none())
        }
        sub.item(100, self.t("关闭", "Off"), value == Some(0));
        for v in (5..=40).step_by(5) {
            sub.item(100 + v, &format!("{v}%"), value == Some(v as i32))
        }
        sub
    }
    fn import_history(&mut self, key: &str) {
        let sources = match batteryhub::legacy::sources(Utc::now().timestamp()) {
            Ok(sources) if !sources.is_empty() => sources,
            Ok(_) => {
                message(
                    self.window,
                    self.t(
                        "没有找到原版最近 30 天的电量记录。",
                        "No original history in the last 30 days.",
                    ),
                    MB_ICONINFORMATION,
                );
                return;
            }
            Err(e) => {
                message(self.window, &e, MB_ICONERROR);
                return;
            }
        };
        let menu = Menu::new();
        menu.item(
            0,
            self.t("选择原版设备记录", "Select previous device"),
            false,
        );
        for (i, s) in sources.iter().take(256).enumerate() {
            menu.item(
                i + 1,
                &format!(
                    "{}   ·   {}%   ·   {} {}",
                    s.key,
                    s.last_percent,
                    s.count,
                    self.t("条", "samples")
                ),
                false,
            );
        }
        let id = menu.show(self.window);
        let Some(old) = sources.get(id.wrapping_sub(1)) else {
            return;
        };
        let target = self
            .monitor
            .devices
            .iter()
            .find(|d| d.key == key)
            .map_or(key, |d| self.settings().name(d));
        let question = format!(
            "{}\n\n{}  →  {}",
            self.t(
                "将历史记录合并到此设备？",
                "Merge history into this device?"
            ),
            old.key,
            target
        );
        if message(
            self.window,
            &question,
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) != IDYES
        {
            return;
        }
        match self.monitor.import(&old.key, key) {
            Ok(n) => {
                message(
                    self.window,
                    &format!("{}  {n}", self.t("新增记录数", "Samples added")),
                    MB_ICONINFORMATION,
                );
            }
            Err(e) => {
                message(self.window, &e, MB_ICONERROR);
            }
        }
    }
    fn device_menu(&self, d: &Device) -> Menu {
        let t = |a, b| self.t(a, b);
        let menu = Menu::new();
        let pref = self.settings().pref(&d.key);
        menu.item(
            0,
            &format!("{}    {}", self.settings().name(d), d.display_level()),
            false,
        );
        menu.sep();
        menu.item(1, t("查看电量历史", "Battery history"), false);
        menu.item(
            2,
            t("显示在任务栏和托盘", "Show on taskbar and tray"),
            !pref.hidden,
        );
        menu.item(3, t("重命名…", "Rename…"), false);
        if !pref.alias.is_empty() {
            menu.item(4, t("恢复原名", "Reset name"), false)
        }
        menu.item(5, t("置于首位", "Move to front"), false);
        menu.sub(
            t("低电量提醒", "Low battery"),
            self.thresholds(pref.threshold, true),
        );
        let sub = Menu::new();
        sub.item(200, t("关闭", "Off"), pref.charge_limit == 0);
        for v in [60, 70, 80, 85, 90, 95] {
            sub.item(200 + v, &format!("{v}%"), pref.charge_limit == v as i32)
        }
        menu.sub(t("充电上限提醒", "Charge target alert"), sub);
        if d.kind == "gamepad" && d.key.starts_with("bt:{") {
            menu.item(
                9,
                t("空闲时保持连接", "Keep connected when idle"),
                pref.keep_connected,
            );
        }
        let choices = batteryhub::headset::choices(&d.key);
        if !choices.is_empty() {
            let commands = Menu::new();
            for (i, choice) in choices.iter().enumerate() {
                let label = match choice.setting {
                    "lights" => t("灯光", "Lights"),
                    "voice" => t("语音提示", "Voice prompts"),
                    "sidetone" => t("侧音", "Sidetone"),
                    "eq" => t("均衡器预设", "Equalizer preset"),
                    _ => t("空闲关机时间（分钟）", "Auto-off (min)"),
                };
                let value = match (choice.setting, choice.value) {
                    ("voice" | "lights", 1) => t("开启", "On").to_string(),
                    ("voice" | "lights", 0) => t("关闭", "Off").to_string(),
                    _ => choice.value.to_string(),
                };
                commands.item(500 + i, &format!("{label}   {value}"), false);
            }
            menu.sub(t("耳机设置", "Headset settings"), commands);
        }
        if !self.monitor.demo {
            menu.item(
                27,
                t("从原版导入电量历史…", "Import original history…"),
                false,
            )
        }
        menu.item(6, t("清空此设备历史…", "Clear history…"), false);
        menu.sep();
        menu.item(7, t("全部设置…", "All settings…"), false);
        menu.item(8, t("退出 BatteryHub", "Exit BatteryHub"), false);
        menu
    }
    fn settings_menu(&self) -> Menu {
        let s = self.settings();
        let t = |a, b| self.t(a, b);
        let menu = Menu::new();
        menu.item(1, t("设备概览", "Dashboard"), false);
        menu.item(2, t("立即刷新", "Refresh now"), false);
        let devices = Menu::new();
        for (i, d) in self.monitor.devices.iter().enumerate() {
            devices.item(
                1000 + i,
                &format!("{}   {}", s.name(d), d.display_level()),
                !s.pref(&d.key).hidden,
            );
        }
        if self.monitor.devices.is_empty() {
            devices.item(0, t("未发现设备", "No devices"), false)
        }
        menu.sub(t("管理设备", "Manage devices"), devices);
        let poll = Menu::new();
        for i in [10usize, 30, 60, 120, 300, 600, 900, 1800, 3600] {
            let unit = if i < 60 {
                t("秒", "sec")
            } else {
                t("分钟", "min")
            };
            poll.item(
                5000 + i,
                &format!("{} {unit}", if i < 60 { i } else { i / 60 }),
                s.interval == i as u64,
            )
        }
        menu.sub(t("检测频率", "Check battery every"), poll);
        menu.sep();
        let display = Menu::new();
        for (i, (cn, en)) in [
            ("图标与百分比", "Icon and percentage"),
            ("紧凑百分比", "Compact percentage"),
            ("紧凑进度条", "Compact bar"),
            ("电量环", "Ring"),
            ("仅托盘数字", "Tray percentage"),
            ("仅托盘图标", "Tray device icon"),
        ]
        .iter()
        .enumerate()
        {
            display.item(40 + i, t(cn, en), s.style as usize == i);
        }
        display.sep();
        display.item(4, t("桌面悬浮", "Float on desktop"), s.floating);
        display.item(28, t("在所有任务栏显示", "All taskbars"), s.all_monitors);
        display.item(29, t("锁定位置", "Lock position"), s.lock_position);
        display.item(5, t("重置位置", "Reset position"), false);
        display.item(6, t("品牌配色", "Brand colors"), s.brand);
        display.item(
            7,
            t("显示已断开设备", "Show disconnected devices"),
            s.offline,
        );
        menu.sub(t("显示方式", "Display"), display);
        let appearance = Menu::new();
        for (id, label, value) in [
            (10, t("跟随系统", "System"), None),
            (11, t("浅色", "Light"), Some(false)),
            (12, t("深色", "Dark"), Some(true)),
        ] {
            appearance.item(id, label, s.dark == value)
        }
        menu.sub(t("主题", "Theme"), appearance);
        let lang = Menu::new();
        lang.item(13, t("跟随系统", "System"), s.language.is_none());
        for (i, &(code, label)) in batteryhub::localize::languages().iter().enumerate() {
            lang.item(650 + i, label, s.language.as_deref() == Some(code));
        }
        menu.sub("语言 / Language", lang);
        let alerts = Menu::new();
        alerts.sub(
            t("默认低电量阈值", "Default threshold"),
            self.thresholds(Some(s.threshold), false),
        );
        alerts.item(
            16,
            t("在 10% 和 5% 再次提醒", "Warn again at 10% and 5%"),
            s.tiers,
        );
        alerts.item(17, t("充满时提醒", "Notify when fully charged"), s.full);
        alerts.item(
            18,
            t("所有设备使用默认阈值", "Use default for all devices"),
            false,
        );
        menu.sub(t("通知", "Notifications"), alerts);
        menu.item(19, t("记录电量历史", "Record battery history"), s.record);
        menu.item(20, t("清空所有历史…", "Clear all history…"), false);
        if !self.monitor.demo {
            menu.sep();
            menu.item(21, t("显示正在播放", "Show now playing"), s.media);
            menu.item(22, t("应用音量…", "App volumes…"), false);
            menu.item(
                23,
                t(
                    "启用快捷键  Ctrl+Alt+Shift+M / H / V",
                    "Hotkeys  Ctrl+Alt+Shift+M / H / V",
                ),
                s.hotkeys,
            );
            let idle = Menu::new();
            idle.item(300, t("关闭", "Off"), s.idle_minutes == 0);
            for mins in [10, 15, 30, 60] {
                idle.item(
                    300 + mins,
                    &format!("{} {}", mins, t("分钟", "min")),
                    s.idle_minutes == mins as u32,
                )
            }
            menu.sub(
                t("断开空闲蓝牙手柄", "Disconnect idle Bluetooth controllers"),
                idle,
            );
            menu.item(24, t("开机启动", "Start with Windows"), startup());
            menu.item(25, t("查看本地诊断报告", "Local diagnostics"), false);
            menu.item(26, t("打开数据文件夹", "Open data folder"), false);
        }
        menu.sep();
        menu.item(8, t("退出 BatteryHub", "Exit BatteryHub"), false);
        menu
    }
    pub(super) fn menu(&mut self, index: Option<usize>) {
        let root = if let Some(d) = index.and_then(|i| self.monitor.devices.get(i)) {
            self.device_menu(d)
        } else {
            self.settings_menu()
        };
        let owner = self.window;
        let id = root.show(owner);
        if id == 0 {
            return;
        }
        if id == 8 {
            unsafe {
                PostMessageW(self.window, EXIT, 0, 0);
            }
            return;
        }
        if let Some(i) = index {
            let Some(d) = self.monitor.devices.get(i) else {
                return;
            };
            let key = d.key.clone();
            let order = self
                .monitor
                .settings
                .devices
                .values()
                .map(|p| p.order)
                .min()
                .unwrap_or(0)
                .saturating_sub(1);
            let pref = self.monitor.settings.edit(&key);
            match id {
                1 => self.action(Action::Select(i)),
                2 => pref.hidden = !pref.hidden,
                3 => {
                    self.action(Action::Select(i));
                    self.action(Action::Rename)
                }
                4 => pref.alias.clear(),
                5 => pref.order = order,
                6 => {
                    self.selected = key;
                    self.clear(false)
                }
                7 => self.menu(None),
                9 => pref.keep_connected = !pref.keep_connected,
                27 => self.import_history(&key),
                500..=599 => {
                    if let Some(choice) = batteryhub::headset::choices(&key).get(id - 500)
                        && !self.monitor.demo
                    {
                        let setting = choice.setting;
                        let value = choice.value;
                        let hwnd = self.window as usize;
                        thread::spawn(move || {
                            if let Err(e) = batteryhub::headset::apply(&key, setting, value) {
                                message(null_mut(), &e, MB_ICONERROR);
                            }
                            unsafe {
                                PostMessageW(hwnd as HWND, REFRESH, 0, 0);
                            }
                        });
                    }
                }
                90 => pref.threshold = None,
                100..=140 => pref.threshold = Some((id - 100) as i32),
                200..=295 => pref.charge_limit = (id - 200) as i32,
                _ => {}
            }
        } else {
            let s = &mut self.monitor.settings;
            match id {
                1 => {
                    self.page = Action::Details;
                    show(self.window)
                }
                2 => self.refresh(),
                4 => {
                    s.floating = !s.floating;
                    s.position = None
                }
                5 => {
                    s.floating = false;
                    s.position = None
                }
                28 => s.all_monitors = !s.all_monitors,
                29 => s.lock_position = !s.lock_position,
                6 => s.brand = !s.brand,
                7 => s.offline = !s.offline,
                10..=12 => {
                    s.dark = match id {
                        11 => Some(false),
                        12 => Some(true),
                        _ => None,
                    }
                }
                13 => s.language = None,
                650..=749 => {
                    s.language = batteryhub::localize::languages()
                        .get(id - 650)
                        .map(|(code, _)| code.to_string())
                }
                16 => s.tiers = !s.tiers,
                17 => s.full = !s.full,
                18 => s.devices.values_mut().for_each(|p| p.threshold = None),
                19 => s.record = !s.record,
                20 => self.clear(true),
                21 => {
                    s.media = !s.media;
                    self.audio.updated = None;
                    self.check_audio()
                }
                22 => {
                    show(self.window);
                    self.action(Action::Mixer)
                }
                23 => {
                    s.hotkeys = !s.hotkeys;
                    self.bind_keys()
                }
                24 => {
                    if let Err(e) = toggle_startup() {
                        message(self.window, &e.to_string(), MB_ICONERROR);
                    }
                }
                25 => self.action(Action::Report),
                26 => {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(data_dir())
                        .spawn();
                }
                40..=45 => {
                    s.style = (id - 40) as u8;
                    s.strip = id < 44
                }
                100..=140 => s.threshold = (id - 100) as i32,
                300..=360 => s.idle_minutes = (id - 300) as u32,
                1000..=4999 => self.menu(Some(id - 1000)),
                5000..=8600 => {
                    s.interval = (id - 5000) as u64;
                    self.next = Instant::now()
                }
                _ => {}
            }
        }
        self.changed();
    }
}
