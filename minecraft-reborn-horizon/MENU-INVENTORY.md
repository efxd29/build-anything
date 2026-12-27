# MENU-INVENTORY — Minecraft launcher menu
Proof checklist for the launcher menu rebuilt in Rust from the reference APK inventory. Branding is Minecraft/Mojang only. The reference APK was used only to inventory screens, labels, layouts, settings, controls and behaviour; no reference code or assets were copied into the app.
## Reference evidence
- Source page named in PRD: `https://appteka.store/app/d4cr285417` (observed 2026-12-27).
- Page/APK identity: Zalith Reborn `1.4.4.0-TOWO (142420)`, package `com.movtery.zalithlauncher`, min SDK 26.
- Downloaded reference file (local only, not in push payload): `reference/reborn-1.4.4.0-TOWO.apk`, 330,065,344 bytes, SHA-256 `29d9a74e65a98363aeeac7f0321841644b0cf051153e6f6148a299a229c48f8e`.
- Extraction evidence kept locally under `reference/inventory-raw/`: 1,562 APK entries, 20,168 `resources.arsc` strings, 137,996 dex strings, 2,003 app classes, 111 assets, 1,013 default-locale string resources, 890 app-specific string rows, 1,992 resource rows, layout dumps and `default-controls.json`.
- Method: APK file/asset listing, manifest/resource string pools, dex string tables, binary layout reconstruction, default control JSON inspection. No screenshot-match is claimed; appearance follows traced layout structure/labels and still needs phone comparison.
## Status meanings
- **Implemented**: menu code path exists and is wired to the stated local/account/download/engine action. Still uncompiled/unproven until GitHub Actions + phone test.
- **Implemented (editor/launcher)**: works in that surface only; in-game application is separately listed.
- **Adapted**: reference behaviour changed by PRD, branding, NativeActivity/no-Java limits, or Horizon engine reality.
- **Stored, not applied**: UI + persistence exist, but the engine/in-game effect is not wired yet. This is unfinished, not complete.
- **Not yet**: inventoried and missing.
- **PRD-excluded**: Ben/PRD ordered deletion; intentionally not built.
## Count

Total inventoried items: **314**.
- Adapted: 61
- Implemented: 107
- Implemented (editor): 4
- Implemented (launcher): 1
- Not yet: 35
- PRD-excluded: 28
- Stored, not applied: 78

## Checklist

### Splash / first run / system (13)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 1 | Splash screen | Adapted | No separate splash activity; NativeActivity opens menu, Play shows preparing frame (`app/src/menu.rs:4141`). |
| 2 | First-run component extraction | PRD-excluded | Reference Java/component extraction is deleted by PRD; bundled Horizon facts extraction + login/download/assemble flow replaces it. |
| 3 | Notice card with OK | Implemented | `draw_notice` `app/src/menu.rs:2494`; persisted `notice_seen`. |
| 4 | Progress layout/status line | Implemented | Bottom progress/status in `draw` `app/src/menu.rs:1510`; auth/download channels `app/src/menu.rs:3774`. |
| 5 | Update dialog/check | Adapted | Nightly check `check_nightly` `app/src/menu.rs:3493`; no APK self-update. |
| 6 | Error dialog | Adapted | Dialog/toast/status surfaces; no separate error activity. |
| 7 | Missing-storage screen | Adapted | Shared-folder fallback notice + READ-ME/log; app does not block on missing shared storage. |
| 8 | Foreground/progress service | Not yet | Downloads run in-process threads; no Android foreground service/notification. |
| 9 | Notification permission | Adapted | Settings action explains system Settings; no runtime request from NativeActivity. |
| 10 | Vibration permission/behaviour | Stored, not applied | Touch vibration setting exists; no vibrator call/permission yet. |
| 11 | Record-audio permission | PRD-excluded | No voice feature in this menu pass; permission not declared. |
| 12 | Wake lock | Not yet | Not declared/applied. |
| 13 | Request-install-packages | PRD-excluded | No APK self-installer. |

### Top bar / Home / Play (18)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 14 | Full-screen background | Implemented | Custom PNG or plain dark gradient (checkerboard removed after Note 20 screenshot 2026-12-28). |
| 15 | Top bar title | Implemented | Minecraft branding only; title + version one baseline, opaque top bar (overlap fixed 2026-12-28, unproven on phone). |
| 16 | Top bar download button | Implemented | Labelled Download button opens Download (was DL). |
| 17 | Top bar settings button | Implemented | Labelled Settings button opens Settings (was SET). |
| 18 | Home left menu: About | Implemented | About Minecraft row. |
| 19 | Home left menu: Manage Control Layouts | Implemented | Opens Control Manager. |
| 20 | Home left menu: Open main directory | Adapted | Opens internal file browser at external user folder. |
| 21 | Home left menu: Execute .jar file | PRD-excluded | Deleted by Ben/PRD. |
| 22 | Home left menu: Share log files | Adapted | Bundles logs to `minecraft-logs.txt` and shows path; no share sheet. |
| 23 | Decorative hair image | Not yet | Reference asset not copied; no equivalent decoration. |
| 24 | Right play panel | Implemented | `draw_home` `app/src/menu.rs:1615`. |
| 25 | Version row icon/name/info | Implemented | One 26.4.1 nightly entry with pin prefix. |
| 26 | Version manager gear | Implemented | CFG button opens Version Manager. |
| 27 | Launch Game button | Implemented | First-run auto login/download gate + Play outcome; lib extracts bundled facts and launches Horizon. |
| 28 | Account card below Play | Implemented | Selected account/no-account card opens Account. |
| 29 | No-premium launch warning | Implemented | Tip dialog with Return / Ignore and continue. |
| 30 | Resources-not-ready note | Implemented | State-specific note + tappable Add Microsoft/Import buttons on Home; persistent first-run panel with exact import path + Check Imported Files on Account (dead-end fixed 2026-12-28, unproven on phone). |
| 31 | Cancel game download | Implemented | Cancel button while Mojang download runs. |

### Account (23)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 32 | Add Microsoft Account tab | Implemented | Device-code flow via `account.rs`; Azure id from Ben config/keyboard. |
| 33 | Add Offline Account tab | Implemented | Validated offline account in sealed/public store. |
| 34 | Other auth server (...) button | Adapted | Ely.by ready; Unified Passport/custom Yggdrasil not yet. |
| 35 | Saved accounts list | Implemented | List, selected highlight, avatar initial, kind label. |
| 36 | No Saved Accounts empty state | Implemented | Shown when store empty. |
| 37 | Select account | Implemented | Persists selection in account store. |
| 38 | Delete/remove account | Implemented | Confirm dialog; sign-out removes secrets; Ely.by invalidate best-effort in account module. |
| 39 | Right Return button | Implemented | Returns Home. |
| 40 | Right account card | Implemented | Selected account card. |
| 41 | Microsoft device code + URL display | Implemented | Shown in Account right panel. |
| 42 | Microsoft stages/status | Implemented | Status channel from account module. |
| 43 | Microsoft token refresh at launch | Implemented | Account store launch args refresh/session file in lib flow. |
| 44 | Microsoft profile-not-found/auth-rejected/XErr messages | Implemented | Handled in `app/src/account.rs` sign-in chain; untested live. |
| 45 | Ely.by email/username + password dialog flow | Implemented | Own keyboard sequence; password memory-only. |
| 46 | Ely.by two-factor code | Implemented | TOTP prompt and retry. |
| 47 | Ely.by register link | Not yet | No browser/register route in NativeActivity menu. |
| 48 | Offline username warning/validation | Implemented | 3-16 letters/digits/underscore. |
| 49 | Offline skin image picker | Not yet | Avatar is initial block; no skin selection/upload. |
| 50 | Role/profile selection dialog | Not yet | Selected profile from auth only. |
| 51 | Remove login method | Adapted | Delete account removes that login; no separate method manager. |
| 52 | Purchase/premium account flow | Not yet | Warning only; no store/browser purchase flow. |
| 53 | Cancel sign-in | Implemented | Cancel button sets cancellation flag for Microsoft polling. |
| 54 | Azure app id entry/config | Adapted | Keyboard writes `config/microsoft-client-id.txt`; id never in repo. |

### Version list / manager / config (34)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 55 | Version search | Implemented | Filters the single nightly entry. |
| 56 | All tab | Adapted | Single-entry list; All selected. |
| 57 | Vanilla tab | Adapted | Shown but collapses to nightly-only rule. |
| 58 | Modded tab | PRD-excluded | Mod-loader versions deleted; tab is visual only in current code. |
| 59 | Installed version list | Adapted | Exactly one 26.4.1 nightly entry. |
| 60 | Install new version | PRD-excluded | Generic/Java version installer deleted; nightly replacement only. |
| 61 | Favorites | Not yet | No favorite marking for single entry. |
| 62 | Rename version | Adapted | Explicitly not offered; update replaces entry in place. |
| 63 | Copy version | Adapted | Explicitly not offered for single nightly entry. |
| 64 | Delete version | Adapted | Explicitly not offered for single nightly entry. |
| 65 | Version Manager shortcuts heading | Implemented | Shortcuts list. |
| 66 | Shortcut: Mod Management | Adapted | `.hmod` management only. |
| 67 | Shortcut: Game Path Folder | Implemented | File browser at game dir. |
| 68 | Shortcut: Resource Pack Folder | Implemented | File browser at resourcepacks. |
| 69 | Shortcut: World Save Folder | Implemented | File browser at saves. |
| 70 | Shortcut: Shader Pack Folder | Implemented | File browser at shaderpacks. |
| 71 | Shortcut: Screenshot Folder | Implemented | File browser at screenshots. |
| 72 | Shortcut: Log Folder | Implemented | Logs screen. |
| 73 | Shortcut: Crash Report Folder | Implemented | File browser at crash-reports. |
| 74 | Version Settings button | Implemented | Opens Version Config. |
| 75 | Update Game Version | Adapted | Checks Horizon nightly; port/proof still required before replacement. |
| 76 | Version isolation config | Stored, not applied | Toggle saved; single game dir currently. |
| 77 | Control layout config | Adapted | Opens Control Manager; per-version binding not enforced in game. |
| 78 | Custom path config | Adapted | Shows/opens external folder; changing engine path not yet. |
| 79 | Renderer config | Stored, not applied | Choice saved; engine backend not switched yet. |
| 80 | Vulkan driver config | Not yet | No driver picker; Horizon Vulkan/GLES only. |
| 81 | Game settings shortcut in version config | Not yet | Settings reachable from top bar, not version row. |
| 82 | Custom info config | Stored, not applied | Text saved; engine hook pending. |
| 83 | JVM args config | PRD-excluded | Deleted. |
| 84 | Java runtime config | PRD-excluded | Deleted. |
| 85 | Update modpack | PRD-excluded | Modpacks deleted. |
| 86 | Update loader | PRD-excluded | Loaders deleted. |
| 87 | Save/Cancel version config | Adapted | Save returns; changes save immediately, no separate Cancel. |
| 88 | Game path manager/add path/SD card/refresh | Adapted | External/game roots in Files; no SAF/SD picker. |

### Install Game (8)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 89 | Install Game name field | PRD-excluded | Deleted by Ben/PRD; not built. |
| 90 | OptiFine selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 91 | Forge selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 92 | NeoForge selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 93 | Fabric selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 94 | Fabric API selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 95 | Quilt selector | PRD-excluded | Deleted by Ben/PRD; not built. |
| 96 | QSL selector | PRD-excluded | Deleted by Ben/PRD; not built. |

### Download (23)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 97 | Download Mod tab | PRD-excluded | `.jar` mod ecosystem deleted. |
| 98 | Download Modpack tab | PRD-excluded | Modpacks deleted. |
| 99 | Download Resource Pack tab | Implemented | Modrinth search/install to resourcepacks. |
| 100 | Download World tab | Adapted | Local zip install/unpack implemented; online world platform search not configured. |
| 101 | Download Shader Pack tab | Implemented | Modrinth search/install to shaderpacks. |
| 102 | Search Name field | Implemented | Own keyboard search. |
| 103 | Search button | Implemented | Starts search. |
| 104 | Install from local | Implemented | Copies newest input file; world zip unpacks to saves. |
| 105 | MC Version filter | Stored, not applied | Displayed as 26.4.1; not sent as facet yet. |
| 106 | Search Platform selector | Adapted | Modrinth only; CurseForge/other platforms not yet. |
| 107 | Sort By relevance | Implemented | Modrinth relevance index. |
| 108 | Sort By popularity/recent/downloads | Not yet | No sort selector logic yet. |
| 109 | Category Filter | Not yet | Categories not implemented. |
| 110 | Mod Loader filter | PRD-excluded | Loaders deleted. |
| 111 | Reset filter | Not yet | No filter state to reset. |
| 112 | Return | Implemented | Returns Home. |
| 113 | Resource author/downloads/description | Implemented | Result cards + detail dialog. |
| 114 | Resource detail date/screenshots | Not yet | Not fetched/displayed. |
| 115 | Dependencies list/types | Not yet | Dependency resolution/display not implemented. |
| 116 | Compatible-with display | Not yet | Compatibility not fetched/displayed. |
| 117 | Download progress MB/speed | Adapted | MB downloaded/total shown; speed not calculated. |
| 118 | No related resources empty state | Implemented | Toast on empty results. |
| 119 | First Minecraft download from Mojang | Implemented | Owning Microsoft gate, Essential scope, resume/cancel/progress via download module; untested live. |

### Files / .hmod (24)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 120 | Current path display | Implemented | Relative path shown. |
| 121 | External storage directory root | Implemented | External user folder root. |
| 122 | Custom storage path root | Adapted | Game-dir root; arbitrary SAF path not yet. |
| 123 | Up navigation | Implemented | Parent folder button. |
| 124 | Create folder | Implemented | Keyboard name + create. |
| 125 | Add/import file | Adapted | Copies newest file from input drop folder; no SAF picker. |
| 126 | Search files | Implemented | Name filter. |
| 127 | Multi-select mode | Implemented | Toggle + selected count. |
| 128 | Select all | Implemented | Select/deselect all visible. |
| 129 | Delete selected | Implemented | Confirm + recursive delete. |
| 130 | Rename file/folder | Implemented | Keyboard rename with conflict toast. |
| 131 | Delete file/folder | Implemented | Confirm + recursive folder delete. |
| 132 | Favorite folders/path operations | Not yet | No favorites/pin/copy/move operations. |
| 133 | Jump to path | Not yet | No direct path entry. |
| 134 | File size display | Implemented | Human-readable size. |
| 135 | No files empty state | Implemented | No files found card. |
| 136 | .hmod list | Implemented | External hmods folder list. |
| 137 | .hmod enable/disable | Implemented | Rename `.hmod` <-> `.hmod.disabled`. |
| 138 | .hmod delete | Implemented | Delete button. |
| 139 | .hmod add/import | Adapted | Through Files/input drop folder; no picker. |
| 140 | .hmod search | Adapted | Files search applies when browsing; hmod screen has no dedicated search button. |
| 141 | Download Mod (.hmod) button | Adapted | Opens Download screen; no .hmod catalogue yet. |
| 142 | Mod update checks/Update All/updates-only | Not yet | No .hmod update service. |
| 143 | Mod compatibility warnings | Not yet | No .hmod metadata parser/warnings yet. |

### Settings — Video Settings (9)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 144 | Renderer | Stored, not applied | `renderer` `app/src/menu.rs:464`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 145 | Resolution Scaling | Stored, not applied | `resolution_scaler` `app/src/menu.rs:465`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 146 | Force V-Sync | Stored, not applied | `force_vsync` `app/src/menu.rs:466`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 147 | Fullscreen Mode | Stored, not applied | `ignore_notch` `app/src/menu.rs:467`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 148 | Enable Sustained Performance Mode | Stored, not applied | `sustained_performance` `app/src/menu.rs:468`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 149 | Prevent overheating throttling | Stored, not applied | `limit_overheating` `app/src/menu.rs:469`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 150 | Force Renderer to Run on Big Core | Stored, not applied | `force_big_core` `app/src/menu.rs:470`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 151 | Enable Shader Output | Stored, not applied | `shader_dump` `app/src/menu.rs:471`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 152 | Render Distance | Implemented | `render_distance` `app/src/menu.rs:472`. Passed to Horizon as `--render-distance` at Play. |

### Settings — Control settings (20)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 153 | Control Layout Scaling | Implemented (editor) | `button_scale` `app/src/menu.rs:474`. Scales buttons in the control editor preview; in-game overlay not yet injected. |
| 154 | Use All Caps in Button Labels | Implemented (editor) | `button_allcaps` `app/src/menu.rs:475`. Applied to editor button labels; in-game overlay not yet injected. |
| 155 | Virtual Mouse Speed | Stored, not applied | `mouse_speed` `app/src/menu.rs:476`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 156 | Virtual Mouse Scale | Stored, not applied | `mouse_scale` `app/src/menu.rs:477`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 157 | Show Virtual Mouse by Default | Stored, not applied | `mouse_start` `app/src/menu.rs:478`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 158 | Custom Virtual Mouse | Adapted | `custom_mouse` `app/src/menu.rs:479`. Opens Custom Virtual Mouse; selection stored, not yet applied in game. |
| 159 | Enable Gyroscope Control | Stored, not applied | `enable_gyro` `app/src/menu.rs:480`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 160 | Gyroscope Control Sensitivity | Stored, not applied | `gyro_sensitivity` `app/src/menu.rs:481`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 161 | Invert X Axis | Stored, not applied | `gyro_invert_x` `app/src/menu.rs:482`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 162 | Invert Y Axis | Stored, not applied | `gyro_invert_y` `app/src/menu.rs:483`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 163 | Enable Gyroscope Smoothing | Stored, not applied | `gyro_smoothing` `app/src/menu.rs:484`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 164 | Gyroscope Sample Rate | Stored, not applied | `gyro_sample_rate` `app/src/menu.rs:485`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 165 | Joystick Deadzone Scale | Stored, not applied | `deadzone_scale` `app/src/menu.rs:486`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 166 | Disable Gestures | Stored, not applied | `disable_gestures` `app/src/menu.rs:487`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 167 | Disable Double Tap to Swap Items | Stored, not applied | `disable_swap_hand` `app/src/menu.rs:488`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 168 | Long Press Trigger Delay | Stored, not applied | `longpress_trigger` `app/src/menu.rs:489`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 169 | Force GUI Touch Input | Stored, not applied | `force_gui_input` `app/src/menu.rs:490`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 170 | Remap Controller Buttons | Adapted | `remap_controller` `app/src/menu.rs:491`. Opens remapper and captures a physical key; mapping stored, not yet applied in game. |
| 171 | Reset Controller Mapping | Implemented | `wipe_controller` `app/src/menu.rs:492`. Clears stored controller mapping. |
| 172 | Touch Vibration Duration | Stored, not applied | `touch_vibrate` `app/src/menu.rs:493`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |

### Settings — Game Settings (14)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 173 | Version Isolation | Stored, not applied | `version_isolation` `app/src/menu.rs:495`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 174 | Check Libraries After Download | Stored, not applied | `check_libraries` `app/src/menu.rs:496`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 175 | Game Version List Check | Stored, not applied | `verify_manifest` `app/src/menu.rs:497`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 176 | Auto Set Game Language | Stored, not applied | `set_game_language` `app/src/menu.rs:498`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 177 | Set Game Language | Stored, not applied | `game_language` `app/src/menu.rs:499`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 178 | Override Game Language | Stored, not applied | `override_game_language` `app/src/menu.rs:500`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 179 | Custom Info | Stored, not applied | `custom_info` `app/src/menu.rs:501`. Text is saved; engine corner/F3 hook not yet wired. |
| 180 | Quit Launcher | Stored, not applied | `quit_launcher` `app/src/menu.rs:502`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 181 | Open Log Output When Launching Game | Stored, not applied | `enable_log_output` `app/src/menu.rs:503`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 182 | Game Download Source | Stored, not applied | `download_source` `app/src/menu.rs:504`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 183 | Max Download Threads | Stored, not applied | `max_download_threads` `app/src/menu.rs:505`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 184 | Resource Full Name Prefix | Stored, not applied | `resource_full_name` `app/src/menu.rs:506`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 185 | Cache resource images | Stored, not applied | `resource_image_cache` `app/src/menu.rs:507`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 186 | Worker Threads | Implemented | `worker_threads` `app/src/menu.rs:508`. Passed through `HORIZON_WORKER_THREADS` at Play. |

### Settings — Launcher Settings (11)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 187 | Launcher Theme | Implemented | `launcher_theme` `app/src/menu.rs:510`. Dark/light menu palette; Follow System currently renders dark. |
| 188 | Page Opacity | Implemented | `page_opacity` `app/src/menu.rs:511`. Applied to menu panel alpha. |
| 189 | Enable Animations | Stored, not applied | `animation` `app/src/menu.rs:512`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 190 | Animation Speed | Stored, not applied | `animation_speed` `app/src/menu.rs:513`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 191 | Language | Stored, not applied | `launcher_language` `app/src/menu.rs:514`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 192 | Custom Launcher Background Image | Implemented (launcher) | `custom_background` `app/src/menu.rs:515`. Opens background picker; main-menu PNG applied, in-game background stored only. |
| 193 | Fullscreen Mode (Non-Game) | Stored, not applied | `launcher_ignore_notch` `app/src/menu.rs:516`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 194 | Receive Pre-release Updates | Stored, not applied | `accept_prerelease` `app/src/menu.rs:517`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 195 | Check for Updates | Adapted | `check_updates` `app/src/menu.rs:518`. Checks official Horizon nightly release; does not self-update the APK. |
| 196 | Clear Cache | Implemented | `clear_cache` `app/src/menu.rs:519`. Deletes internal cache folder and reports size. |
| 197 | Allow Notifications | Adapted | `allow_notifications` `app/src/menu.rs:520`. Explains Android Settings route; NativeActivity cannot request it directly. |

### Settings — Experimental Settings (8)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 198 | Floating Window Opacity | Stored, not applied | `game_menu_alpha` `app/src/menu.rs:522`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 199 | Game Menu Floating Window Initial Position | Stored, not applied | `game_menu_location` `app/src/menu.rs:523`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 200 | Show real-time FPS | Stored, not applied | `game_menu_show_fps` `app/src/menu.rs:524`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 201 | Real-time Memory Info Display | Stored, not applied | `game_menu_show_memory` `app/src/menu.rs:525`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 202 | Memory Info Prefix Text | Stored, not applied | `game_menu_memory_text` `app/src/menu.rs:526`. Prefix text saved; floating window not yet injected. |
| 203 | Information Refresh Rate | Stored, not applied | `game_menu_refresh` `app/src/menu.rs:527`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 204 | Use Alternative Surface Rendering | Stored, not applied | `use_surface_view` `app/src/menu.rs:528`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |
| 205 | Experimental Patches | Stored, not applied | `experimental_patches` `app/src/menu.rs:529`. Shown and persisted in `config/settings.txt`; engine/launcher effect not yet wired. |

### Controls (52)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 206 | Control Manager list | Implemented | Default + saved layouts. |
| 207 | Long-press layout sets default | Implemented | 600 ms long-press; Default button also present. |
| 208 | Create New Control Layout | Implemented | Creates layout file from default controls. |
| 209 | Import Control Layout | Adapted | Copies .txt/.json from input; JSON reference format not parsed yet. |
| 210 | Search layouts | Implemented | Name filter. |
| 211 | Layout info dialog | Adapted | File/name/version/author/description shown; metadata editing not yet. |
| 212 | Delete layout | Implemented | Default protected; custom file deleted. |
| 213 | Set default layout | Implemented | Persisted setting. |
| 214 | Editor canvas normalized buttons | Implemented | Drag/select in editor. |
| 215 | Editor tip text | Implemented | Gear/tap guidance shown. |
| 216 | Add Button | Implemented | Adds button. |
| 217 | Add Drawer | Adapted | Adds drawer-labelled button; drawer behaviour in game not yet. |
| 218 | Add Joystick | Adapted | Adds joystick-labelled swipeable button; joystick behaviour in game not yet. |
| 219 | Add Sub-Button | Adapted | Adds sub-button; parent/sub behaviour in game not yet. |
| 220 | Edit button name | Implemented | Keyboard rename. |
| 221 | Edit size X/Y | Adapted | Cycles size; separate X/Y sliders not yet. |
| 222 | Edit up to four mappings | Adapted | Primary mapping cycles common keys; four-slot picker not yet. |
| 223 | Orientation Free/Up/Down/Left/Right | Stored, not applied | Cycles and saves; in-game behaviour pending. |
| 224 | Toggleable | Stored, not applied | Saved per button. |
| 225 | Mouse Passthrough | Stored, not applied | Saved per button. |
| 226 | Swipeable | Stored, not applied | Saved per button. |
| 227 | Forward Lock | Stored, not applied | Saved per button. |
| 228 | Force Finger Tracking | Stored, not applied | Saved per button. |
| 229 | Background colour picker | Not yet | No colour selector; editor uses fixed colours. |
| 230 | Stroke colour picker | Not yet | No colour selector. |
| 231 | Stroke width | Stored, not applied | Cycles/saves value. |
| 232 | Corner radius | Stored, not applied | Cycles/saves value. |
| 233 | Button opacity | Implemented (editor) | Editor alpha reflects value; in-game pending. |
| 234 | Visibility In-Game | Stored, not applied | Saved per button. |
| 235 | Visibility In-Menu | Stored, not applied | Saved per button. |
| 236 | Button snapping toggle | Implemented (editor) | Drag snaps to 0.02 grid when enabled. |
| 237 | Snapping distance | Not yet | Fixed grid; no distance setting. |
| 238 | Load layout | Implemented | Reloads saved layout. |
| 239 | Save layout | Implemented | Writes layout file. |
| 240 | Save and Exit | Implemented | Writes and returns. |
| 241 | Save and Share | Adapted | Writes shared file in external folder; no share sheet. |
| 242 | Select Default Control Layout | Adapted | Returns to manager to choose default. |
| 243 | Exit editor unsaved warning | Implemented | Confirm dialog when dirty. |
| 244 | Default layout: Input [-1] | Stored, not applied | Default data recreated; in-game overlay pending. |
| 245 | Default layout: GUI [-2] | Stored, not applied | Default data recreated; in-game overlay pending. |
| 246 | Default layout: PRI [-3] | Stored, not applied | Default data recreated; in-game overlay pending. |
| 247 | Default layout: SEC [-4] | Stored, not applied | Default data recreated; in-game overlay pending. |
| 248 | Default layout: Mouse [-5] | Stored, not applied | Default data recreated; virtual mouse pending. |
| 249 | Default layout: F3/T/F5/TAB | Stored, not applied | Default data recreated; in-game overlay pending. |
| 250 | Default layout: W/A/S/D + centre | Stored, not applied | Swipeable/menu-hidden flags saved. |
| 251 | Default layout: WA/WD/SD/SA diagonals | Stored, not applied | Two-keycode diagonals saved. |
| 252 | Default layout: Jump/ESC/Sneak/E/Ctrl/Alt | Stored, not applied | Default data recreated; in-game overlay pending. |
| 253 | In-game touch overlay rendering/input | Not yet | Engine injection not built; patch 0004 touch-as-mouse only. |
| 254 | Virtual mouse in game | Not yet | Selection/settings stored; engine cursor not built. |
| 255 | Gyro camera control | Not yet | Settings stored; sensor/engine hook not built. |
| 256 | Gestures/long-press/hotbar swap | Not yet | Settings stored; engine touch behaviour pending. |
| 257 | Hotbar detection box | Not yet | No mode/width/height UI or engine hook yet. |

### Keyboard / game menu (20)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 258 | Keyboard Esc/F1-F12/Pause/Insert/Home row | Implemented | Menu keyboard dialog row present; function keys are labels/no text input. |
| 259 | Keyboard number row/backspace/End/PGUp/PGDn | Implemented | Text entry + backspace. |
| 260 | Keyboard Tab/QWERTY/brackets/backslash/numpad divide/multiply | Implemented | Rows present. |
| 261 | Keyboard Caps/A-L/semicolon/apostrophe/Enter/numpad 7-9 | Implemented | Caps/Enter confirm. |
| 262 | Keyboard Shift/Z-M/punctuation/numpad 4-6 | Implemented | Shifted symbols. |
| 263 | Keyboard Ctrl/Alt/Space/arrows/numpad 1-3/0/decimal | Adapted | Space/text keys work; Ctrl/Alt/arrows no text action. |
| 264 | Special-key strip | Adapted | Navigation/numpad keys integrated in rows; no separate strip. |
| 265 | Keyboard Close | Implemented | Closes without confirm. |
| 266 | Keyboard Confirm | Implemented | Submits target value. |
| 267 | Password masking | Implemented | Ely.by password/TOTP masked. |
| 268 | In-game keyboard dialog | Not yet | Menu keyboard only; engine injection pending. |
| 269 | Game menu floating window | Not yet | Settings stored; in-game floating window not built. |
| 270 | Game menu Debug: Force Close | Not yet | No in-game menu. |
| 271 | Game menu Debug: Log Output | Adapted | Launcher Logs screen; in-game log window pending. |
| 272 | Game menu Debug: Send Custom Key Code | Not yet | No in-game key sender. |
| 273 | Game menu memory/FPS toggles | Stored, not applied | Experimental settings saved. |
| 274 | Game menu resolution scaling slider | Stored, not applied | Video setting saved; engine resize pending. |
| 275 | Game menu control toggles | Stored, not applied | Control settings saved. |
| 276 | Game menu replace/edit control layout | Adapted | Launcher manager/editor; in-game replacement pending. |
| 277 | Game menu gyro controls | Stored, not applied | Gyro settings saved. |

### Custom image / About / controller / logs (24)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 278 | Custom background Main Menu target | Implemented | PNG selection applied to launcher. |
| 279 | Custom background In-Game target | Stored, not applied | Selection saved; engine background pending. |
| 280 | Add Background Image | Adapted | Drop PNGs in backgrounds folder; no SAF picker. |
| 281 | Reset background image | Implemented | Clears selected target. |
| 282 | Background empty state | Implemented | Reference-style empty message. |
| 283 | Custom virtual mouse list | Implemented | PNG list/selection saved. |
| 284 | Add Virtual Mouse | Adapted | Drop PNGs in mouse folder; no SAF picker. |
| 285 | Default virtual mouse empty state | Implemented | Reference-style message. |
| 286 | About info page | Adapted | Minecraft/Horizon version/contributors; branding adapted. |
| 287 | About sponsor page | Adapted | Acknowledgement page; no sponsor list. |
| 288 | Sponsor Development button | Adapted | Dialog text; no external sponsor route. |
| 289 | GPL v3 button | Adapted | Shows URL in dialog; no browser intent. |
| 290 | Github button | Adapted | Shows Horizon URL in dialog; no browser intent. |
| 291 | QQ button | Adapted | Explains not part of personal build. |
| 292 | Discord button | Adapted | Explains not part of personal build. |
| 293 | Access link/space | Adapted | Right-side buttons/dialog. |
| 294 | Version name/code/status/last update | Adapted | Version/nightly/status shown; last-update date not shown. |
| 295 | Controller remapper list | Implemented | 17 rows. |
| 296 | Remap capture physical key | Adapted | Captures Android keycode name; gamepad-specific capture/application pending. |
| 297 | Reset controller mapping | Implemented | Clears stored map. |
| 298 | SDL controller backend setting | Not yet | No backend selector; controllers not wired in game. |
| 299 | Log Output screen | Implemented | Tail of latest/shell log. |
| 300 | Share logs from Logs screen | Adapted | Bundled file path. |
| 301 | Open main directory from Logs | Implemented | File browser. |

### Permissions / services / excluded runtime (13)

| # | Item | Status | Evidence / reason |
|---:|---|---|---|
| 302 | Internet permission | Implemented | Declared for auth/downloads/multiplayer. |
| 303 | Network-state permission | Implemented | Declared. |
| 304 | External/all-files storage permission | Adapted | Declared for Settings grant; fallback folder if refused. |
| 305 | Foreground service | Not yet | No service declared/implemented. |
| 306 | Progress service | Not yet | In-process progress only. |
| 307 | Java GUI launcher activity | PRD-excluded | Deleted. |
| 308 | Runtime selector dialog | PRD-excluded | Deleted. |
| 309 | Renderer plugin loader | PRD-excluded | External renderer plugins not built; Horizon backend choice stored. |
| 310 | Bundled JREs | PRD-excluded | Deleted; zero Java/Kotlin app. |
| 311 | Bundled LWJGL/Caciocavallo | PRD-excluded | Deleted. |
| 312 | Authlib-injector/Nide8 | PRD-excluded | Not bundled; Ely.by direct auth only. |
| 313 | Forge installer/OptiFine renamer assets | PRD-excluded | Deleted. |
| 314 | Reference assets/code copied | Implemented | None copied; menu rebuilt in Rust from inventory. |

## Largest unfinished areas

1. In-game touch overlay, virtual mouse, gyro, gestures, hotbar detection and floating game menu are inventoried/configured but not injected into Horizon yet.
2. Many Video/Control/Game/Experimental settings persist but do not yet change engine behaviour; each is marked stored-not-applied above.
3. Download filters/categories/sort/platform/detail/dependencies are partial; world online search needs a configured world platform, local world zip install works in code.
4. File/background/mouse/control import uses drop folders instead of Android SAF/share/browser intents because the app is NativeActivity `hasCode=false`.
5. Appearance is layout-traced, not screenshot-proven; compile and phone behaviour are unproven until Actions + Note 20 test.

## Phone-proven (2026-12-28, Minecraft-10, Note 20 screenshot)

Menu opens, Account screen renders, offline account creation +
selection works ("SSSN" selected). Download, assemble, title screen,
Microsoft/Ely.by live login: NOT proven. The screenshot also proved a
first-run dead end (dismissible ownership dialog + stale toast, import
never detected by the menu); fixed in code the same night, awaiting
compile + phone retest (see STATUS.md / TESTING.md section I).
