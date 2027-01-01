<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/puff-on-dark.svg">
    <img src="assets/brand/puff-on-light.svg" alt="Bloatmark" width="320">
  </picture>
</h1>

<p align="center">
  <b>¿Cuánto más pesa la nueva versión?</b><br>
  Compara espacio en disco, consumo de memoria y tiempo de inicio antes y después de actualizar.
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.zip"><img src="docs/readme/download-es.svg" alt="Descargar Bloatmark para Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-es.svg" alt="Método de medición"></a>&nbsp;
  <a href="CONTRIBUTING.es.md"><img src="docs/readme/contribute-es.svg" alt="Colaborar con Bloatmark"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi"><b>Instalador para Windows x64 · Alpha 2 (MSI)</b></a> · <a href="docs/ALPHA2-MSI.md">Instalar y desinstalar</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2"><img src="docs/readme/release.svg" alt="Notas de la versión v0.1.0-alpha.2"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Descargar sumas de verificación SHA-256"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-es.svg" alt="Estado del proyecto"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="Licencia MIT"></a>
  <br><a href="https://rustyard.store/apps/bloatmark/"><img src="https://rustyard.store/badge.svg" width="139" height="24" alt="En el catálogo de Rustyard"></a>
  <a href="https://github.com/jaywcjlove/awesome-rust-apps#system-monitoring--management"><img src="https://awesome.re/mentioned-badge-flat.svg" width="132" height="24" alt="En la lista Awesome Rust Apps"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · Colaboradores"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-es.svg" alt="Descargas del ZIP para Windows x64 de todas las versiones"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-es.svg" alt="Estrellas en GitHub"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · <b>Español</b>
</p>

![Comparación de 7-Zip 26.06 y 26.07 en Windows 11](docs/images/compare-es.png)

## 7-Zip en Windows 11

Para cada versión instalamos el MSI oficial x64 en tres máquinas virtuales limpias y abrimos una carpeta vacía en el administrador de archivos de 7-Zip. El instalador aumentó **3 KiB**. Consulta las [mediciones y sus límites](docs/7ZIP.md).

| 7-Zip x64 | 26.06 | 26.07 | Cambio |
| --- | ---: | ---: | ---: |
| Instalador MSI | 1,911 MiB | 1,914 MiB | +3 KiB |
| Espacio asignado en NTFS | 5,832 MiB | 5,84 MiB | +8 KiB |
| Primera respuesta de la ventana | 3428 ms | 695 ms | −2733 ms |
| Memoria privada residente | 2,195 MiB | 2,16 MiB | −36 KiB |

El primer inicio de 26.06 tardó **0,71 s, 6,67 s y 3,43 s** en las tres máquinas. Con tanta variación, la mediana por sí sola no demuestra una mejora de velocidad.

Abre `bloatmark.exe` y pulsa **Comparar 7-Zip**. Selecciona una métrica para ver las mediciones individuales. Pulsa **X** para invertir A y B. El informe incluye el primer inicio tras cada instalación limpia y 120 segundos en reposo. Una raya indica que falta una medición válida.

**El MSI y el ZIP portátil de los enlaces anteriores ya incluyen esta comparación.** Funciona sin conexión. También puedes [compilar el código fuente](#compilación).

## Primer uso de Alpha 2

El MSI y los ejecutables no tienen firma Authenticode. Comprueba el [SHA-256 del instalador](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi.sha256) o verifica el ZIP con `SHA256SUMS`.

- **MSI** · Autoriza la instalación con permisos de administrador. Abre **Bloatmark** o **Bloatmark Studio** desde Inicio. Elige una carpeta con permisos de escritura para los proyectos y los archivos importados.
- **ZIP portátil** · Extrae todo el archivo en una carpeta con permisos de escritura. La demo funciona sin instalación, conexión a Internet ni privilegios de administrador.

| Archivo | Acción |
| --- | --- |
| **bloatmark.exe** | Pulsa **Comparar 7-Zip**. En la comparación pulsa **X** para invertir A y B |
| **bloatmark-studio.exe** | Abre un ejercicio de 14 entradas, revisa `app/preset.json` y guarda una copia |
| **START.es.html** | Consulta el informe, la tarjeta SVG, el catálogo y los perfiles de ejemplo |
| **bloatmark-community.exe** | Utilidades de consola para colaboradores y responsables del proyecto |

**Alt+L** permite elegir español, inglés o ruso. **Alt+T** cambia el tema. **Alt+M** abre el menú de herramientas. El escritorio utiliza Rust, Iced y tiny-skia en una disposición horizontal. La compilación con `--features gpu` admite aceleración DirectX 12.

## Compilación

Instala rustup, MSVC Build Tools y Windows SDK. La versión de Rust figura en `rust-toolchain.toml`. La primera compilación requiere acceso al registro de Cargo o una caché con las dependencias. Para generar el informe sin el escritorio ejecuta este comando.

```console
cargo run --locked --no-default-features -- demo --lang es --out out/demo
```

Abre `out/demo/index.html`. Elige una carpeta nueva en cada exportación. La consulta del informe no instala 7-Zip ni inicia máquinas virtuales. Estos comandos abren la interfaz nativa y generan el sitio local.

```console
cargo run --locked -- --lang es index open
cargo run --locked -- --lang es index build --out out/site
```

La [guía de la CLI](docs/DATA.md) describe el ejercicio sintético para revisar planes y comprobar límites. Para medir el propio proceso de Bloatmark, ejecuta `cargo run --release --locked -- lab self-profile --screen report --seconds 5 --lang es --out out/self`.

![Revisión del plan en Studio](docs/images/studio-es.png)

## Mediciones y paquetes

Ejecuta `bloatmark doctor --json` para comprobar los requisitos. Las nuevas mediciones requieren un [laboratorio Hyper-V aislado](docs/LAB.md). El laboratorio integrado solo ejecuta pruebas predefinidas. Las mediciones de 7-Zip se hicieron por separado. La aplicación no ejecuta instaladores arbitrarios. Studio puede [abrir y comparar cualquier MSI](docs/STUDIO.md#open-and-compare-msi-packages) sin instalarlo. La observación del proceso de Bloatmark produce su propio JSON y una captura de la ventana.

Consulta [Studio](docs/STUDIO.md) y [paquetes](docs/PACKAGING.md) para trabajar con archivos portátiles autorizados. Cada MSI necesita pruebas independientes de instalación, reparación, actualización y desinstalación. Revisa la [matriz de compatibilidad](docs/SUPPORT.md) y el [registro de pruebas](docs/WINDOWS-TESTS.md).

## Colaborar

![Bloatmark Navigator](community/levels/navigator.svg)

Puedes proponer una idea, traducir, aportar pruebas o enviar código Rust. El [sistema de reconocimiento](docs/RECOGNITION.md) incluye cinco niveles por PR aceptados, una insignia para ideas realizadas y doce categorías de contribución. Las tarjetas y las insignias están en inglés. Cada perfil incluye Markdown para GitHub. Los ejemplos son ficticios. El propietario decide cuándo publicar la galería real.

[Comandos](docs/DATA.md) · [Catálogo](docs/CATALOG-UI.md) · [Diseño](docs/DESIGN.md) · [Rendimiento](docs/PERFORMANCE.md) · [Seguridad](SECURITY.md)

El código fuente y los gráficos originales de Bloatmark se distribuyen bajo la licencia [MIT](LICENSE). Kelll31 creó el SVG del pez globo. Conserva los avisos de derechos de autor y de permiso en las copias. No presentes un fork como una versión oficial de Bloatmark.

Las fuentes mantienen su licencia OFL y los demás componentes de terceros conservan sus propias licencias. [Créditos de los gráficos y componentes de terceros](docs/LICENSING.md)

Antes de eliminar la carpeta portátil, conserva los planes, las evidencias, y las bases de datos que necesites. Las preferencias y los archivos importados en Studio se guardan en `%LOCALAPPDATA%\Bloatmark`.
