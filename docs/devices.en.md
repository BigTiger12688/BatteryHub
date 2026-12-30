# Wireless device index

<p align="center"><a href="devices.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/devices.html">🌐 Online docs</a></p>

**[Find a battery guide by model or VID:PID →](https://bigtiger12688.github.io/BatteryHub/en/models.html)**　Look up rules, connection steps, readings and troubleshooting tips.

**Looking up a hardware ID? Start in Device library.** Enter the four-digit hexadecimal vendor and product IDs with a colon, for example `3547:0411`. The brand table is a named subset. The [full rules directory](../device-library/rules) also includes shared receivers and matches known only by ID. Check the interface, model and firmware before testing.

**Search by brand and model.** Try “Inphic IN6” or “Keychron Q10 Max”. Several brands can share a receiver ID, so check the matching model in the results. Search aliases have no effect on hardware detection or the protocol used to read a battery.

**Two Bluetooth devices can share a name.** Set a different alias for each keyboard to tell them apart in Dynamic Island and Game mode. If you removed a device in Windows and paired it again, open its online card. If “Restore previous pairing” appears, check the old name and time of the last reading. Confirm only for the same physical device. This restores the previous settings and joins both battery histories. Keep separate entries for separate devices.

![Search by name or hardware ID](screenshots-en/library.png)

[Home](../README.md) · [Connection requirements](../src/hid/README.en.md) · [Custom devices](custom-devices.en.md) · [FAQ](faq.en.md)

The BatteryHub device index lists **550 named models and variants**. Use `Ctrl + F` to search for a model such as `Q10 Max`, `H9 II` or `LARK A2`.

**Check the connection mode.** Switch to Bluetooth or receiver mode, wake the device and press `F5`. The last column links to the driver's matching rules. Hardware revisions, firmware and receivers may affect readings. Check the library for additional matches. Only some devices have been tested in person.

**Can’t find your model?** Try connecting it first. Windows Bluetooth or a standard battery interface may already supply a reading. For a USB receiver, try [automatic detection and a local AI client](custom-devices.en.md) under Custom devices.

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

Some drivers use the product name reported by the device. For example, **Dragonfly F2 Master+** has been [tested on Windows](../src/hid/README.en.md#verification-and-retesting) even though the driver table does not list it by that name. **AirPods** and **Xbox** also have [dedicated Windows support](../src/windows_devices.rs).

## Browse by brand

| Brand | Count | Models and variants | Driver |
| --- | ---: | --- | --- |
| **8BitDo** | 10 | Pro 2, Pro 3, Retro 87 Keyboard, SF30 Pro, SN30 Pro, Ultimate 2 Wireless, Ultimate 2.4G, Ultimate 2C Wireless, Ultimate 3-mode, Ultimate Bluetooth | [controllers](../src/hid/flow.rs) |
| **AJAZZ** | 10 | AJ159 APEX, AJ159 PRO, AJ159NL P, AJ159P MC PRO, AJ179 APEX, AJ179 PRO, AJ179P MC PRO, AJ200 / AJ200P, AK820 Max Plus, AK992 | [boards](../src/hid/boards.rs) · [receivers](../src/hid/receivers.rs) · [shared](../src/hid/shared.rs) · [flow](../src/hid/flow.rs) |
| **AKG** | 1 | N9 Hybrid | [flow](../src/hid/flow.rs) |
| **Akko** | 3 | Air 01, Dash V9 Ultra, V9 Dash Pro | [shared](../src/hid/shared.rs) · [flow](../src/hid/flow.rs) |
| **Alienware** | 1 | AW920H | [flow](../src/hid/flow.rs) |
| **Arbiter Studio** | 3 | Akitsu, Akitsu 3950, Akitsu Medium | [mice](../src/hid/mice.rs) |
| **ARDOR GAMING** | 1 | Fury V2 | [shared](../src/hid/shared.rs) |
| **ASTRO** | 6 | A20 Wireless, A20 X, A50 Gen 3, A50 Gen 4, A50 Gen 5, A50 X | [headsets](../src/hid/headsets.rs) · [flow](../src/hid/flow.rs) |
| **ASUS** | 37 | ROG Azoth, ROG Azoth 96 HE, ROG Azoth Extreme, ROG Azoth Extreme SE, ROG Azoth X, ROG Cetra Open Wireless, ROG Chakram, ROG Chakram X, ROG Delta II, ROG Falchion, ROG Falchion RX Low Profile, ROG Gladius II Wireless, ROG Gladius III Aimpoint, ROG Gladius III Aimpoint EVA-02, ROG Gladius III Wireless, ROG Harpe Ace Aim Lab Edition, ROG Harpe Ace Extreme, ROG Harpe Ace Mini, ROG Harpe II Ace, ROG Keris II Ace, ROG Keris II Origin, ROG Keris II Origin KJP, ROG Keris Wireless, ROG Keris Wireless Aimpoint, ROG Keris Wireless EVA Edition, ROG Pelta, ROG Pugio II, ROG Spatha X, ROG Strix Carry, ROG Strix Impact II Wireless, ROG Strix Impact III Wireless, ROG Strix Scope II 96, ROG Strix Scope II 96 RX, ROG Strix Scope RX TKL, TUF Gaming M4 Wireless, TUF Gaming Mini Miku Edition, TX75 Analog | [rog](../src/hid/vendor/rog.rs) · [0B05:1D6A](../device-library/rules/0B05-1D6A.json) |
| **ATK** | 7 | Mercury I / M1, N9 V2 PRO, N9 V2 Ultimate, N9 V2 Ultra, V100, V75X, Z87 | [flow](../src/hid/flow.rs) |
| **Attack Shark** | 13 | R11 Ultra, R3, V3 Pro, V6, X11, X11 Pro, X11 SE, X3 Max, X6 / R1, X8 Plus, X8 Pro, X8 SE, X98 | [boards](../src/hid/boards.rs) · [mice](../src/hid/mice.rs) · [shared](../src/hid/shared.rs) |
| **Audeze** | 2 | Maxwell, Maxwell 2 | [flow](../src/hid/flow.rs) |
| **AULA** | 4 | A7Pro, F99 MAX, HERO 68 Air, SC580 | [receivers](../src/hid/receivers.rs) · [shared](../src/hid/shared.rs) · [flow](../src/hid/flow.rs) |
| **BEITONG** | 3 | KP20, KP40D, KP70 | [flow](../src/hid/flow.rs) |
| **Bloody** | 26 | R72 Pro, R72 Pro Duo, R72 Pro Duo3, R72 Pro+60E, R72 Pro3, R72 Ultra, R72 Ultra Duo, R72 Ultra Duo3, R72 Ultra+60E, R72 Ultra3, R72A2 Ultra, R73 Pro, R73 Pro Duo, R73 Pro Duo3, R73 Pro3, R73 Ultra, R73 Ultra Duo, R73 Ultra Duo3, R73 Ultra3, R73-61F Pro, R73-61F Ultra, R76 Pro Duo3, R76 Pro3, R76 Ultra Duo3, R76 Ultra3, R77 Ultra3 | [gaming](../src/hid/gaming.rs) |
| **CHERRY** | 2 | MX 3.0S Wireless, MX-LP 2.1 Compact Wireless | [flow](../src/hid/flow.rs) |
| **Cooler Master** | 2 | MM712, MM731 | [flow](../src/hid/flow.rs) |
| **Corsair** | 3 | Dark Core RGB Pro SE, Sabre V2 Pro Ultralight, Sabre V2 Pro Wireless MG | [mice](../src/hid/mice.rs) · [flow](../src/hid/flow.rs) |
| **CROCIRIS** | 1 | X7 | [special](../src/hid/special.rs) |
| **DAREU** | 5 | A84, A950 Wing, A980 Pro, EK75 Pro, EM901X | [flow](../src/hid/flow.rs) · [receivers](../src/hid/receivers.rs) |
| **Dark Project** | 1 | HS5 V2 | [flow](../src/hid/flow.rs) |
| **DARKRIM** | 1 | SHADOW | [special](../src/hid/special.rs) |
| **Darmoshark** | 4 | M3, M3 PRO, M3S, M3S Pro | [shared](../src/hid/shared.rs) |
| **Delux** | 2 | M800 Pro, M900 Pro | [gaming](../src/hid/gaming.rs) · [shared](../src/hid/shared.rs) |
| **DEXP** | 1 | GS Flare | [special](../src/hid/special.rs) |
| **Endgame Gear** | 5 | OP1w 4k, OP1w 4k v2, XM2w 4k, XM2w 4k v2, XM2we | [special](../src/hid/special.rs) |
| **ENDORFY** | 3 | Celeris 1800, LIV Plus Wireless, Viro Wireless | [flow](../src/hid/flow.rs) · [mice](../src/hid/mice.rs) · [flow](../src/hid/flow.rs) |
| **EWEADN** | 5 | S9 Max, S9 Pro, S9 Ultra, S9 Ultra+, X23 Pro | [gaming](../src/hid/gaming.rs) · [shared](../src/hid/shared.rs) |
| **Fantech** | 1 | Helios Go XD5 | [shared](../src/hid/shared.rs) |
| **Finalmouse** | 2 | Starlight X, UltralightX | [special](../src/hid/special.rs) |
| **Flydigi** | 4 | Apex 5, Apex 6, Vader 5 Pro, Direwolf 4 (2.4 GHz XInput via Flydigi Space Station) | [flow](../src/hid/flow.rs) · [Space Station](../device-library/rules/flydigi-station.json) |
| **FNATIC** | 1 | BOLT | [special](../src/hid/special.rs) |
| **Fractal** | 1 | Scape | [flow](../src/hid/flow.rs) |
| **G-Wolves** | 29 | Fenrir, Fenrir Asym, Fenrir Max, Fenrir Max Asym, Fenrir Pro, HSK Lite, HSK Plus, HSK Plus ACE, HSK Pro, HSK Pro 2.0, HSK Pro ACE, HT-S2, HT-S2 Pro, HTM Plus, HTR, HTR Pro, HTS Plus, HTS Plus ACE, HTS Plus Pro, HTS Ultra, HTX, HTX ACE, HTX Mini, HTX Mini Asym, HTXU, Lycan, VUK, VUK Mini, WARG | [mice](../src/hid/mice.rs) |
| **GameSir** | 7 | Cyclone 2, Cyclone 3, G7 Pro 8K, N3S, Nova, Nova Vision, T3XS | [flow](../src/hid/flow.rs) |
| **Glorious** | 9 | Model D 2 PRO, Model D 2 Wireless, Model D Wireless, Model D- Wireless, Model I 2 Wireless, Model O 2 Mini Wireless, Model O 2 Wireless, Model O Wireless, Model O- Wireless | [mice](../src/hid/mice.rs) · [special](../src/hid/special.rs) |
| **HATOR** | 3 | Quasar 3 PRO, Quasar 3 Ultima, Quasar 3 Ultra | [mice](../src/hid/mice.rs) |
| **Havit** | 1 | H2039BG | [flow](../src/hid/flow.rs) |
| **Hitscan** | 3 | Hyperlight, Hyperlight N, Hyperlight X | [mice](../src/hid/mice.rs) |
| **Hollyland** | 1 | LARK A2 | [3547:0411](../device-library/rules/3547-0411.json) |
| **HyperX** | 20 | Cloud Alpha 2 Wireless, Cloud Alpha Wireless, Cloud Core Wireless, Cloud Flight, Cloud Flight for PS, Cloud Flight S, Cloud II Core Wireless, Cloud II Wireless, Cloud III S Wireless, Cloud III Wireless, Cloud Stinger 2 Wireless, Cloud Stinger 3 Wireless, Cloud Stinger Core Wireless, Cloud Stinger Core Wireless DTS, Pulsefire Dart, Pulsefire Haste 2 Core Wireless, Pulsefire Haste 2 Mini, Pulsefire Haste 2 Wireless, Pulsefire Haste Wireless, Pulsefire Saga Pro | [flow](../src/hid/flow.rs) |
| **Inphic** | 2 | IN10 MAX, IN10R MAX | [shared](../src/hid/shared.rs) |
| **IO** | 1 | Nova SE | [shared](../src/hid/shared.rs) |
| **JBL** | 14 | Quantum 350, Quantum 360, Quantum 520, Quantum 520X, Quantum 600, Quantum 610, Quantum 650, Quantum 650X, Quantum 800, Quantum 810, Quantum 850, Quantum 910, Quantum 950, Quantum 950X | [flow](../src/hid/flow.rs) |
| **JZ** | 1 | M5 (2.4 GHz) | [362D:D107](../device-library/rules/362D-D107.json) |
| **Keychron** | 19 | BM25, G6 HE 8K, K5 Max, K8 Max, M1, M2, M2 mini, M3, M3 4K, M3 mini, M3 mini 4K, M4 4K, M5, M6, M6 4K, M7, Nape Pro, Q10 Max, Q6 Ultra 8K | [keychron](../src/hid/endpoints.rs) |
| **LAMZU** | 13 | Atlantis Mini, Atlantis OG Champion, Inca, Maya, Maya M, Maya X, Maya X V2, Orcus, Paro, Tachi, Tachi Lite, Thorn, Thorn V2 | [mice](../src/hid/mice.rs) |
| **Logitech** | 6 | G PRO X 2 LIGHTSPEED, G321 LIGHTSPEED, G325 LIGHTSPEED, G435, G522 LIGHTSPEED, G735 | [headsets](../src/hid/headsets.rs) · [flow](../src/hid/flow.rs) |
| **MACHENIKE** | 2 | L7, L9 X1 | [shared](../src/hid/shared.rs) |
| **MAONO** | 1 | PD200W | [flow](../src/hid/flow.rs) |
| **MCHOSE** | 29 | A5 Pro / Pro Max, A5 Ultra, G3 V2, G7 (`A8A5:2255`), G75 Pro, G75 V2, G87, G87 V2, G98, G98 Pro, G98 V2, GX87, GX87 V2, K87, K87 V3, K99, K99 V2, KX75, Mix 87-III, UT98, V9 PRO, V9 Pro 2, V9 Turbo, V9 Turbo+, X75, X75 V2, X9, Z75, Z75S | [shared](../src/hid/shared.rs) · [boards](../src/hid/boards.rs) · [receivers](../src/hid/receivers.rs) · [flow](../src/hid/flow.rs) · [special](../src/hid/special.rs) · [flow](../src/hid/flow.rs) |
| **MOONDROP** | 1 | GM01 Pro | [flow](../src/hid/flow.rs) |
| **Motospeed** | 1 | X6 | [shared](../src/hid/shared.rs) |
| **MSI** | 3 | Clutch GM31, Clutch GM41, VERSA 300 Elite Wireless | [special](../src/hid/special.rs) |
| **Niceboy** | 1 | MW400 | [special](../src/hid/special.rs) |
| **Ninjutso** | 3 | Sora, Sora V2, Ten / Ten Air | [gaming](../src/hid/gaming.rs) · [special](../src/hid/special.rs) |
| **Nintendo** | 1 | Switch Pro Controller | [controllers](../src/hid/flow.rs) |
| **NuPhy** | 2 | Halo96 V2, WH80 | [boards](../src/hid/boards.rs) |
| **NZXT** | 1 | Lift Elite | [flow](../src/hid/flow.rs) |
| **Press Play** | 2 | Atlas, ICARUS V2 | [shared](../src/hid/shared.rs) |
| **Pulsar** | 42 | BUZZ-X, CARPE-X, eS FS-1, Feinmann F01, Jinggg-X, JV-X, STA-X, Susanto-X, Susanto-X 2.0, TenZ, TenZ 2.0, X VSPO!, X2 CrazyLight 2 Medium, X2 CrazyLight 2 Mini, X2 CrazyLight 5th Anniversary Edition, X2 CrazyLight Medium, X2 CrazyLight Mini, X2 CrazyLight WildScape Desert Edition, X2 Mini By You XS-1, X2 V3, X2 V3 eS, X2A Medium By You XS-1, X2A Mini By You XS-1, X2F CrazyLight, X2H CrazyLight Medium, X2H CrazyLight Mini, X2H Medium By You XS-1, X2N CrazyLight Medium, X2N CrazyLight Mini, X3, X3 CrazyLight Medium, X3 CrazyLight Mini, X3 LHD CrazyLight Medium, X3 LHD CrazyLight Mini, Xlite CrazyLight Medium, Xlite CrazyLight Mini, Xlite Large By You XS-1, Xlite Mini By You XS-1, Xlite v4, ZywOo The Chosen Mouse Gen.2, ZywOo The Chosen Mouse Gen.3, ZYWOO The Chosen X | [gaming](../src/hid/gaming.rs) · [mice](../src/hid/mice.rs) |
| **Rapoo** | 20 | VT0, VT0 Max, VT1, VT1 Max, VT1 Pro Max, VT2, VT2 Max, VT3, VT3 Max (Gen 2), VT3 Pro, VT3 Pro Max, VT3S, VT3S Max, VT3SE, VT7, VT7 Max, VT9 (Gen 2), VT9 Air, VT9 Max, VT9 PRO | [rapoo](../src/hid/rapoo.rs) |
| **Razer** | 16 | Barracuda Pro, Barracuda X (2021), Barracuda X (2022), Barracuda X Chroma, BlackShark V2 HyperSpeed, BlackShark V2 Pro (2020), BlackShark V2 Pro (2023), BlackShark V2 Pro (Xbox), BlackShark V3, BlackShark V3 Pro, BlackShark V3 Pro for PlayStation, BlackShark V3 Pro for Xbox, BlackShark V3 X, Naga V2 Pro, Nari, Viper V3 Pro SE | [razer](../src/hid/vendor/razer.rs) |
| **Redragon** | 3 | Horus Pro, Horus Pro V2, Invader Pro | [receivers](../src/hid/receivers.rs) · [shared](../src/hid/shared.rs) |
| **ROCCAT** | 3 | Kone Pro Air, Kone XP Air, Syn Max Air | [flow](../src/hid/flow.rs) · [special](../src/hid/special.rs) |
| **Royal Kludge (RK)** | 2 | M3, MG6 Pro | [shared](../src/hid/shared.rs) · [special](../src/hid/special.rs) |
| **Scyrox** | 1 | V12M | [special](../src/hid/special.rs) |
| **Solakaka** | 1 | SM809 Pro | [gaming](../src/hid/gaming.rs) |
| **Sony** | 10 | DualSense, DualSense Edge, DualShock 4, Gold Wireless, INZONE Buds, INZONE H5, INZONE H9 II, Platinum Wireless, PULSE 3D, PULSE Explore | [headsets](../src/hid/headsets.rs) · [playstation](../src/hid/flow.rs) · [flow](../src/hid/flow.rs) |
| **Sprime** | 1 | PM1 | [special](../src/hid/special.rs) |
| **SteelSeries** | 25 | Aerox 3 Wireless, Aerox 3 Wireless CS2 Dragon Lore, Aerox 3 Wireless Gen 2, Aerox 5 Wireless, Aerox 5 Wireless Destiny 2, Aerox 5 Wireless Diablo IV, Aerox 9 Wireless, Arctis 1 Wireless, Arctis 7, Arctis 7+, Arctis 9, Arctis GameBuds, Arctis GameBuds X, Arctis Nova 3P Wireless, Arctis Nova 5, Arctis Nova 7, Arctis Nova Elite, Arctis Nova Pro Omni, Arctis Nova Pro Wireless, Arctis Pro Wireless, Prime Mini Wireless, Prime Wireless, Rival 3 Wireless, Rival 3 Wireless Gen 2, Rival 650 Wireless | [vendor](../src/hid/vendor.rs) |
| **Thunderobot** | 1 | ML903 | [mice](../src/hid/mice.rs) |
| **Turtle Beach** | 1 | Stealth 700 Gen 3 | [flow](../src/hid/flow.rs) |
| **Valve** | 1 | Steam Controller | [controllers](../src/hid/flow.rs) |
| **VGN** | 51 | Dragonfly 3 Master, Dragonfly 3 MasterGT, Dragonfly 3 MINI SE+, Dragonfly 3 MINI Turbo, Dragonfly 3 MINI Turbo+, Dragonfly 3 RT+, Dragonfly 3 Turbo, Dragonfly 3 Turbo+, Dragonfly F1 V2 Extreme, Dragonfly F1 V2 Pro, Dragonfly F1 V2 SE, Dragonfly F1 V2 SE+, Dragonfly F1 V5 Air Turbo, Dragonfly F1 V5 Air Turbo+, Dragonfly F1 V5 Turbo, Dragonfly F1 V5 Turbo+, Dragonfly F2 MasterGT, Dragonfly F2 Turbo, Dragonfly F2 Turbo+, Dragonfly King, Dragonfly Y2 V2 MasterGT, Dragonfly Y2 V2 Plus, Dragonfly Y2 V2 Pro, Dragonfly3 Pro, Dragonfly3 SE, F1 SE, F2 Master, N75 PRO, N75 V2, N87, Neon68 Extreme, Neon75, Neon75 Air, Neon75 Extreme, Neon75 He, Neon75 Turbo, OMNISOUND (ZHOUTING), S87, S99, V108, V87 V2, V98 PRO, V98pro V2, V98pro V3, V98Pro V4 1K, V98Pro V4 8K, VXE75, VXE75 V2, Y2 Master, Y2 Pro Max, Y2 Ultra | [flow](../src/hid/flow.rs) · [vgn](../src/hid/vgn.rs) |
| **VXE** | 8 | Dragonfly R1, Dragonfly R1 Pro, Dragonfly R1 SE+, Mad R, V1, V87, V87 RGB, V87pro | [flow](../src/hid/flow.rs) · [mice](../src/hid/mice.rs) · [flow](../src/hid/flow.rs) · [vgn](../src/hid/vgn.rs) |
| **Waizowl** | 1 | OGM Wireless | [shared](../src/hid/shared.rs) |
| **WLMouse** | 9 | Beast G, Beast MAX, Beast X 8K, Beast X Mini, Beast X Mini Pro, Beast X Pro, Beast X V2, Sword X 8K, YING | [mice](../src/hid/mice.rs) |
| **Wobkey** | 2 | Rainy 75, Rainy75 V2 | [boards](../src/hid/boards.rs) · [flow](../src/hid/flow.rs) |
| **Wraith** | 2 | W1, W1 Freestyle | [gaming](../src/hid/gaming.rs) |
| **XIBERIA** | 1 | K03S Wireless 7.1 | [flow](../src/hid/flow.rs) |
| **Xtrfy** | 1 | M4 RGB Wireless | [shared](../src/hid/shared.rs) |
| **ZYGEN** | 1 | NP-01S V2 Wireless | [mice](../src/hid/mice.rs) |

## How we count

This table counts named models and variants. Multiple interfaces, receivers or wired and wireless IDs for one model count once. Distinct generations, sizes and hardware variants have separate entries when the rules distinguish them. Multiple models sharing a single label count as one entry.

The count excludes unnamed devices covered by Bluetooth, HID++, XInput and other standard protocols, entries with hardware IDs only, external tools and user profiles. See the [driver index](development.en.md#driver-index) for the full range of protocols.
