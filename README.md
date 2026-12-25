<p align="center">
  <img src="docs/showcase/social-preview.png" alt="AeroFiles v0.6.0 — Explorador de archivos ultrarrápido para Windows" width="100%">
</p>

<h1 align="center">AeroFiles</h1>

<p align="center">
  <b>Explorador de archivos ultrarrápido para Windows escrito en Rust + GPUI, con búsqueda profunda paralela, terminal ConPTY integrada, Aero Rename, Aero Rules Daemon, DirectLook enriquecido, 15 temas oficiales y AeroCloud multi-nube.</b>
</p>

<p align="center">
  <a href="https://github.com/Isaac503WT/AeroFiles/releases/tag/v0.6.0"><img src="https://img.shields.io/github/v/release/Isaac503WT/AeroFiles?color=38bdf8&label=Release" alt="Último Release"></a>
  <a href="https://isaac503wt.github.io/AeroFiles/"><img src="https://img.shields.io/badge/Landing_Page-AeroFiles_v0.6.0-0ea5e9" alt="Landing Page"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-2563eb" alt="Windows x64">
  <img src="https://img.shields.io/badge/Rust-GPUI-f97316" alt="Rust + GPUI">
  <a href="LICENSE"><img src="https://img.shields.io/badge/Licencia-MIT-22c55e" alt="Licencia MIT"></a>
</p>

---

## Descarga rápida (v0.6.0)

- **Instalador oficial recomendado (`AeroFiles-Setup-x64.exe`):** **[Descargar v0.6.0 Setup](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.6.0/AeroFiles-Setup-x64.exe)** — instalación por usuario (sin pedir admin) con **auto-actualización silenciosa en 1 clic** y selector de canal (*Estable / Beta / Nightly*).
- **Versión portable (`AeroFiles-Portable-x64.zip`):** **[Descargar v0.6.0 Portable](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.6.0/AeroFiles-Portable-x64.zip)** — carpeta única con marcador `.aerofiles-portable` que guarda todo en `data\`.
- **Verificación de integridad:** **[SHA256SUMS.txt](https://github.com/Isaac503WT/AeroFiles/releases/download/v0.6.0/SHA256SUMS.txt)** · Soporte de manifiestos para **WinGet** (`packaging/winget/`) y **Scoop** (`packaging/scoop/`).
- **Descargas y página web:** **[isaac503wt.github.io/AeroFiles](https://isaac503wt.github.io/AeroFiles/)** · **[GitHub Releases](https://github.com/Isaac503WT/AeroFiles/releases/tag/v0.6.0)**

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

## Novedades en v0.6.0

- **Búsqueda profunda paralela (`Ctrl+Alt+F`):** búsqueda de contenido dentro de archivos y filtros naturales (`size:`, `modified:`, `content:`) con detección inteligente de SSD vs. HDD (`seek_penalty`) y cancelación en vivo.
- **Aero Rename (Renombrado masivo):** vista previa en tiempo real (*Antes → Después*), Regex, numeración secuencial, pestaña **Limpiar** (acentos, espacios, símbolos) y exclusión individual por archivo.
- **Terminal ConPTY integrada (``Ctrl+` ``):** panel inferior virtualizado en GPUI sincronizado con la carpeta actual y la barra inteligente de proyectos, con *coalescing* a ~16 ms y respeto al scroll manual.
- **DirectLook enriquecido (`Espacio`):** visor tabular instantáneo para JSON/NDJSON sin doble I/O, barra de resumen en CSV/TSV, resaltado de sintaxis y metadatos de audio (título, artista, álbum, duración, bitrate).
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
- **Velocidad Rust + GPUI:** I/O asíncrono, vista previa instantánea con **`Espacio`** (*DirectLook*), navegación de **ZIP/RAR/7z/tar/ISO**, **Paleta de comandos Git** (`Ctrl+Shift+P`), configuración limpia estilo *Files* y **49 idiomas incluidos**.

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

## Compilar desde código fuente

### Requisitos
- [Rust](https://rustup.rs) 1.95+ (`stable-x86_64-pc-windows-msvc`).
- Visual Studio 2022 / Build Tools (**Desarrollo para el escritorio con C++**).
- Windows 10/11 SDK (`rc.exe`).

```powershell
# Compilación rápida optimizada
cargo build --profile fast -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated
cargo build --profile fast -p rf-dialog

# Compilación final con LTO completo (Releases)
cargo build --release -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated
cargo build --release -p rf-dialog
```

---

## Créditos y Licencia

**AeroFiles** se distribuye bajo la **[Licencia MIT](LICENSE)**.

- Motor base y arquitectura Rust + GPUI: **[rustyfiles](https://github.com/gelenmedya/rustyfiles)** (© Gelen Medya, Licencia MIT).
- Referencia de diseño y ergonomía de interfaz: **[Files](https://github.com/files-community/Files)**.
- Framework UI: **[GPUI](https://gpui.rs)** (Apache-2.0) e iconos **[Lucide](https://lucide.dev)** (ISC).
