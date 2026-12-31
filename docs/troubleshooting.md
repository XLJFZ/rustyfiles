# Troubleshooting

## rustyfiles closes every time it reopens your tabs

If opening a saved tab makes rustyfiles close, you can open Home once without loading those tabs.

1. Press **Win+R**.
2. Enter `"%LOCALAPPDATA%\rustyfiles\current\rustyfiles.exe" --no-session` and press **Enter**.
   For a portable copy, use the path to its own `rustyfiles.exe` in the quotes.
3. In Settings, search for **When rustyfiles opens**. Choose **Open a new tab** to stop reopening the saved tabs at startup.

Closing this window leaves the saved tabs alone. If you keep **Continue where you left off**, the next normal start will
try them again. After an update or **Restart rustyfiles**, the next normal start can also reopen the windows saved for that restart.

## An FPS overlay is drawn over rustyfiles (RivaTuner, MSI Afterburner)

RivaTuner Statistics Server (RTSS) draws its overlay into every program that uses Direct3D, and rustyfiles is one of them. You can
switch it off for rustyfiles only; it keeps working in your games:

1. Open RivaTuner Statistics Server and press **Add** (the + at the bottom left).
2. Pick `rustyfiles.exe` from `%LOCALAPPDATA%\rustyfiles\current` (the portable copy: from its own `current` folder).
3. With that profile selected, set **Application detection level** to **None**.
4. Restart rustyfiles, the Dock included.
