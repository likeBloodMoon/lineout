# What Lineout touches

An audio utility sits close to the system, so this page lists everything Lineout reads and
writes. If you find it doing anything not listed here, that is a bug: please report it.

## It never

- installs a driver, a service, a scheduled task or a shell extension;
- asks for administrator rights;
- injects code into other programs;
- sends anything over the network (there is no networking code in the program);
- raises a volume on its own. Volumes change only when you move a slider or press a hotkey
  you configured.

## It reads

- The list of audio devices and the apps playing on them, through Windows Core Audio
  (`IMMDeviceEnumerator`, `IAudioSessionManager2`, `IAudioMeterInformation`).
- Each playing app's executable path and its "File description", to show a name.
- `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`,
  to follow dark or light mode.

## It changes, only when you ask

| You do | Lineout calls | Scope |
| --- | --- | --- |
| Move a device slider or click its speaker | `IAudioEndpointVolume` | Same setting as the Windows volume slider |
| Move an app slider or click its tile | `ISimpleAudioVolume` | Same setting as the Windows volume mixer |
| "Make default" | `IPolicyConfig::SetDefaultEndpoint` | Same as choosing a device in Settings > Sound |
| Route an app | `IAudioPolicyConfigFactory::SetPersistedDefaultAudioEndpoint` | Same as "App volume and device preferences" in Settings |
| "Start with Windows" | one value named `Lineout` under `HKCU\...\CurrentVersion\Run` | Current user only; unticking removes it |

The last two COM interfaces in the table are not documented by Microsoft. They are the ones
the Settings app itself uses, and other open-source mixers have used them for years. Lineout
asks Windows for each by its exact interface ID. If a future Windows build changes them, the
request fails, the feature turns itself off, and the rest of the app keeps working.

## Files it writes

- `%APPDATA%\Lineout\config.toml`: your settings. Created with comments on first run.
- `%LOCALAPPDATA%\Lineout\lineout.log`: errors only, capped at 256 KB.

## When the flyout is closed

Lineout holds no audio interfaces, runs no timers and uses no CPU. It waits for a click on
its tray icon or one of your hotkeys.

## How it is tested

Every push runs, on GitHub's Windows Server 2022 and 2025 machines with a virtual sound card:

- unit tests of the layout, input handling, config and hotkey parsing, including thousands
  of random inputs that must never crash or produce an out-of-range volume;
- tests against the real audio stack: volume and mute round-trips, switching the default
  device and switching back, pinning an app to a device and clearing it. Each test restores
  what it changed and none raises a volume;
- a run of the real program: it is started, its window is clicked and typed into, a second
  process confirms the sound card changed, the flyout is opened and closed sixty times,
  memory is recorded and the program must exit cleanly with nothing in its crash log.

See `.github/workflows/ci.yml` and `scripts/smoke.ps1`.

## Removing it completely

Quit Lineout from its menu, delete `lineout.exe`, and delete the two folders above. If you
ticked "Start with Windows", untick it first (or delete the `Lineout` value from the Run key).
App routes you set stay in Windows' own settings; reset them under Settings > System >
Sound > Volume mixer > "Reset sound devices and volumes for all apps".
