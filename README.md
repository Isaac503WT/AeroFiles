<p align="center">
  <img src="docs/showcase/hero.png" alt="AeroFiles — Explorador de archivos ultrarrápido para Windows" width="100%">
</p>

<h1 align="center">AeroFiles</h1>

<p align="center">
  <b>Explorador de archivos ultrarrápido para Windows escrito en Rust + GPUI, con una experiencia limpia e intuitiva inspirada en Files.</b>
</p>

---

## Tour guiado en video (con voz)


https://github.com/user-attachments/assets/ba93c133-8a62-4665-9f90-3c3d57115a57




---

## Vista previa

| Inicio limpio y Google Drive | Panel doble |
| :---: | :---: |
| <img src="docs/showcase/home-clean.png" alt="Inicio limpio y colapsable con Google Drive en la barra lateral" width="100%"> | <img src="docs/showcase/dual-pane.png" alt="Panel doble lado a lado con Ctrl+Shift+D" width="100%"> |
| **Paleta de comandos y acciones Git** | **Configuración limpia estilo *Files*** |
| <img src="docs/showcase/command-palette-git.png" alt="Paleta de comandos con acciones Git integradas" width="100%"> | <img src="docs/showcase/settings-clean.png" alt="Configuración limpia estilo Files con modo experimental oculto" width="100%"> |

<p align="center">
  <img src="docs/showcase/aerocloud-theme.png" alt="AeroCloud multi-nube con tema oficial Aero Midnight" width="96%">
  <br>
  <sub><b>AeroCloud Multi-Nube + Tema oficial integrado <i>Aero Midnight</i></b></sub>
</p>

---

## Características principales

- **Velocidad y bajo consumo:** Renderizado por GPU con **GPUI** e I/O completamente asíncrono. Las operaciones pesadas (listado, miniaturas, copias, búsquedas y menú contextual) nunca bloquean la interfaz.
- **Configuración limpia estilo *Files* (`Ctrl+,`):** Oculta por defecto las páginas experimentales/extras (*Dock*, *Escritorio*, *HyperMouse*, *Complementos*, *Ferry*, *Organizador*, *Estacional* y *Test de velocidad*). Puedes mostrarlas u ocultarlas en cualquier momento con el botón inferior **"Ver experimentales"**.
- **Inicio (`Home`) limpio y colapsable:** Sin banners promocionales ni tarjetas invasivas. Cada sección (*Acceso rápido*, *Unidades*, *Dispositivos*, *Red*, *Etiquetas*, *Recientes*) es plegable (`▾` / `▸`), muestra su contador y recuerda su estado.
- **AeroCloud — Gestor Multi-Nube nativo (`rclone` + `WinFsp`):** Página dedicada **Nube** (`Ctrl+,` → *Nube* o `--settings=cloud`) con estado en vivo de `rclone` y `WinFsp`, **cuota real** (`rclone about --json`) en *Nube*, *Inicio*, barra lateral y *Propiedades*, montaje/desmontaje en un clic, auto-montar al iniciar Windows por remoto y conexión rápida para **Google Drive** (con su icono oficial de 4 colores), **Dropbox**, **MEGA**, **OneDrive (rclone)**, **Nextcloud / WebDAV** y **SFTP**.
- **Tema oficial integrado `"Aero"` + *Aero Icons*:** Paletas oscura (*Aero Midnight*) y clara (*Aero Ice*) más **14 iconos vectoriales SVG propios** (carpetas azul-cian, código, PDF, ZIP/RAR/7z, Markdown, JSON, TOML, imágenes, audio, video y ejecutables) embebidos directamente en el binario (`themes/aero/`).
- **AeroSpaces (Espacios de trabajo tipo Arc/Zen):** Guarda y restaura grupos completos de pestañas y panel doble desde la sección **Espacios** en la barra lateral o desde `Ctrl+Shift+P` (`aerospaces.json` independiente de `settings.toml`).
- **Actualizador y Releases Portables propios en GitHub:** `Configuración → Acerca de` y el comprobador apuntan directamente a `Isaac503WT/AeroFiles`, con workflows de CI y publicación automática de **`AeroFiles-Portable-x64.zip`** en cada tag `v*`.
- **Productividad moderna:**
  - Pestañas arrastrables y sesiones guardadas (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`).
  - Panel doble y comparación de carpetas (`Ctrl+Shift+D`, `Shift+F2`).
  - Vista previa instantánea con **`Espacio`** (*DirectLook*).
  - Navegación de archivos comprimidos (**ZIP, RAR, 7z, tar, ISO**) como carpetas.
  - Ventana de **Propiedades** completa en segundo plano (General, Detalles, Hashes, Seguridad, Compatibilidad, Firmas digitales, Compartir y Personalizar).
- **Flujo Git integrado en Paleta de Comandos (`Ctrl+Shift+P`):**
  - Acciones directas y atajos configurables para **Clonar repositorio…** (soporta formato rápido `usuario/repo` de GitHub y abre automáticamente la carpeta clonada), **Inicializar**, **Commit**, **Nueva rama**, **Pull**, **Push**, **Sync** y **Fetch**.
- **Modo Portable de carpeta única:** Con el marcador `.aerofiles-portable` junto a `AeroFiles.exe`, toda tu configuración, índice y sesiones se guardan en la subcarpeta local `data\` sin tocar `%APPDATA%`.
- **Integración opcional con Windows:** Abrir carpetas / `Win+E`, auxiliar para tareas de administrador (`rustyfiles-elevated.exe` — *AeroFiles helper for administrator jobs*) y diálogos Abrir/Guardar (`rustyfiles_dialog.dll`).
- **49 idiomas incluidos** (incluyendo Español de España y Latinoamérica).

---

## Estructura de la carpeta portable

```text
AeroFiles/
├── AeroFiles.exe            # Aplicación principal (optimizada, sin consola)
├── directlook.exe           # Visor rápido independiente (Espacio)
├── rustyfiles-elevated.exe  # Auxiliar de administrador (opcional, bajo demanda)
├── rustyfiles_dialog.dll    # Servidor COM para diálogos Abrir / Guardar (opcional)
├── AeroFiles.ico            # Icono multi-tamaño (16–256 px)
├── .aerofiles-portable      # Activa almacenamiento local en ./data
├── LICENSE                  # Licencia MIT original
└── data/                    # Configuración, etiquetas, índice y logs (se crea sola)
```

---

## Atajos útiles

| Atajo | Acción |
|---|---|
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` | Nueva pestaña / Cerrar / Reabrir cerrada |
| `Ctrl+Shift+D` / `F6` | Activar o alternar panel doble |
| `Ctrl+Shift+P` / `F1` | Paleta de comandos (incluye acciones Git) |
| `Espacio` | Vista previa rápida (*DirectLook*) |
| `Alt+Enter` | Propiedades del archivo o carpeta |
| `Ctrl+L` o `Alt+D` | Barra de direcciones / ejecutar comandos |
| `Ctrl+F` | Búsqueda rápida indexada |
| `Ctrl+H` | Mostrar u ocultar archivos ocultos |
| `Ctrl+,` | Configuración |

---

## Compilar desde código fuente

### Requisitos
- [Rust](https://rustup.rs) 1.95 o superior (`stable-x86_64-pc-windows-msvc`).
- Visual Studio 2022 / Build Tools con la carga de trabajo **"Desarrollo para el escritorio con C++"**.
- Windows 10/11 SDK (incluye `rc.exe`).

### Compilación optimizada
```powershell
cargo build --profile fast -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated -p rf-dialog
```

Para una compilación final con LTO completo (ideal para *Releases*):
```powershell
cargo build --release -p rf-app --bin rustyfiles -p rf-launcher --bin directlook -p rf-elevate --bin rustyfiles-elevated -p rf-dialog
```

Si usas el script **`actualizar-portable.ps1`** en la carpeta raíz del proyecto, compila, cierra la instancia previa y actualiza los binarios de la carpeta portable conservando intacta `data\`.

---

## Créditos y Licencia

**AeroFiles** se distribuye bajo la **[Licencia MIT](LICENSE)**.

- Motor base y arquitectura Rust + GPUI: **[rustyfiles](https://github.com/gelenmedya/rustyfiles)** (© Gelen Medya, Licencia MIT).
- Referencia de diseño y ergonomía de interfaz: **[Files](https://github.com/files-community/Files)**.
- Framework UI: **[GPUI](https://gpui.rs)** (Apache-2.0) e iconos **[Lucide](https://lucide.dev)** (ISC).
