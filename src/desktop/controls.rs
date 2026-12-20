use super::menu::Menu;
use super::*;

fn combo_name(mods: u32, key: u32) -> String {
    if key == 0 {
        return "—".into();
    }
    let mut text = String::new();
    for (mask, s) in [
        (MOD_CONTROL, "Ctrl+"),
        (MOD_ALT, "Alt+"),
        (MOD_SHIFT, "Shift+"),
        (MOD_WIN, "Win+"),
    ] {
        if mask & mods != 0 {
            text.push_str(s)
        }
    }
    let mut buffer = [0; 80];
    let n = unsafe {
        GetKeyNameTextW(
            (MapVirtualKeyW(key, MAPVK_VK_TO_VSC) << 16) as i32,
            buffer.as_mut_ptr(),
            80,
        )
    };
    text.push_str(&String::from_utf16_lossy(&buffer[..n.max(0) as usize]));
    text
}
impl App {
    fn binding(&self, id: usize) -> (u32, u32) {
        if let Some(k) = self.settings().shortcuts.get(&id.to_string()) {
            return k
                .split_once(',')
                .and_then(|(m, k)| Some((m.parse().ok()?, k.parse().ok()?)))
                .unwrap_or_default();
        }
        let key = b" MDVOI".get(id).copied().unwrap_or_default();
        (MOD_CONTROL | MOD_ALT | MOD_SHIFT, u32::from(key))
    }
    pub(super) fn bind_keys(&self) {
        unsafe {
            for id in 1..=7 {
                UnregisterHotKey(self.window, id as i32);
                let (mods, key) = self.binding(id);
                if self.settings().hotkeys
                    && !self.monitor.demo
                    && key != 0
                    && RegisterHotKey(self.window, id as i32, mods | MOD_NOREPEAT, key) == 0
                {
                    self.notify(
                        "BatteryHub",
                        &format!(
                            "{}  {}",
                            self.t("快捷键冲突", "Hotkey unavailable"),
                            combo_name(mods, key)
                        ),
                    );
                }
            }
        }
    }
    pub(super) fn capture_key(&mut self, k: u16) {
        let Some(id) = self.key_capture else { return };
        if matches!(k, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) {
            return;
        }
        let mut mods = 0;
        for (key, flag) in [
            (VK_SHIFT, MOD_SHIFT),
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_LWIN, MOD_WIN),
            (VK_RWIN, MOD_WIN),
        ] {
            if unsafe { GetKeyState(key as i32) } < 0 {
                mods |= flag
            }
        }
        if !matches!(k, VK_ESCAPE | VK_DELETE | VK_BACK) {
            if (mods & (MOD_ALT | MOD_CONTROL | MOD_WIN) == 0 && !(VK_F1..=VK_F24).contains(&k))
                || (1..=7).any(|n| n != id && self.binding(n) == (mods, k as u32))
            {
                self.notify(
                    "BatteryHub",
                    self.t("请使用未分配的组合键", "Choose an unused key combination"),
                );
                return;
            }
            if self.binding(id) != (mods, k as u32) {
                let ok = unsafe { RegisterHotKey(self.window, 99, mods | MOD_NOREPEAT, k as u32) };
                if ok == 0 {
                    self.notify("BatteryHub", self.t("快捷键冲突", "Hotkey unavailable"));
                    return;
                }
                unsafe {
                    UnregisterHotKey(self.window, 99);
                }
            }
            self.monitor
                .settings
                .shortcuts
                .insert(id.to_string(), format!("{mods},{k}"));
        } else if k != VK_ESCAPE {
            self.monitor
                .settings
                .shortcuts
                .insert(id.to_string(), String::new());
        }
        unsafe {
            SetWindowTextW(self.window, wide("BatteryHub").as_ptr());
        }
        self.key_capture = None;
        self.bind_keys();
        self.changed();
    }
    pub(super) fn keys_menu(&self) -> Menu {
        let t = |a, b| self.t(a, b);
        let keys = Menu::new();
        keys.item(
            23,
            t("启用全局快捷键", "Global hotkeys"),
            self.settings().hotkeys,
        );
        keys.sep();
        for (i, label) in [
            t("麦克风静音", "Mute microphone"),
            t("扬声器静音", "Mute playback"),
            t("应用音量", "App volumes"),
            t("轮换输出设备", "Cycle outputs"),
            t("轮换输入设备", "Cycle inputs"),
            t("指定设备静音", "Mute device"),
            t("设为默认设备", "Set default device"),
        ]
        .iter()
        .enumerate()
        {
            let id = i + 1;
            let (m, k) = self.binding(id);
            keys.item(
                400 + id,
                &format!(
                    "{}  {}\t{}",
                    label,
                    self.settings()
                        .shortcuts
                        .get(&format!("label{id}"))
                        .map_or("", String::as_str),
                    combo_name(m, k)
                ),
                false,
            );
        }
        keys.sep();
        keys.item(410, t("选择轮换的输出设备…", "Choose outputs…"), false);
        keys.item(411, t("选择轮换的输入设备…", "Choose inputs…"), false);
        keys.item(
            409,
            t("搜索系统和应用快捷键…", "Search keyboard shortcuts…"),
            false,
        );
        keys.item(408, t("恢复默认快捷键", "Reset shortcuts"), false);
        keys
    }
    pub(super) fn cycle_menu(&mut self, input: bool) {
        let list = crate::audio::endpoints(input);
        loop {
            let menu = Menu::new();
            let selected = &self.settings().cycle[input as usize];
            menu.item(
                1,
                self.t("全部可用设备", "All available devices"),
                selected.is_empty(),
            );
            menu.sep();
            for (i, d) in list.iter().enumerate() {
                let position = selected.iter().position(|s| s == &d.id);
                let name =
                    position.map_or_else(|| d.name.clone(), |n| format!("{}. {}", n + 1, d.name));
                menu.item(i + 2, &name, position.is_some())
            }
            let choice = menu.show(self.window);
            let selected = &mut self.monitor.settings.cycle[input as usize];
            if choice == 0 {
                break;
            }
            if choice == 1 {
                selected.clear();
                break;
            }
            let Some(d) = list.get(choice - 2) else { break };
            if selected.contains(&d.id) {
                selected.retain(|v| v != &d.id)
            } else {
                selected.push(d.id.clone())
            }
        }
    }
    pub(super) fn assign(&mut self, action: usize) {
        if action >= 6 {
            let m = Menu::new();
            m.item(1, self.t("选择输出设备", "Select output"), false);
            m.item(2, self.t("选择输入设备", "Select input"), false);
            let pick = m.show(self.window);
            if pick == 0 || !self.endpoints_menu(pick == 2, Some(action)) {
                return;
            }
        }
        show(self.window);
        self.key_capture = Some(action);
        let text = self.t(
            "请按组合键  ·  Esc 取消  ·  Delete 清除",
            "Press a shortcut  ·  Esc cancels  ·  Delete clears",
        );
        unsafe {
            SetWindowTextW(self.window, wide(text).as_ptr());
        }
    }
    pub(super) fn endpoints_menu(&mut self, capture: bool, bind: Option<usize>) -> bool {
        let list = crate::audio::endpoints(capture);
        let menu = Menu::new();
        if list.is_empty() {
            menu.item(0, self.t("没有可用设备", "No devices"), false)
        }
        for (i, d) in list.iter().enumerate() {
            menu.item(1 + i, &d.name, d.selected)
        }
        if let Some(d) = list.get(menu.show(self.window).wrapping_sub(1)) {
            if let Some(id) = bind {
                self.monitor
                    .settings
                    .shortcuts
                    .insert(format!("device{id}"), d.id.clone());
                self.monitor
                    .settings
                    .shortcuts
                    .insert(format!("label{id}"), d.name.clone());
            } else if !crate::audio::choose_endpoint(&d.id) {
                self.notify(
                    "BatteryHub",
                    self.t("切换音频设备失败", "Unable to switch audio device"),
                );
            }
            self.audio.updated = None;
            return true;
        }
        false
    }
    pub(super) fn ignore_menu(&mut self) {
        let mut all = std::collections::BTreeMap::new();
        for &pair in &self.settings().ignored {
            all.insert(pair, String::new());
        }
        if let Ok(api) = hidapi::HidApi::new() {
            for d in api.device_list() {
                let v = all.entry((d.vendor_id(), d.product_id())).or_default();
                if v.is_empty() {
                    *v = d
                        .product_string()
                        .unwrap_or_default()
                        .chars()
                        .take(55)
                        .collect()
                }
            }
        }
        let menu = Menu::new();
        menu.item(
            0,
            self.t("勾选后忽略此型号的所有接口", "Checked models are ignored"),
            false,
        );
        for (i, (&(v, p), name)) in all.iter().enumerate() {
            menu.item(
                i + 1,
                &format!("{v:04X}:{p:04X}   {name}"),
                self.settings().ignored.contains(&(v, p)),
            )
        }
        let choice = menu.show(self.window);
        if choice != 0
            && let Some(&pair) = all.keys().nth(choice - 1)
        {
            let ignored = &mut self.monitor.settings.ignored;
            if ignored.contains(&pair) {
                ignored.retain(|&x| x != pair)
            } else {
                ignored.push(pair)
            }
            self.next = Instant::now();
        }
    }
    pub(super) fn unsupported_menu(&self) {
        let menu = Menu::new();
        let v = batteryhub::hid::unsupported();
        if v.is_empty() {
            menu.item(0, self.t("未发现未知设备", "No unknown devices"), false)
        }
        for (i, d) in v.iter().enumerate() {
            menu.item(1 + i, &format!("{}   {}", d.detail, d.name), false)
        }
        if let Some(d) = v.get(menu.show(self.window).wrapping_sub(1)) {
            let text = format!(
                "{}   {}\n\n{}",
                d.name,
                d.detail,
                self.t(
                    "在 GitHub 中打开设备支持申请草稿？仅预填厂商和产品编号，提交前可编辑。",
                    "Open a GitHub issue draft with the vendor and product IDs?"
                )
            );
            if message(
                self.window,
                &text,
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) == IDYES
            {
                let ids = d.detail.replace(':', "%3A");
                let url = format!(
                    "https://github.com/BigTiger12688/BatteryHub/issues/new?title=Device%20support%20{ids}"
                );
                unsafe {
                    windows_sys::Win32::UI::Shell::ShellExecuteW(
                        self.window,
                        wide("open").as_ptr(),
                        wide(&url).as_ptr(),
                        null(),
                        null(),
                        SW_SHOW,
                    );
                }
            }
        }
    }
    pub(super) fn check_updates(&mut self, manual: bool) {
        if self.monitor.demo
            || (!manual
                && (!self.settings().auto_update
                    || self
                        .update_check
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(86400))))
        {
            return;
        }
        if self
            .updating
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        let running = self.updating.clone();
        self.update_check = Some(Instant::now());
        let cn = self.locale == "zh-CN";
        thread::spawn(move || {
            let popup = |s: &str, style| message(null_mut(), s, style);
            match batteryhub::update::check() {
                Ok(Some(release)) => {
                    let prompt = match (cn, release.trusted()) {
                        (true, true) => "要下载、验证并安装此版本吗？",
                        (true, false) => "当前构建仅支持手动更新，要打开 GitHub 发布页吗？",
                        (false, true) => "Download, verify and install this release?",
                        _ => "Open the GitHub release page to update manually?",
                    };
                    if popup(
                        &format!("BatteryHub {}\n\n{prompt}", release.version),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) == IDYES
                    {
                        if !release.trusted() {
                            batteryhub::update::open_downloads()
                        } else if let Err(e) = release.install() {
                            popup(&e, MB_ICONERROR);
                        }
                    }
                }
                Ok(None) if manual => {
                    popup(
                        if cn {
                            "未发现更新版本。"
                        } else {
                            "No newer version available."
                        },
                        MB_ICONINFORMATION,
                    );
                }
                Err(e) if manual => {
                    popup(&e, MB_ICONWARNING);
                }
                _ => {}
            }
            running.store(false, std::sync::atomic::Ordering::Release);
        });
    }
}
