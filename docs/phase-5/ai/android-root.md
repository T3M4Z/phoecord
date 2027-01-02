# The module for rooted phones

`crates/phoecord-root-module` (Zygisk) and `android/root-module` (both packages). Built by CI; **not
run on a phone or an emulator yet**.

## How it gets in

- Zygisk: before an app's process gives up root's rights, the module checks that it is Discord's main
  process (name and data folder both `com.discord`), reads `lib/libpcl.so` from its own folder, and
  after specialization loads it from a `memfd`. In every other process it is unloaded at once.
- LSPosed: `System.load` of the `libpcl.so` inside the module's APK, in the same process only.
- The loader then waits (up to 2 minutes) for `liblibdiscord_wasm_host.so` and goes on as in the
  patched APK. If the old client runs, the library never comes: one line in the log, nothing done.
- A second copy in the same process (both modules, or a patched Discord) does nothing
  (`PHOECORD_LOADED`).

## Phone test plan

A rooted arm64 phone, Android 9 or later, Discord from the store with Phoenix on (Nitro).

```bash
adb logcat -s PhoeCord
```

| | Step | Pass |
|--:|:--|:--|
| 1 | Install the zip in Magisk (Zygisk on), restart, open Discord | `root module: loaded into Discord`, `alive`, `engine ready, on the bridge`; the PhoeCord row is in Settings |
| 2 | Switch a plugin, restart Discord | It is kept; NoTrack or MessageLogger does its work |
| 3 | Open any other app, watch the log | Not one line of PhoeCord |
| 4 | Disable the module, restart | Discord is as before |
| 5 | The same with KernelSU + ZygiskNext | As 1 |
| 6 | LSPosed: install the APK, scope Discord, restart (zip module off) | As 1 without the `root module:` line |
| 7 | Both modules on | `already in this process, this copy does nothing` once, one PhoeCord |
| 8 | Phoenix switched off (old client) | `start failed: Discord's new client did not start` after 2 minutes, Discord works |

If there is `root module: libpcl.so did not load` or `start failed`, send the lines around it.
