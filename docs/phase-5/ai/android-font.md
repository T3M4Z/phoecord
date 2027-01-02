# A font of the user's own on Android

Discord's screens are drawn by Android from font files inside its APK, and nothing of ours runs
where they are loaded, so the font is swapped while the APKs are patched
(`phoecord-android-patcher`, `src/font.rs`). **Not tried on a phone**: that the text font's family
is "gg sans" has not been checked against an APK of Discord either (none is in the repository).
The patcher says so when it finds none.

## Phone test plan

| | Step | Pass |
|--:|:--|:--|
| 1 | phoecord.dev/android (or a local site build): choose an obvious font (a monospace one), make the APK | No "None of Discord's text fonts was found" line |
| 2 | Install it over the old one, open Discord | Messages, lists and settings are in the chosen font |
| 3 | The same with a bold file of another look | Names and headings use it |
| 4 | Installer on a PC: Android page, **Choose a font**, install; then **Use Discord's**, install | The font, then Discord's again |
| 5 | Choose a `.zip` renamed to `.ttf` | Refused with a message |

If step 1 shows the line, list the `.ttf` entries of `base.apk` with their family names.
