# KainzTools

A toolbox for Windows in one small window: a dashboard you arrange yourself, weather, world clocks, a
calendar that can show your Google Calendar or Cal.com bookings, search for every file on the PC, an app
installer for 130+ apps, an **Ask AI** bar that logs and changes things for you, clipboard history, a color picker, timers and alarms, converters, hardware and network monitors, an internet speed test, a
keyboard and mouse tester, and a screen ruler.

It's one `.exe` (about 17 MB), no installer, no runtime. It draws its own Windows 11 style UI on the CPU,
starts in under 100 ms and sits at 0% CPU while nothing on screen moves.

![Home dashboard](docs/screenshots/home.png)

## Download

Get `KainzTools.exe` from the [latest release](https://github.com/gorpnostic/kainz-tools/releases/latest) and
run it. Windows 10 or 11, 64-bit.

The exe isn't code-signed, so the first time Windows SmartScreen may say it "protected your PC": click
**More info**, then **Run anyway**. You can also build it yourself (below).

## First start

A short setup asks:

1. Your name (for the greeting) and a look: System, Light, Dark or one of four color themes.
2. What you use your PC for (everyday, school, gaming, creative work, coding, PC care), which picks a
   starting set of tools.
3. Which tools to show. Hidden tools are out of the sidebar, search and dashboard; turn them back on any
   time in **Settings > Tools**.
4. Calendar connections (only if you picked the Calendar).
5. Optional extras and Windows integration (start with Windows, Start menu shortcut).

Every step can be skipped, and **Settings > You > Run setup again** brings it back.

<p>
<img src="docs/screenshots/setup.png" width="49%" alt="Setup: name and theme">
<img src="docs/screenshots/setup-tools.png" width="49%" alt="Setup: pick tools">
</p>

## What's inside

| Tool | What it does |
|---|---|
| **Home** | A dashboard of widgets on a grid: clock, weather, calendar, timers, system rings, CPU/GPU/memory graphs, network, speed test, notes, shortcuts to apps/files/sites, clipboard, two-factor codes, app updates, alarms, fitness and calories, action buttons that run your own steps, pictures and more. Several boards (tabs), drag to move and resize, glass or solid cards, background pictures. A living sky behind the greeting follows your real sunrise, sunset, weather and moon |
| **Weather** | Current conditions, hourly and 10-day forecast, feels like, humidity, wind, UV, sun, pressure, visibility; several saved places |
| **Map** | OpenStreetMap you can drag and zoom: search places or paste coordinates, drop pins, measure real distances (great circles, ellipsoid maths), "what's here?", dark map tiles in the dark theme |
| **Time** | Your clock and world clocks with time offsets, day/night, and a "plan a time" slider that moves every clock |
| **Calendar** | Month and year views, week numbers, your country's public holidays, your own events (yearly ones too), days between two dates, and synced Google Calendar / Cal.com events |
| **Find** | Every file and folder as you type: name, path, size, date, real file icons, filters (documents, pictures, audio, video, archives, apps). Works on its own; uses Everything when it's running |
| **Clipboard** | Everything you copy (text, images, files) with the app it came from; pin, search, copy again. Skips what password managers mark private |
| **Color** | Screen color picker with magnifier, every format (HEX, RGB, HSL, OKLCH...), contrast checker, palettes, gradients, exports for CSS / GIMP / Aseprite, and a **Mixer** that mixes like real paint (spectral, blue + yellow = green), like light, or like a screen average, with the spectra drawn and a chromatography strip |
| **Timers / Stopwatch** | Several countdowns at once, each with its own sound (even minimized), a stopwatch with laps; both keep running across restarts. **Ctrl+M** shrinks the app to a small always-on-top card |
| **Alarms** | Alarms once, on chosen weekdays, on a date, monthly or yearly, each with its own sound and snooze; calendar events (birthdays...) can ring too. 16 built-in sounds plus your own files |
| **Fitness** | Workout log like Strong / Hevy: start from a routine, check off sets (weight, reps, last time's numbers beside them) with an automatic rest timer; 55 exercises plus your own, cardio with estimated calories, body weight with a trend, an activity map, streaks and personal bests (estimated 1RM). lb or kg |
| **Calories** | Food diary like MyFitnessPal: breakfast, lunch, dinner and snacks, ~130 common foods, your own foods, recent ones, and an online search of Open Food Facts; daily goal worked out from your profile (or set by hand), protein / carbs / fat, water, a 7-day chart, and workouts from Fitness added back |
| **Calculator / Graphing** | Typed or clicked math with history, a scientific keypad, hex/binary; plot several functions with roots, extremes and intersections |
| **Compressor** | Zip and unzip, shrink a video to a target size (Discord's 10 MB etc.), convert and resize images |
| **Converter** | Length (degrees of latitude / longitude too), mass, temperature, data, time, speed, area, volume and more; **Coordinates** reads any format (decimal, DMS, a Google Maps link) and shows it as DMS, DDM, UTM and a plus code, with distance and heading to a second point |
| **Disk analyzer** | What fills a drive or folder: list, grid, pie, treemap and file types, scanned on every core |
| **Authenticator** | Two-factor codes (TOTP, HOTP, Steam Guard) like Proton Authenticator: add accounts by scanning a QR code on screen, a QR picture, the clipboard or a typed setup key; import from Proton Authenticator, Aegis, 2FAS, Bitwarden and Google Authenticator. Click to copy (kept out of clipboard history), next code shown, hide-codes mode. Encrypted for your Windows account |
| **Apps** | Install, update and uninstall 137 apps with winget: browsers, Steam / Epic / EA / Battle.net, Discord, Slack, OBS, Python, Node, VS Code, Claude Code, Codex and more. Pick several and they install one after another with live progress; packs (Gaming, Developer, Creator, Everyday, Game runtimes) select a set in one click |
| **Hardware** | Live CPU, GPU (NVIDIA details through NVML), memory sticks, disks and system info |
| **Network** | Live traffic, ping to your router and the internet, every adapter, and which apps have connections open |
| **Speed test** | Download, upload, ping, jitter and loaded latency (bufferbloat grade) against Cloudflare, with history |
| **Overlays** | Any dashboard widget as a tiny always-on-top card on your desktop: clock, system rings, CPU / GPU graphs, network, timers, weather and more. Drag them anywhere, small / medium / large, opacity, click-through; they don't steal focus, stay off the taskbar, hide during games and keep updating with the app in the tray |
| **Input test** | Keyboard tester (full size, TKL, 75% and 60% layouts) with rollover and chatter checks; mouse tester with buttons, double-click check, clicks per second and polling rate |
| **Toolbox** | Screen ruler and protractor, a **regex helper** (build a pattern from plain pieces, see what it means in English, test and replace live, copy it for JS / Python / C# / Rust), passwords, file hashes, UUIDs, Base64, Unix time, text tools, QR codes, dice |

The sidebar groups the tools under **Today**, **Health**, **Tools** and **PC**: click a group's name to fold
it (the page you're on stays visible), scroll the list when the window is short, and close it to an icon rail
with the menu button.

Seven themes (System, Light, Dark, Graphite, Slate, Forest, High contrast) plus your own: **Settings >
Appearance > New theme**. A theme is a small JSON file you can send to a friend; drop one on the window to
add it.

<p>
<img src="docs/screenshots/weather.png" width="49%" alt="Weather">
<img src="docs/screenshots/calendar.png" width="49%" alt="Calendar">
<img src="docs/screenshots/alarms.png" width="49%" alt="Alarms">
<img src="docs/screenshots/actions.png" width="49%" alt="Action buttons on the dashboard">
<img src="docs/screenshots/fitness.png" width="49%" alt="Fitness">
<img src="docs/screenshots/calories.png" width="49%" alt="Calories">
<img src="docs/screenshots/speed.png" width="49%" alt="Speed test">
<img src="docs/screenshots/input.png" width="49%" alt="Input test">
<img src="docs/screenshots/disk.png" width="49%" alt="Disk analyzer">
<img src="docs/screenshots/apps.png" width="49%" alt="Apps">
<img src="docs/screenshots/authenticator.png" width="49%" alt="Authenticator">
<img src="docs/screenshots/color.png" width="49%" alt="Color picker">
<img src="docs/screenshots/toolbox.png" width="49%" alt="Toolbox">
</p>

## Ask AI

Tell an AI what you ate, did or need, and it does it in the app: "two eggs and toast, then ran 3 miles",
"wake me at 7:30 on weekdays", "how am I doing this week?". Open it with the **Ask AI** button, `Ctrl+J`,
`Ctrl+Alt+A` from any app, the **Ask AI** widget on Home, or by typing a sentence in the search box.

![Ask AI](docs/screenshots/ask.png)

- **It uses the plan you already pay for**, through the vendor's own command line app: Claude through
  [Claude Code](https://claude.com/claude-code), ChatGPT through [Codex](https://developers.openai.com/codex).
  Install one (the Apps page has both) and sign in once. No API key.
- **Every change is a card with Undo.** Undo takes back just that change and refuses if you've edited the same
  thing since. The list lasts until you quit KainzTools.
- **Model picker:** the pill in the bar. Models, search, favorites, and how hard it thinks. It starts on Sonnet
  with low reasoning, which is quick and plenty for logging.
- **What it can touch:** food, water, workouts, weight, alarms, timers, stopwatch, your own calendar events,
  boards and widgets, weather, a few settings, opening pages. **Not** two-factor codes, the clipboard, files,
  app installs or Action buttons.

### From Claude Code, Codex or any MCP app

`KainzTools.exe --mcp` is an MCP server for the running app (it starts KainzTools in the tray if needed). Once:

```powershell
claude mcp add -s user kainztools -- "C:\path\to\KainzTools.exe" --mcp
```

(**Settings > Ask AI > Copy command** has your real path.) Then, in any Claude Code session: "I had a burrito
for lunch, log it in kainztools". Turn it off with **Settings > Ask AI > Use it from other AI apps**.

## Shortcuts

| Keys | Does |
|---|---|
| `Ctrl+K` | search tools |
| `Ctrl+1` ... `Ctrl+9`, `Ctrl+Tab` | jump to a tool / the next one |
| `Ctrl+J` | Ask AI |
| `Ctrl+M` | mini mode |
| `Ctrl+Alt+A` | Ask AI from any app |
| `Ctrl+Alt+T` | show KainzTools from any app |
| `Ctrl+Alt+C` | pick a color from anywhere on screen |
| `Ctrl+Alt+R` | screen ruler |

The global hotkeys can be turned off in **Settings > Hotkeys**. Starting KainzTools a second time
brings the open one forward.

### Tray icon

KainzTools sits in the notification area next to the clock: click the icon to open it, right-click for
**Pick a color**, **Measure the screen** and **Quit**. By default the X button (and Alt+F4) hides the window
to the tray, so hotkeys and timers keep working; the first time, a note says where it went. With **Start
with Windows** on it starts straight in the tray. Both are toggles in **Settings > Extras** (Tray icon,
Close to the tray); with the tray icon off, X quits as before. If Windows hides new icons, drag it out of
the ^ overflow onto the taskbar.

## Find: with or without Everything

Find doesn't need anything installed. Its own index walks your fixed drives once in the background (around
30 seconds for a few million files), is saved compressed in the data folder, and refreshes every 30 minutes
while you use Find. Searches then take a few dozen milliseconds.

If [Everything](https://www.voidtools.com/) is running, Find uses it instead: always current, plus
Everything's search syntax and regular expressions. **Settings > Find** picks the engine (Automatic,
Built-in, Everything), which drives the built-in index covers, and whether to skip developer folders
(`node_modules`, `.git` and similar).

## Connect a calendar

Both connections are read-only and use **your own keys**: nothing goes through a KainzTools server (there
isn't one). Keys are stored encrypted for your Windows account (DPAPI) in `connections.dat` in the data
folder. Events from 30 days back to 6 months ahead sync every 15 minutes while the app is open and show up
next to your own events, marked with where they came from.

### Google Calendar

Google needs an OAuth client that belongs to you. Once:

1. Open [Google Cloud Console](https://console.cloud.google.com/) and create a project (any name).
2. **APIs & Services > Library**: enable the **Google Calendar API**.
3. **OAuth consent screen** (Google Auth Platform): user type **External**, fill in the app name and your
   email. Under **Audience > Test users**, add your own Google account.
4. **Credentials > Create credentials > OAuth client ID**, application type **Desktop app**.
5. Paste the **Client ID** and **Client secret** into KainzTools (in setup, or **Settings > Connections >
   Google Calendar > Set up**) and click **Sign in with Google**.

Your browser opens Google's sign-in. After you allow read-only calendar access it hands back to KainzTools
on a local port and you're connected. The calendars that are checked in Google Calendar are the ones synced.

While the consent screen is in "Testing", Google ends the sign-in after 7 days and you'll need to click
Sign in again. To avoid that, **publish** the app on the consent screen page. For your own use you don't
need Google's verification; you'll see an "unverified app" warning when signing in.

### Cal.com

In Cal.com go to **Settings > Developer > API keys**, create a key, and paste it into KainzTools
(**Settings > Connections > Cal.com > Set up**). Upcoming and recent bookings appear in the Calendar;
cancelled ones are left out.

## Apps

The Apps page installs through [winget](https://learn.microsoft.com/windows/package-manager/winget/), the
package manager built into Windows 10 and 11 (if it's missing, the page links to App Installer in the Store).
Click cards to select them (or use **Packs**), then **Install**, **Update** or **Uninstall** in the bar at
the bottom. Apps run one at a time, silently, without a console window; installers that need admin rights
show the normal Windows prompt. Leaving the page doesn't stop the queue, and a note pops up when it's done.
Right-click a card for one-off actions. Every id in the list is checked against winget by a test
(`catalog_ids_live`). App icons are fetched once from each app's site (through Google's favicon service),
kept in the data folder under `appicons\` and refreshed monthly; apps without a usable icon get a letter tile.
The **App updates** widget (System category) lists installed apps with a newer version and has an
**Update all** button that queues them on the Apps page; it's also on the System ready-made board.

## Authenticator

Codes for two-factor sign-in, the same kind Google Authenticator, Proton Authenticator or Authy make, so it
works anywhere a site says "use an authenticator app". **Add** offers four ways in: **Scan a QR code on
screen** (open the site's 2FA setup page, click it; every monitor is checked), **Open a QR code picture**,
**Paste** (an `otpauth://` link or a copied QR picture; Ctrl+V on the page works too) and **Enter a setup
key**. Dropping a QR picture or an export file on the page imports it.

- **Moving in:** unencrypted exports from Proton Authenticator, Aegis (plain JSON), 2FAS, Bitwarden (JSON),
  any text file of `otpauth://` links, and Google Authenticator's "Transfer accounts" QR. Password-protected
  backups are detected and you're told to export them without a password.
- **Moving out:** right-click a card for **Show QR code** (scan it with your phone), or **...** > **Export**
  for a text file of `otpauth://` links. That file isn't encrypted; the dialog says so.
- **Using it:** click a card to copy its code. Copies carry Windows' "don't keep this" flags, so Win+V history,
  the cloud clipboard and KainzTools' own Clipboard page skip them. The ring counts down; the code turns red in
  its last 5 seconds and the next one is shown alongside. The eye button hides codes until you point at a card.
- **Storage:** `authenticator.dat` in the data folder, encrypted with DPAPI for your Windows account (the same
  way browsers protect saved passwords), with the previous version in `authenticator.dat.bak`. Nothing is
  sent anywhere. Copied to another PC or account it can't be opened, and KainzTools sets it aside rather
  than overwriting it. Codes depend on the PC clock being right (Windows syncs it by default).
- Service icons reuse the Apps page's icons (Discord, Steam, GitHub, Epic, Proton...); others get a letter.
- **Widget:** Home > Customize > Add widget > Productivity > **Authenticator** shows your codes on a board;
  click one to copy it. It has its own hide-codes switch and a filter (e.g. `github` shows only matching
  accounts). Codes are hidden in the Add widget preview.

## Alarms and sounds

**Alarms > Add an alarm** opens with the time box ready: type the time the way you'd say it (`10:32pm`,
`6pm`, `18:30`, `noon`) and, if you like, when it repeats (`6pm weekdays`, `10:32pm every day`, `7am mon wed
fri`, `9am dec 25`, `8pm every year on mar 3`), then press Enter. The arrow in the box lists times every 15
minutes to click instead, and AM / PM sits next to it. Times follow the 12h / 24h switch on the Time page.
The rest of the editor shows and fine-tunes what you typed: a name, and how it repeats: **Once**, **Days** (any weekdays, with
Every day / Weekdays / Weekends shortcuts), a **Date**, **Monthly** (same day each month, the last day in
short months) or **Yearly**. Each alarm has its own sound and snooze length; right-click a card to edit,
duplicate or delete it. Once and Date alarms switch themselves off after ringing.

- **Ringing:** a banner at the top of the window with **Snooze** and **Dismiss**, the taskbar button flashes,
  and a Windows notification pops up. The tray menu gets **Stop the alarm**. Alarms keep ringing while the
  window is hidden in the tray; they stop by themselves after **Settings > Timers and alarms > Alarms ring
  for** (5 minutes by default). An alarm missed while KainzTools was closed shows a note when it starts
  (within 12 hours).
- **Calendar reminders:** on the Calendar, the bell next to one of your own events picks when it rings: at
  the time, 5 / 15 minutes, an hour, a day or a week before (all-day events ring at 9:00). Yearly events like
  birthdays ring every year. They're listed under **Calendar reminders** on the Alarms page.
- **Sounds:** 16 built in (Gentle: chime, temple bell, marimba, kalimba, harp, music box, sunrise; Bright:
  steel drum, doorbell, ping, crystal, soft pulse; Loud: digital clock, retro, alert, buzzer), made by code
  inside the exe and levelled to the same loudness. **Add a sound file...** in any sound list imports your
  own (wav, mp3, m4a, aac, wma, flac, mp4 audio; up to 40 MB, the first 2 minutes are used) into the
  data folder's `sounds\`. Pick the default in **Settings > Timers and alarms > Sound**, and override it per
  alarm, per timer (the note button on a timer card) or for the next timer (the note button by the name
  box). Click a sound to hear it; the volume setting applies to all of them.
- **Widget:** Home > Customize > Add widget > Time > **Alarms** lists the next alarms with on/off switches.

## Home's sky and greeting

- **Living sky:** the top of a board that starts with the Greeting widget shows the sky outside right now:
  stars and the real moon phase at night, sunrise and sunset colors, a sun that moves, clouds from the
  weather. It uses the place picked on the Weather page (without one, sunrise 7:00 and sunset 19:00), and
  steps aside for a background picture.
- **Your day:** under the date, the next event or holiday within 3 days and the next alarm within 16 hours.
- Turn either off in Home > Customize > the Greeting widget's settings.

## Action buttons

The **Actions** widget (Home > Customize > Add widget > Tools) is a grid of buttons that each run a list
of steps, like Shortcuts on an iPhone. Steps: open a file, folder or app; open a website (or any link, such
as `steam://` or `discord://`); run a command (hidden, or in a console window); open a KainzTools tool;
start a timer; copy text; a media key (play/pause, next, previous, mute, volume); play a sound; wait; lock
the PC. Paths and commands understand `%USERPROFILE%`-style variables.

Click **Customize**, pick the widget, then **New action** or **Templates** (Focus 25, Play / pause,
Screenshots, Game night, Pick a color, Morning, Downloads, Lock PC). The editor sets the name, color, icon
and steps (reorder them with the arrows), **Try it** runs it, and **Ask before running** adds a confirmation.
Right-click a button to run or edit it; hovering shows its steps. A button shows a spinner while it runs,
then a check mark, or a ! when a step failed.

## Fitness

- **Start workout** begins an empty one; the play button on a routine starts it with each exercise's sets
  filled in from last time. Type the weight and reps, click the circle to check a set off, and the rest
  timer starts (pick its length, or turn it off, with the **Rest** button; -15 / +15 / Skip on the pill at
  the bottom; a chime plays when it's up). **Finish** keeps the checked sets.
- **Log cardio**: run, walk, cycle, swim, row or other, with time and optional distance; calories are
  estimated from the activity (MET) and your body weight, and you can overwrite them.
- **Log weight** (or click the body weight card) keeps a weigh-in per day. lb or kg is switched in that dialog.
- Click a history row for the details, **Save as routine** or **Delete**; right-click routines and history
  for more.

## Your profile

Your name at the top of the sidebar opens **Profile**: name, birthday, sex, height, weight and goal weight, aim,
activity, diet, foods to avoid, wake-up and bed time, workouts a week, and units (lb/kg, °F/°C, 12/24-hour). First-run
setup asks for the basics too. Everything is optional, saves by itself and stays in `state.json` on this PC.

![Profile](docs/screenshots/profile.png)

| Used in | For |
|---|---|
| Fitness | workouts done out of your weekly goal, distance to your goal weight, lifts against your own weight, easy cardio heart rate, calories burned |
| Calories | the daily calorie goal (Mifflin-St Jeor) and water goal, following each weigh-in while **Use as my daily goals** is on |
| Calendar, Home | your birthday, the greeting, "Bed in 40 min" in the last hour before bedtime |
| Alarms | new alarms start at your wake-up time; **Add alarm** makes a weekday one |
| Weather, Time | units |
| Ask AI | diet, allergies, goals and routine, when you ask it something they matter for |

Under 18 the calorie goal never drops below what keeps your weight, and BMI is only shown from 20. A calorie goal you
set by hand is left alone unless you turn the switch on.

## Calories

- The **+** on a meal (or **Add dinner**) opens the food search: My foods, Recent and ~130 common foods
  match as you type. Press **Enter** or **Online** to search Open Food Facts (packaged foods, brands);
  that's the only time anything leaves your PC. Pick a food, set servings or grams, **Add**.
- **Quick add** logs calories (and macros if you know them) without a food, and can save it to My foods.
- Click an entry to change the amount, right-click to log it again, save it to My foods or delete it.
- **Goal**: *Work it out for me* uses your sex, age, height, weight, activity and aim (lose about 1 lb / 0.5 kg a week,
  keep, gain slowly) with the Mifflin-St Jeor formula; *Set it myself* takes a number. Pick a macro split and
  a water goal. With **Workouts** on, calories burned in Fitness are added to what's left.
- The arrows by **Today** walk through earlier days; click a bar in **Last 7 days** to jump to that day.

## Overlays

- **Add overlay** (or a quick pick on the empty page) opens the widget library; the new overlay appears in the
  top-right corner of your screen, under the ones already there.
- Drag an overlay to move it. Right-click it to open its settings here: size, position (click the little screen
  or snap to a corner), opacity, click-through, the widget's own options and accent.
- With nothing selected, the panel has the switches for all of them: **Show overlays**, and **Hide during
  games** (any full-screen app or presentation; checked once a second).
- Notes, Quick math and Find files take focus when clicked so you can type; the rest never take it from the
  app you're in.

## Map, coordinates and the color mixer

- **Map:** drag to move, scroll to zoom, double-click to zoom in. Right-click a spot to drop a pin, measure
  from it, copy its coordinates, look up what's there or open it in the Converter. The ruler button measures:
  click points, the total and each leg show along great-circle lines (Vincenty's formula on WGS84, to the
  millimetre). Tiles are cached in the data folder (`map\`) for 14 days, downloaded two at a time and only
  for what's on screen, as the OpenStreetMap tile policy asks.
- **Converter > Coordinates:** paste `48.8584, 2.2945`, `48°51'30"N 2°17'40"E`, `N 48 51.504 E 2 17.670` or a
  Google Maps link. Every row copies on click; **Show on map** opens both points with the line between them.
- **Color > Mixer:** up to six paints with parts. *Paint* turns each colour into a smooth reflectance
  spectrum (Burns' LHTSS, 36 bands, D65 light) and mixes them with Kubelka-Munk, the model paint makers use,
  weighting each paint by its luminance as a stand-in for tinting strength (like spectral.js). An unmixed
  paint comes back exactly. *Light* adds lamps, *Screen average* is what most apps do. The chromatography
  strip is a simulation: each pigment's travel (Rf) comes from where it absorbs light.
- **Toolbox > Regex helper:** uses Rust's `regex` engine, so lookarounds and backreferences aren't
  supported (it says so in plain words when you try one).

## Size (and Linux / Wine)

**Settings > Size** scales text and controls (75-250%). **Ctrl+plus**, **Ctrl+minus** and **Ctrl+0** work
anywhere and are remembered. On Windows, *Auto* is 100% (Windows scales for your display already). Under
Wine / Proton, which always reports 96 DPI, *Auto* guesses from the screen height: 200% at 1900 px and up,
150% at 1550 px and up. Setting Wine's own DPI (`winecfg` > Graphics > Screen resolution) works too.

## Extras

| Extra | Needed for | Without it |
|---|---|---|
| [FFmpeg](https://ffmpeg.org/) | Compressor's video shrinking and video conversion | zips, images and everything else still work |
| [Everything](https://www.voidtools.com/) | the always-current Find engine | Find uses its own index |

Setup and **Settings > Extras** can install them with `winget` (when your PC has it) or open their
websites. FFmpeg is found in `C:\ffmpeg\bin`, winget's install folder, or on `PATH`.

## Privacy

No accounts, no telemetry, no ads. KainzTools only goes online for what you ask it to show:

| What | Goes to | Sends |
|---|---|---|
| Weather | Open-Meteo (`api.open-meteo.com`, `geocoding-api.open-meteo.com`) | the place you look up, or its coordinates |
| "Use my location" place name, Map's "What's here?" | OpenStreetMap Nominatim | the coordinates from Windows location, or the spot you right-clicked |
| Map tiles | OpenStreetMap (`tile.openstreetmap.org`) | which map squares are on screen (so roughly where you're looking); cached for 14 days |
| Map search | Open-Meteo geocoding | the place name you searched for (pasted coordinates never leave the PC) |
| Public holidays | Nager.Date | your country code and the year |
| Speed test | Cloudflare (`speed.cloudflare.com`) | test data, only when you start a test |
| Network page | your router and 1.1.1.1 | ping (ICMP echo), only while the page is open |
| Calendar sync | Google / Cal.com | your own keys, only if you connected them |
| Apps page | Microsoft's winget source, then each app's own download site | which apps are installed is checked on this PC; downloads happen only when you install |
| Apps icons | Google's favicon service (`t2.gstatic.com`, sent each app's homepage address), a few straight from GitHub / gimp.org / 7-zip.org | first visit to the Apps page, then once a month; nothing about you or your PC |
| Calories food search | Open Food Facts (`search.openfoodfacts.org`) | the words you searched for, only when you press Enter or **Online** |
| Ask AI | Anthropic (Claude) or OpenAI (ChatGPT), through their own app on your PC | your message, the chat, and whatever the AI looks up to answer (food log, workouts, your profile, alarms, calendar events, widget text...); only when you use it |
| Check for updates | GitHub API | nothing personal, only when you click it |

Everything else stays in the data folder, `%LOCALAPPDATA%\KainzTools`: settings and history in
`state.json`, your themes, dashboard pictures, clipboard items you chose to keep, the Find index.
**Settings > About > Data folder** opens it. Delete the folder to reset KainzTools.

## Build from source

Needs [Rust](https://rustup.rs/) with the MSVC toolchain (Visual Studio Build Tools, "Desktop development
with C++").

```powershell
git clone https://github.com/gorpnostic/kainz-tools
cd kainz-tools
cargo build --release
.\target\release\KainzTools.exe
```

## Development

- **Don't run `cargo fmt`.** There's no rustfmt.toml and the code uses long (~200 column) lines, so it
  would rewrite every file.
- `KT_DATA=<dir>` moves the data folder; tests and screenshots use a throwaway one.
- `cargo test --release` runs the unit tests (calculator parser, dates, colors, keyboard layouts,
  dashboard layout, Find index search + save/load, calendar sync parsing, PKCE, DPAPI, shortcut file, ...).
  Tests that touch the network or the disk are `#[ignore]`d; run one with
  `cargo test --release -- --ignored <name> --nocapture`: `weather`, `holidays`, `everything_live`,
  `monitor_live`, `diskscan_live` (`KT_SCAN=<folder>`), `jobs` (`KT_JOBTEST=<empty dir>`), `speed_live`,
  `ping_live`, `index_live` (walks C:), `calsync_live` (fake keys, checks the error messages),
  `extras_detect` (detection only, installs nothing), `apps_live` (what's installed + a fake-id install,
  changes nothing), `catalog_ids_live` (every Apps id exists in winget, ~50 s), `icons_live` (fetches every app icon into
  `KT_DATA`, ~15 s), `store_live` (Authenticator file round trip, `KT_DATA=<empty dir>`), `screen_live`
  (counts QR codes on your screens right now), `make_ico` (regenerates `assets/app.ico`), `dump_wavs`
  (writes every built-in sound to `KT_SOUNDS_OUT`), `decode_live` (decodes the file in `KT_DECODE_IN`),
  `state_parses` (`KT_STATE=<copy of a state.json>`: run it after changing any saved setting; a file that no
  longer parses resets everything to defaults). `KT_TILES=<dir>` moves the Map's tile cache (screenshot runs
  share one so they don't download the same tiles again). `KT_SKY=night|sunrise|day|cloudy|sunset` fixes
  Home's sky in `--demo` runs.
- **Screenshots with no window on screen:** `KainzTools.exe --shot out.png --page <slug> [--theme
  dark|light|graphite|slate|forest|contrast] [--demo] [--size 1280x820] [--tab N] [--setup N] [--wait
  frames]`. `--demo` fills pages with made-up data (24-hour clock; `KT_H12=1` for 12-hour), `--setup N` opens the setup wizard at step N (0-6),
  `--input "c x,y; w 10; t text; k ctrl+K"` drives the hidden window with synthetic clicks, keys and
  typing. Screenshot and `--demo` runs never run winget: Apps jobs only queue. `--page home --tab 8` (or `9`) lays out every widget at its smallest (or default) size, for checking cramped layouts; `--page overlays --tab 0/1/2` is the Overlays page (none selected / one selected / empty). `--overlay-test --demo --page overlays --tab 0` (no `--shot`) opens real overlay windows parked off-screen at x = -9000, next to a running copy, to capture with `PrintWindow`. `sh tools/shots.sh <out-dir> [dark|light]` shoots every page.
- **Ask AI:** `--ask 1..6` opens the bar in a screenshot run (1 empty, 2 a chat, 3 the picker, 4 an error,
  5 waiting, 6 nothing installed). With `--demo` it never calls an AI; without it, it does. `KT_PIPE=<name>`
  gives a test copy its own pipe, for the app and for `--mcp`. `KT_CODEX_ARGS=a|b|c` adds Codex arguments (to
  point it at a stand-in server).
- **Release build:** `pwsh tools\release.ps1` builds an exe with no local paths in it (a plain release build
  keeps your user folder in panic messages), checks that, and prints the SHA-256.
- **Performance:** `KTM_LOG=<file>` logs startup timing, `KTM_FRAMES=1` adds per-frame milliseconds. Pages
  cost 2-8 ms per frame at 1280x820 on the CPU rasterizer and only repaint when something changes.
- **Layout:** `src/main.rs` args + single instance · `ai/` Ask AI (`mod.rs` runs tools and undoes them, `tools.rs` the tools, `engine.rs` runs the Claude / Codex CLI, `serve.rs` the pipe + MCP server), `ui/ask.rs` the bar · `ui/art.rs` the colored icons (weather, Ask AI; `python tools\icons\make.py` redraws `assets/icons.png`) · `backend.rs` winit/softbuffer loop · `raster.rs` CPU
  rasterizer · `app.rs` shell (title bar, search, nav, state) · `ui/*.rs` one file per tool, `ui/setup.rs`
  the setup wizard (its panels are reused in Settings), `ui/dash/` the dashboard (`actions.rs` the Actions widget, `sky.rs` the living sky) · `ui/alarms.rs` alarms + calendar reminders, `ui/sounds.rs` the sound picker, `ui/fitness.rs` workouts, `ui/profile.rs` your profile (goals, birthday, diet), `ui/calories.rs` the food diary + Open Food Facts search, `ui/overlays.rs` overlay windows + their page (the windows are egui immediate viewports, opened and painted by `backend.rs`), `ui/map.rs` the Map (tile threads + cache), `ui/geo.rs` coordinate parsing / formats / UTM / plus codes / Vincenty, `ui/mixer.rs` the spectral paint mixer, `ui/rx.rs` the regex helper · `sys/` Windows and
  network code (`fileindex.rs` Find's own index, `everything.rs` Everything IPC, `calsync.rs` Google /
  Cal.com sync, `apps.rs` the Apps catalog + winget queue, `tray.rs` the tray icon + menu, `sounds.rs` the built-in sound synths + Media Foundation decoding + playback, `alarm.rs` the thread that rings timers and alarms on time, `otp.rs` Authenticator codes + imports + QR + storage, `extras.rs` winget installs + autostart + shortcut, `speedtest.rs`, `monitor.rs`,
  `diskscan.rs`, `update.rs`) · `build.rs` puts `assets/app.ico` into the exe.

## Status

0.1.3, December 2026. Every page is used daily on Windows 11 and screenshot-tested in dark and light.

Tested live: the Find index (3.5M files on C: in 32 s, searches 20-65 ms, 66 MB on disk), Google and
Cal.com error handling against the real APIs with fake keys, the OAuth loopback redirect, DPAPI round
trips, Start menu shortcut creation, extras detection.

Apps: detection ran live (49 catalog apps found in 1.5 s) and the job pipeline ran end to end on a package
id that doesn't exist; no real install or uninstall has been run yet. Frame cost ~2.1 ms with 137 cards.

Not tested yet: a full Google sign-in and Cal.com sync with real keys (requests, parsing and errors are
covered; the happy path needs real credentials), the winget installs themselves (only detection ran),
start with Windows across a real reboot.

Authenticator: codes match the RFC 4226 / 6238 test vectors (SHA-1, SHA-256, SHA-512, HOTP); link, Google
export, Aegis / 2FAS / Proton / Bitwarden parsing and QR decoding have tests; the encrypted file round trip
ran live. A screen scan of two monitors takes ~0.5 s. Not yet tried against a real site's QR on screen or a
real export from each app (the formats were built from their documented shapes). Frame cost ~2.6 ms,
repainting 10 times a second for the rings.

Tray: tested by messages to a test instance started with `--minimized` (icon registered, window stays
hidden, WM_CLOSE hides instead of quitting and saves state, the menu's Quit exits). The menu itself and the
first-close note were not opened in testing; check them by hand.

Alarms, sounds and actions: repeat rules (weekdays, dates, month ends, Feb 29), reminder times
and every built-in sound (level, no clicks at the loop point) have tests; the sounds were checked by
loudness (-11 to -16.5 LUFS) and spectrograms; mp3 and m4a decoding ran live (~0.07 s each). Pages were
checked in screenshots, dark and light. Not tested by hand yet: hearing the sounds, an alarm firing with the
window in the tray, the tray's Stop item, importing a file through the picker, and the media key, lock and
run-command steps (they'd act on the real desktop, so tests skip them).

Fitness and Calories: the volume / streak / 1RM math, goal formula, the built-in food table (macros add up
to the calories) and the Open Food Facts reply parsing have tests; the search endpoint was checked live with
a generic query. Pages and dialogs were checked in screenshots, dark and light. Not tested by hand yet:
hearing the rest chime, and a search from the app itself (Open Food Facts allows ~10 searches a minute, so
it only searches on Enter).

Overlays: the windows ran live in a test copy, parked off-screen: all of them open, paint and keep updating
(clock, graphs, timers), with the right window styles (tool window, topmost, no-activate, layered only below
100% opacity). Mouse events reach each overlay's input. Not tested by hand yet: a real click and drag on an
overlay (synthetic clicks don't work on a window the real cursor isn't over), the DWM rounded corners on
screen, and hide-during-games with a real game.

Size: 150% checked in a screenshot. The Wine detection and the Auto guess have not run under Wine here.

Map, coordinates, mixer, regex: the maths has tests against outside references (Vincenty's own 1975 example
to 1 cm, UTM against Snyder's USGS series to 1 cm, plus codes, every coordinate format both ways; every
mixer spectrum reproduces its colour, blue + yellow paints green; every ready-made regex matches its sample).
Tiles, search and fly-to ran live in screenshots, dark and light. Not tested by hand yet: dragging and wheel
zoom on the real window, Windows location on the Map, and the chromatography animation (screenshots show
its last frame).

Ask AI: ran live with Claude in the bar (food + workout from one sentence) and from a real Claude Code session
over MCP (food, water and a timer; 3-9 ms per call). The ChatGPT side ran through the real Codex CLI but against
a stand-in server, not a real GPT model. Undo has tests. Not tested by hand yet: `Ctrl+Alt+A` from another app,
and the microphone button (it opens Windows voice typing, Win+H).

## Ideas

- Calendar: edit synced events, more providers (Outlook, iCal URL), import an .ics
- Find: watch the disk between index refreshes (USN journal), drag results into other apps
- Sens converter for games, OCR snip
- Map: routes (needs a routing service), GPX import, offline areas
- Speed test: pick a server, a lighter test for metered connections
- Disk analyzer: nested treemap, delete to recycle bin, compare two scans
- Hardware: CPU temperature (needs a driver), AMD / Intel GPU details

## License

MIT, see [LICENSE](LICENSE). Made by Kainz.

The Claude and OpenAI logos in the model picker belong to Anthropic and OpenAI.
