# Fallos pendientes conocidos (`rustdecoder` en CI)

Estado: **Pendiente** (job no bloqueante).  
No se ha modificado `crates/rustdecoder` ni se ha desactivado ninguna de sus pruebas.

- **Referencia histórica inicial de CI:** Run `51901843819`, Job `160466891971` (`cargo test -p rustdecoder --no-fail-fast`) — commit `48ed10a6` (rama `hardening/safety-reliability`).
- **Última corrida completada de CI:** Run `52064053900` / Job `160983481580` (`main`) y Run `52065792832` / Job `160988984259` (`v0.7.1`) — commit `5251e415`. Fallaron **`audio_codecs`, `gpu_av1`, `player` y `present`**; **`prores` pasó**.
- **Entorno CI:** `windows-latest`, FFmpeg `7.1.1`
- **Job bloqueante principal:** `Build & unit tests (Windows)` — **en verde** (excluye `rustdecoder`).

## Resumen de targets fallidos en CI

| Target | Resultado en CI | Pruebas fallidas | Causa exacta según el log de CI |
| --- | --- | --- | --- |
| `audio_codecs` | `14 passed; 1 failed` | `mp3_mkv` | `length 143519 vs 145105` (desfase en frames devueltos por `ffmpeg`) |
| `gpu_av1` | `9 passed; 12 failed` | 12 pruebas SVT-AV1 / rav1e | `Unknown encoder 'libsvtav1'`, `Unknown encoder 'librav1e'`, `Unrecognized option 'svtav1-params'` |
| `player` | `12 passed; 8 failed` | 8 pruebas de `seek_*` (`dnxhr`, `h264`, `hevc`, `prores`) | Sin adaptador GPU hardware / D3D11 en `Microsoft Basic Render Driver` (`0x887A0004`) |
| `present` | `8 passed; 1 failed` | `hlg_grey_is_tone_mapped` | Sin adaptador decodificador en `Microsoft Basic Render Driver` (`0x887A0004`); resultado `grey 0 and 0` |
| `prores` | Pasó en última corrida (`5251e415`) · Histórico: `12 passed; 1 failed` (`51901843819`) | `prores_speed_1080p_hq` (intermitente) | Histórico: `too slow: 7.98414887407222` (sensible a la carga del runner CI; puede repetirse) |

## Detalle exacto por target (según el log de CI)

### 1. `audio_codecs` (`14 passed; 1 failed`)
- **Prueba:** `mp3_mkv` (`crates\rustdecoder\tests\audio_codecs.rs:157:5`)
- **Log exacto:**
  ```text
  cd_mp3.mkv: MP3 48000 Hz 2 ch; ours 143519 frames from 0.000000 s, ffmpeg 145105 frames (start -0.023000 s); max abs diff 3.054e-5, rms 1.572e-5; best alignment shift -1633 frames
  thread 'mp3_mkv' (3500) panicked at crates\rustdecoder\tests\audio_codecs.rs:157:5:
  length 143519 vs 145105
  ```

### 2. `gpu_av1` (`9 passed; 12 failed`)
- Todas las 9 pruebas `libaom_*` pasaron en CI.
- **6 pruebas SVT-AV1** (`decode_speed_1080p`, `seek_to_a_key_frame`, `svt_10_bit_mp4`, `svt_10_bit_webm`, `svt_default_mp4_8_bit`, `svt_default_webm_8_bit`) — `crates\rustdecoder\tests\gpu_av1.rs:60:5`:
  ```text
  Unknown encoder 'libsvtav1'
  Error selecting an encoder
  Error opening output files: Encoder not found
  ffmpeg could not make ...
  ```
- **1 prueba rav1e** (`rav1e_defaults`) — `crates\rustdecoder\tests\gpu_av1.rs:60:5`:
  ```text
  Unknown encoder 'librav1e'
  Error selecting an encoder
  Error opening output files: Encoder not found
  ffmpeg could not make av1_rav1e.mp4
  ```
- **5 pruebas con parámetros SVT-AV1** (`svt_film_grain`, `svt_random_frame_sizes_reference_scaling`, `svt_superres_fixed`, `svt_superres_random`, `svt_tiles_720p`) — `crates\rustdecoder\tests\gpu_av1.rs:60:5`:
  ```text
  Unrecognized option 'svtav1-params'.
  Error splitting the argument list: Option not found
  ffmpeg could not make ...
  ```

### 3. `player` (`12 passed; 8 failed`)
- **4 pruebas `dnxhr` y `prores`** (`dnxhr::seek_lands_on_the_right_picture`, `dnxhr::seek_then_play_on`, `prores::seek_lands_on_the_right_picture`, `prores::seek_then_play_on`) — `crates\rustdecoder\tests\player.rs:53:41`:
  ```text
  called `Result::unwrap()` on an `Err` value: Gpu("no hardware adapter (Microsoft Basic Render Driver: The specified device interface or feature level is not supported on this system. (0x887A0004))")
  ```
- **4 pruebas `h264` y `hevc`** (`h264::seek_lands_on_the_right_picture`, `h264::seek_then_play_on`, `hevc::seek_lands_on_the_right_picture`, `hevc::seek_then_play_on`) — `crates\rustdecoder\tests\player.rs:53:41`:
  ```text
  called `Result::unwrap()` on an `Err` value: Gpu("no adapter decodes this stream (Microsoft Basic Render Driver: GPU: D3D11CreateDevice: The specified device interface or feature level is not supported on this system. (0x887A0004))")
  ```

### 4. `present` (`8 passed; 1 failed`)
- **Prueba:** `hlg_grey_is_tone_mapped` (`crates\rustdecoder\tests\present.rs:258:5`)
- **Log exacto:**
  ```text
  skipped: no adapter decodes this stream (Microsoft Basic Render Driver: GPU: D3D11CreateDevice: The specified device interface or feature level is not supported on this system. (0x887A0004))
  skipped: no adapter decodes this stream (Microsoft Basic Render Driver: GPU: D3D11CreateDevice: The specified device interface or feature level is not supported on this system. (0x887A0004))
  HLG codes 724 (~0.75) and 940 (1.0): grey 0 and 0
  thread 'hlg_grey_is_tone_mapped' (7064) panicked at crates\rustdecoder\tests\present.rs:258:5:
  0
  ```

### 5. `prores` (pasó en última corrida `5251e415` · histórico: `12 passed; 1 failed`)
- **Estado actual:** en la última corrida completada del CI (commit `5251e415`: Run `52064053900` / `52065792832`), **`prores` pasó**. Se conserva el registro histórico inferior porque la prueba de umbral de velocidad (`prores_speed_1080p_hq`) depende de la carga del runner de CI y puede volver a fallar de forma intermitente.
- **Prueba (histórico Run `51901843819`):** `prores_speed_1080p_hq` (`crates\rustdecoder\tests\prores.rs:421:13`)
- **Log exacto:**
  ```text
  1080p 422 HQ (0.97 MB per frame, 193 Mbit/s at 25 fps): 1 thread(s): 9.1 fps
  1080p 422 HQ (0.97 MB per frame, 193 Mbit/s at 25 fps): 4 thread(s): 7.3 fps
  1080p 422 HQ (0.97 MB per frame, 193 Mbit/s at 25 fps): 8 thread(s): 9.0 fps
  1080p 422 HQ (0.97 MB per frame, 193 Mbit/s at 25 fps): 4 thread(s): 8.0 fps
  thread 'prores_speed_1080p_hq' (6592) panicked at crates\rustdecoder\tests\prores.rs:421:13:
  too slow: 7.98414887407222
  ```

## Comparación con la base `953c3fc0`

- `git diff --stat 953c3fc0..HEAD -- crates/rustdecoder Cargo.toml` devuelve **0 cambios**: el código de `crates/rustdecoder` y `Cargo.toml` en `hardening/safety-reliability` es idéntico al de la base `953c3fc0`.
- En CI, el commit base `953c3fc0` no ejecutaba `rustdecoder` (el job no bloqueante se añadió posteriormente en `hardening/safety-reliability`).
- Comprobación local ejecutada en un worktree temporal detached de `953c3fc0` (equipo con `ffmpeg 9.1-full_build` que incluye `libsvtav1` y `librav1e`, CPU AMD Ryzen 5 4600G con 12 hilos y GPU AMD Radeon RX 6600):
  - `audio_codecs::mp3_mkv`: **ok** (`ours 143519 frames from 0.000000 s, ffmpeg 144000 frames (start 0.000000 s); max abs diff 3.043e-5, rms 1.569e-5; best alignment shift -528 frames`). Nótese que nuestro decodificador devolvió exactamente `143519` frames en ambos entornos; la diferencia observada en CI provino de los frames reportados por FFmpeg `7.1.1` (`145105`, `start -0.023000 s`).
  - `prores::prores_speed_1080p_hq`: **ok** (`1 thread(s): 18.9 fps`, `4 thread(s): 63.7 fps`, `8 thread(s): 75.7 fps`, `12 thread(s): 76.4 fps`).
  - Las pruebas `gpu_av1`, `player` y `present` en CI no se compararon 1:1 en `953c3fc0` local porque el entorno local difiere del runner CI (`ffmpeg 9.1-full_build` con `libsvtav1`/`librav1e` y GPU hardware frente a FFmpeg `7.1.1` sin esos codificadores y `Microsoft Basic Render Driver`).

---

## Errores de ventana en GPUI al redimensionar o mover (no bloqueantes)

Estado: **Pendiente / conocido** (no bloqueante).

- **Observado en:** pruebas aisladas de `v0.7.1` en la rama `hardening/v0.7.1-branding-privacy` (`target\fast\rustyfiles.exe`, GPU `AMD Radeon RX 6600`, Direct3D 11.1).
- **Origen:** dependencia externa `rf-gpui` (rev `1909d7c`, `crates/gpui/src/window.rs`).
- **Cuándo ocurre:** al maximizar o redimensionar la ventana (`ShowWindow` / `SW_MAXIMIZE`) durante las verificaciones aisladas (`--settings=addons`, `--settings=speed`).
- **Impacto:** no provoca pánico ni cierre inesperado; la ventana continúa renderizándose y se cierra normalmente.
- **Líneas exactas registradas en `rustyfiles.log`:**
  ```text
  ERROR gpui::window handling resize for window WindowId(1v1): RefCell already borrowed: attempted mutable App borrow at C:\Users\Isaac\.cargo\git\checkouts\rf-gpui-969aafd310fa9391\1909d7c\crates\gpui\src\window.rs:2252:22; existing mutable borrow group began at C:\Users\Isaac\.cargo\git\checkouts\rf-gpui-969aafd310fa9391\1909d7c\crates\gpui\src\window.rs:7766:16
  ERROR gpui::window handling move for window WindowId(1v1): RefCell already borrowed: attempted mutable App borrow at C:\Users\Isaac\.cargo\git\checkouts\rf-gpui-969aafd310fa9391\1909d7c\crates\gpui\src\window.rs:2261:22; existing mutable borrow group began at C:\Users\Isaac\.cargo\git\checkouts\rf-gpui-969aafd310fa9391\1909d7c\crates\gpui\src\window.rs:7766:16
  ```
