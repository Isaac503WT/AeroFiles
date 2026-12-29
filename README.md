<p align="center">
  <img src="docs/showcase/social-preview.png" alt="AeroFiles v0.7.2 — Explorador de archivos para Windows" width="100%">
</p>

<h1 align="center">AeroFiles</h1>

<p align="center">
  <b>Explorador de archivos para Windows escrito en Rust + GPUI, con búsqueda profunda paralela, terminal ConPTY integrada, Aero Rename, Aero Rules Daemon, DirectLook enriquecido, 15 temas oficiales y AeroCloud multi-nube.</b>
</p>

<p align="center">
  <a href="https://github.com/Isaac503WT/AeroFiles/releases/tag/v0.7.2"><img src="https://img.shields.io/github/v/release/Isaac503WT/AeroFiles?color=38bdf8&label=Release" alt="Último Release"></a>
  <a href="https://isaac503wt.github.io/AeroFiles/"><img src="https://img.shields.io/badge/Landing_Page-AeroFiles_v0.7.2-0ea5e9" alt="Landing Page"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-2563eb" alt="Windows x64">
  <img src="https://img.shields.io/badge/Rust-GPUI-f97316" alt="Rust + GPUI">
  <a href="LICENSE"><img src="https://img.shields.io/badge/Licencia-MIT-22c55e" alt="Licencia MIT"></a>
</p>

---

## Descarga rápida (v0.7.2)

- **Instalador oficial recomendado (`AeroFiles-Setup-x64.exe`):** **[Descargar v0.7.2 Setup](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.2/AeroFiles-Setup-x64.exe)** — instalación por usuario (sin pedir admin) con auto-actualización verificada por firma Ed25519 (a partir de `v0.7.0`) y selector de canal (*Estable / Beta / Nightly*).
- **Versión portable (`AeroFiles-Portable-x64.zip`):** **[Descargar v0.7.2 Portable](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.2/AeroFiles-Portable-x64.zip)** — carpeta única con marcador `.aerofiles-portable` que guarda todo en `data\`.
- **Verificación de integridad:** **[SHA256SUMS.txt](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.2/SHA256SUMS.txt)** y **[SHA256SUMS.txt.sig](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.2/SHA256SUMS.txt.sig)** · Soporte de manifiestos para **WinGet** (`packaging/winget/`) y **Scoop** (`packaging/scoop/`).
- **Notas y avisos importantes:** **[docs/releases/v0.7.2.md](docs/releases/v0.7.2.md)** — `v0.7.2` corrige terminal ConPTY (`AltGr`, `Ctrl+L`, pegado multilínea), ZIP atómico en Aero Drop, arrastre multi-carpeta/unidades, ciclos *Deshacer/Rehacer*, bloqueo de atajos en modales, restauración transaccional de Aero Profile y metadatos de versión del `.exe`; **aún no tiene firma Authenticode**.
- **Descargas y página web:** **[isaac503wt.github.io/AeroFiles](https://isaac503wt.github.io/AeroFiles/)** · **[GitHub Releases](https://github.com/Isaac503WT/AeroFiles/releases/tag/v0.7.2)**

---

## Tour guiado en video v0.6.0 (60 FPS · voz y subtítulos)

🎬 **Reprodúcelo con voz en español y subtítulos sutiles directamente en la [landing page oficial](https://isaac503wt.github.io/AeroFiles/#video)** o **[descarga el MP4 Full HD 60 FPS](docs/showcase/aerofiles-v06-tour.mp4)**.

<p align="center">
  <a href="https://isaac503wt.github.io/AeroFiles/#video">
    <img src="docs/showcase/hero.png" alt="Ver tour oficial de AeroFiles v0.6.0" width="94%">
  </a>
  <br>
  <sub><b>Tour v0.6.0 · 15 temas Aero, Búsqueda profunda, DirectLook JSON, Aero Rename, Terminal ConPTY y Panel doble</b></sub>
</p>

---

## Galería v0.4

| Galería rápida (15 temas integrados) | Aero Amber (carpetas doradas) |
| :---: | :---: |
| <img src="docs/showcase/themes-gallery.png" alt="Galería rápida con 15 temas Aero integrados y chip Nativo" width="100%"> | <img src="docs/showcase/themes-amber.png" alt="Tema Aero Amber con énfasis dorado y carpetas teñidas" width="100%"> |
| **Aero Sunset (coral cálido)** | **Aero Emerald (verde esmeralda)** |
| <img src="docs/showcase/themes-sunset.png" alt="Tema Aero Sunset con acento coral" width="100%"> | <img src="docs/showcase/themes-emerald.png" alt="Tema Aero Emerald con iconos verdes" width="100%"> |
| **AeroCloud + Aero Profile Sync** | **Panel doble (`Ctrl+Shift+D`)** |
| <img src="docs/showcase/aerocloud-theme.png" alt="AeroCloud multi-nube con cuota real y Aero Profile" width="100%"> | <img src="docs/showcase/dual-pane.png" alt="Panel doble lado a lado con Ctrl+Shift+D" width="100%"> |

---

## Novedades en v0.7.0

Consulta las notas completas y los avisos de instalación en **[docs/releases/v0.7.0.md](docs/releases/v0.7.0.md)**.

- **Correcciones contra pérdida de datos y seguridad (`C-1`–`C-4`, `A-1`–`A-5`, `B-1`, `M-1`–`M-5`):** actualizador verificado con firma Ed25519 y anti-downgrade, autostart COM nativo sin PowerShell, protecciones en Aero Drop / Aero Rules / renombrado masivo / *flatten* / borrado mixto, restauración de Aero Profile con lista blanca, respaldo local y selector de remoto, comprobación de conflictos en subidas a AeroCloud y limpieza de `.rfpart`.
- **Benchmarks reproducibles (`--release`):** nuevo harness `scripts/benchmark.ps1` para `0`, `10,000` y `50,000` archivos.
- **Aviso:** el instalador aún **no tiene firma Authenticode**; desde versiones anteriores (`v0.3.0`–`v0.6.0` o portable) se recomienda instalar `v0.7.0` manualmente.

## Novedades en v0.6.0

- **Búsqueda profunda paralela (`Ctrl+Alt+F`):** búsqueda de contenido dentro de archivos y filtros naturales (`size:`, `modified:`, `content:`) con detección inteligente de SSD vs. HDD (`seek_penalty`) y cancelación en vivo.
- **Aero Rename (Renombrado masivo):** vista previa en tiempo real (*Antes → Después*), Regex, numeración secuencial, pestaña **Limpiar** (acentos, espacios, símbolos) y exclusión individual por archivo.
- **Terminal ConPTY integrada (``Ctrl+` ``):** panel inferior virtualizado en GPUI sincronizado con la carpeta actual y la barra inteligente de proyectos, con *coalescing* a ~16 ms y respeto al scroll manual.
- **DirectLook enriquecido (`Espacio`):** visor tabular para JSON/NDJSON sin doble lectura en disco, barra de resumen en CSV/TSV, resaltado de sintaxis y metadatos de audio (título, artista, álbum, duración, bitrate).
- **Aero Rules Daemon:** vigilancia de carpetas en tiempo real (`notify`) con *debounce* de 1.5 s, exclusión de descargas activas (`.crdownload`, `.part`, `.tmp`) y caché en memoria.
- **Canales de actualización y gestores de paquetes:** selector de canal (**Estable / Beta / Nightly**) en *Configuración → Acerca de* con caché `ETag`, y plantillas/automatización para **WinGet** y **Scoop**.

## Características principales

- **15 temas oficiales integrados + Galería visual:** *Aero*, *Aero OLED*, *Aero Sunset*, *Aero Amber*, *Aero Crimson*, *Aero Coral*, *Aero Emerald*, *Aero Mint*, *Aero Cyan*, *Aero Ocean*, *Aero Indigo*, *Aero Violet*, *Aero Rose*, *Aero Slate* y *Aero OLED Gold* (`themes/aero*`), todos con modo oscuro/claro, **barra superior transparente sobre Cristal/Glass** y chip **`Nativo`** en *Configuración → Apariencia*.
- **19 Aero Icons vectoriales SVG:** iconos propios para archivos y carpetas semánticas (`.git/.github`, `crates/src/scripts/tools`, `docs`, `Descargas`, `Imágenes/Música/Vídeos`), con `folder.svg` teñido automáticamente al color de cada tema.
- **Aero Drop (bandeja de paso flotante):** reúne archivos de distintas carpetas con clic derecho → *Añadir a Aero Drop* o `Ctrl+Shift+P`. Aparece una pastilla flotante abajo a la derecha con conteo en vivo, **Copiar aquí**, **Mover aquí** y **✕**.
- **Aero Rules (auto-organizador visual):** tarjeta con interruptores en vivo en *Configuración → Archivos* (`aerorules.json`) y botón **Organizar Descargas** en 1 clic (*Documentos*, *Imágenes*, *Comprimidos* e *Instaladores +30 días*).
- **AeroCloud Multi-Nube + Aero Profile:** monta Google Drive, Dropbox, MEGA, OneDrive, Nextcloud o SFTP vía `rclone + WinFsp` con **cuota real**, envío rápido **Enviar a AeroCloud…** desde el menú contextual y respaldo/restauración en 1 clic de tu configuración completa (`settings.toml`, *AeroSpaces*, *AeroRules* y etiquetas) en `<nube>:AeroFiles-Profile`.
- **AeroSpaces + Aero Focus:** guarda grupos de pestañas y panel doble en `aerospaces.json` con soporte para **tema propio por espacio** (cambia automáticamente al activar el espacio).
- **Aero Welcome + Barra inteligente de proyecto + SHA-256:** bienvenida rápida de 1 paso en el primer inicio (`OpenWelcome`), barra contextual para proyectos **Rust / Node / Python / Go / Git** (*Editor*, *Terminal*, *Sync*, *GitHub*) y botón **Copiar SHA-256** en segundo plano desde el inspector lateral.
- **Instalador oficial + Auto-actualización en 1 clic:** `AeroFiles-Setup-x64.exe` (Inno Setup 6, por usuario, sin admin) descarga e instala silenciosamente las nuevas versiones y reabre tus pestañas guardadas desde *Configuración → Acerca de*.
- **Arquitectura Rust + GPUI:** I/O asíncrono, vista previa rápida con **`Espacio`** (*DirectLook*), navegación de **ZIP/RAR/7z/tar/ISO**, **Paleta de comandos Git** (`Ctrl+Shift+P`), configuración limpia estilo *Files* y **49 idiomas incluidos**.

---

## Atajos útiles

| Atajo | Acción |
|---|---|
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` | Nueva pestaña / Cerrar / Reabrir cerrada |
| `Ctrl+Shift+D` / `F6` | Activar o alternar panel doble |
| `Ctrl+Shift+P` / `F1` | Paleta de comandos (Git, Aero Drop, Aero Rules, Aero Profile, Bienvenida) |
| `Espacio` | Vista previa rápida (*DirectLook*) |
| `Alt+Enter` | Propiedades del archivo o carpeta |
| `Ctrl+L` / `Alt+D` | Barra de direcciones / ejecutar comandos |
| `Ctrl+F` | Búsqueda rápida indexada |
| `Ctrl+Alt+F` | Búsqueda profunda (contenido y filtros `size:`/`modified:`/`content:`) |
| ``Ctrl+` `` / `Ctrl+Alt+T` | Abrir u ocultar la terminal ConPTY integrada |
| `Ctrl+H` | Mostrar u ocultar archivos ocultos |
| `Ctrl+,` | Configuración |

---

## Rendimiento (Benchmarks medidos)

Mediciones reproducibles ejecutadas en compilación `--release` (`opt-level = 3`, `lto = "thin"`, `strip = true`) con `scripts/benchmark.ps1 -Runs 5` ([phase4_bench.rs](crates/rf-win/examples/phase4_bench.rs)).

- **Hardware y sistema:** `AMD Ryzen 5 4600G with Radeon Graphics` (12 hilos), `16 GiB RAM`, `AMD Radeon RX 6600` (Direct3D 11.1), SSD NVMe `KINGSTON SNVS250G` (`%TEMP%`, `seek_penalty = false`), `Windows 11 Pro (build 26300)`.
- **Método:** `1` corrida de calentamiento (*warm-up*, descartada) + `5` corridas medidas en una carpeta temporal única bajo `%TEMP%` con la configuración de AeroFiles aislada (`RUSTYFILES_CONFIG_DIR`, `APPDATA`, `LOCALAPPDATA`, `RCLONE_CONFIG`); `explorer.exe` se ejecutó con la sesión actual de Windows. Para apertura de carpetas se alternan las aplicaciones en cada ronda, se redimensiona la ventana a `1200×800` y se captura con `PrintWindow` hasta que la imagen permanece sin cambios durante `500 ms` (`QUIET`). El tiempo reportado (**Estabilizado**) es el instante del último cambio visual detectado antes de esa espera (los `500 ms` no se suman).

### Apertura de carpeta y memoria (mediana y rango `min–max`, 5 corridas, 0 timeouts)

| Escenario | Aplicación | Estabilizado (`ms`) | Primera ventana (`ms`) | Private WS (`MiB`) | Working Set (`MiB`) | Private Bytes (`MiB`) | CPU (`ms`) |
|---|---|---:|---:|---:|---:|---:|---:|
| **Carpeta vacía** (`0` archivos) | **AeroFiles (inicio en frío)** | **206.7** (170.2–394.6) | 134.4 (133.0–145.6) | 24.1 (24.0–24.1) | 76.7 (75.9–76.8) | 50.0 (49.9–50.1) | 390.6 (375.0–453.1) |
| **Carpeta vacía** (`0` archivos) | **AeroFiles (en segundo plano)** | **72.1** (65.4–128.6) | 48.4 (43.5–49.6) | 26.3 (8.7–26.8) | 79.2 (34.4–79.6) | 52.4 (52.1–52.9) | 156.2 (93.8–187.5) |
| **Carpeta vacía** (`0` archivos) | Explorador de Windows (`explorer.exe`) | 1437.5 (1389.7–1465.0) | 487.7 (482.5–506.3) | 101.4 (101.1–102.9) | 211.1 (210.6–212.5) | 188.7 (188.0–189.7) | 1890.6 (1859.4–2031.2) |
| **10,000 archivos** | **AeroFiles (inicio en frío)** | **344.4** (329.3–518.5) | 135.2 (126.6–138.9) | 30.4 (28.0–30.9) | 86.3 (84.0–86.9) | 57.3 (54.9–57.9) | 875.0 (796.9–921.9) |
| **10,000 archivos** | **AeroFiles (en segundo plano)** | **118.6** (69.7–132.9) | 48.7 (44.2–49.2) | 14.3 (12.3–15.2) | 40.6 (39.1–42.9) | 59.9 (57.3–60.2) | 140.6 (93.8–156.2) |
| **10,000 archivos** | Explorador de Windows (`explorer.exe`) | 1574.8 (1507.1–1589.6) | 498.7 (484.3–500.6) | 104.2 (103.8–104.6) | 214.3 (213.9–214.6) | 191.4 (191.3–191.8) | 2359.4 (2203.1–2406.2) |
| **50,000 archivos** | **AeroFiles (inicio en frío)** | **353.4** (298.9–384.7) | 133.2 (132.0–134.3) | 42.7 (41.8–43.1) | 98.7 (97.9–99.1) | 69.7 (68.9–70.0) | 984.4 (796.9–1015.6) |
| **50,000 archivos** | **AeroFiles (en segundo plano)** | **133.5** (129.5–138.0) | 53.9 (48.0–54.9) | 24.3 (24.2–24.7) | 50.7 (50.5–50.9) | 70.2 (70.1–70.7) | 156.2 (125.0–234.4) |
| **50,000 archivos** | Explorador de Windows (`explorer.exe`) | 1621.1 (1587.8–1632.7) | 502.8 (497.7–510.6) | 114.0 (113.7–116.1) | 224.1 (223.7–226.2) | 201.5 (201.3–203.6) | 2703.1 (2625.0–2984.4) |

### Búsqueda directa en disco (mediana y rango `min–max`, 5 corridas tras 1 warm-up)

| Carpeta | Motor | Consulta | Tiempo (`ms`) | CPU (`ms`) | Memoria extra pico (`MiB`) | Coincidencias |
|---|---|---|---:|---:|---:|---:|
| **10,000 archivos** | Nombre (`rf_win::search`) | `"file 0042"` (`10,000` entradas) | **28.5** (25.8–29.4) | 15.6 (15.6–15.6) | 0.5 (0.5–0.6) | 100 |
| **10,000 archivos** | Contenido (`rf_core::deep_search`, 6 hilos) | `ext:rs,txt content:"AEROBENCH_NEEDLE_7742"` | **51.0** (49.6–56.3) | 203.1 (187.5–265.6) | 13.1 (12.5–14.5) | 50 |
| **50,000 archivos** | Nombre (`rf_win::search`) | `"file 0042"` (`50,000` entradas) | **59.7** (58.8–62.6) | 31.2 (31.2–46.9) | 0.4 (0.4–0.6) | 100 |
| **50,000 archivos** | Contenido (`rf_core::deep_search`, 6 hilos) | `ext:rs,txt content:"AEROBENCH_NEEDLE_7742"` | **231.8** (225.4–242.8) | 1078.1 (1000.0–1140.6) | 61.5 (60.6–66.4) | 250 |

### Reproducir el benchmark

```powershell
powershell -ExecutionPolicy Bypass -File scripts/benchmark.ps1 -Runs 5
```

### Limitaciones

- En las 15 corridas de `explorer.exe` (`0`, `10,000` y `50,000` archivos), Windows lanzó un proceso independiente (`shared = false`) con `1` proceso por ventana; no se probó en otras versiones o configuraciones de Windows. Además, el Explorador carga componentes propios de Windows que no son equivalentes a una aplicación dedicada.
- En **AeroFiles (en segundo plano)**, el proceso permaneció activo entre corridas (`shared = true`) y Windows recortó (*trim*) su *Private Working Set* en varias rondas (rango `8.7–26.8 MiB` en `0` archivos, `12.3–15.2 MiB` en `10,000` y `24.2–24.7 MiB` en `50,000`), mientras que los *Private Bytes* comprometidos se mantuvieron en `52.1–52.9 MiB` (`0`), `57.3–60.2 MiB` (`10,000`) y `70.1–70.7 MiB` (`50,000`).
- `GetProcessTimes` en Windows tiene granularidad de `15.625 ms`, por lo que los tiempos de CPU de búsquedas cortas (`rf_win::search`) aparecen cuantizados en múltiplos de `15.6 ms`.
- En `rf_core::deep_search`, el pico de memoria adicional en `50,000` archivos subió a `60.6–66.4 MiB` (frente a `12.5–14.5 MiB` en `10,000`).
- No se comparó la búsqueda de interfaz del Explorador de Windows sobre `%TEMP%` porque depende del servicio *Windows Search*, que no indexa carpetas temporales arbitrarias de forma equivalente al escaneo directo en disco.
- No se midieron discos mecánicos (HDD) ni arranques en frío tras reinicio del sistema; los números solo reflejan las condiciones probadas (SSD NVMe y caché caliente tras warm-up).

---

## Compilar desde código fuente

### Requisitos
- [Rust](https://rustup.rs) 1.95+ (`stable-x86_64-pc-windows-msvc`).
- Visual Studio 2022 / Build Tools (**Desarrollo para el escritorio con C++**).
- Windows 10/11 SDK (`rc.exe`).

```powershell
# Compilación rápida optimizada
cargo build --profile fast -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated
cargo build --profile fast -p rf-dialog

# Compilación final con LTO thin (Releases)
cargo build --release -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated
cargo build --release -p rf-dialog
```

> Fallos pendientes conocidos del job no bloqueante `rustdecoder` en CI: ver [docs/known-issues.md](docs/known-issues.md).

---

## Créditos y Licencia

**AeroFiles** se distribuye bajo la **[Licencia MIT](LICENSE)**.

- Motor base y arquitectura Rust + GPUI: **[rustyfiles](https://github.com/gelenmedya/rustyfiles)** (© Gelen Medya, Licencia MIT).
- Referencia de diseño y ergonomía de interfaz: **[Files](https://github.com/files-community/Files)**.
- Framework UI: **[GPUI](https://gpui.rs)** (Apache-2.0) e iconos **[Lucide](https://lucide.dev)** (ISC).
