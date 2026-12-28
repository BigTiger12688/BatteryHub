# BatteryHub interface languages

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/languages.html">🌐 Online docs</a></p>

Choose the language in Settings → General. Colors and motion live under Themes and can be changed independently. Screens use Snow, the default theme. Device names and user aliases may retain their original language.

![Language and startup](../../docs/screenshots-en/general.png)

BatteryHub includes English, Simplified Chinese and 24 other languages. The language codes, names and some translations come from the [upstream lang directory](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/lang) under GPL-3.0-or-later.

BatteryHub reads the built-in labels for menus, settings, device setup and the system tray from [labels.tsv](labels.tsv). [zh-TW.tsv](zh-TW.tsv) supplies additional Traditional Chinese translations. Missing translations fall back to English. Offline help is available in Simplified Chinese, Traditional Chinese and English. Local language packs can translate the help text one paragraph at a time. Prompts copied for an external AI client follow the interface language for Simplified and Traditional Chinese. All other languages use English prompts.

## All 26 interface languages

简体中文 · English · 繁體中文 · 日本語 · Deutsch · Français · Español · 한국어 · Português (Brasil) · Русский · Italiano · العربية · Čeština · فارسی · עברית · Magyar · Bahasa Indonesia · Nederlands · Polski · Română · Svenska · ไทย · Türkçe · Українська · O'zbekcha · Tiếng Việt

## Adding a local language pack

1. Enter `%LOCALAPPDATA%\BatteryHub-Rust` in the File Explorer address bar and create a folder named `lang`.
2. In that folder, create a UTF-8 encoded `.txt` file such as `en-GB.txt` with the following contents.

   ```text
   # One entry per line. Use the English text from the first column of labels.tsv to the left of the equals sign.
   @code = en-GB
   @name = British English
   Settings = Preferences
   Dashboard = Overview
   ```

3. Restart BatteryHub and select the new language in Settings. If you use the system language, BatteryHub looks for the full locale code first, then the base language.

BatteryHub loads only one local file per language code. For an existing language, local entries override the corresponding built-in translations. Other entries keep their built-in translations. For a new language, missing entries appear in English. Keys are case-sensitive and must match the first column of [labels.tsv](labels.tsv) exactly, including ellipses and spaces. Loading a language pack does not run scripts, change settings or download files.

BatteryHub checks up to 128 regular text files and loads up to 74 local language packs. The limits are 256 KiB per file, 64 characters per language name and 1,024 UTF-8 bytes per translation. BatteryHub ignores empty translations and entries containing control characters or dynamic placeholders in braces. Language packs change the text only. The layout direction stays the same.
