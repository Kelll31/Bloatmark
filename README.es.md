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
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.zip"><img src="docs/readme/download-es.svg" alt="Descargar Bloatmark para Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-es.svg" alt="Método de medición"></a>&nbsp;
  <a href="CONTRIBUTING.es.md"><img src="docs/readme/contribute-es.svg" alt="Colaborar con Bloatmark"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi"><b>Instalador para Windows x64 · Alpha 1 (MSI)</b></a> · <a href="docs/ALPHA1-MSI.md">Instalar y desinstalar</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1"><img src="docs/readme/release.svg" alt="Notas de la versión v0.1.0-alpha.1"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Descargar sumas de verificación SHA-256"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-es.svg" alt="Estado del proyecto"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="Licencia MIT"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-es.svg" alt="Descargas del ZIP para Windows x64 de todas las versiones"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-es.svg" alt="Estrellas en GitHub"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · Colaboradores"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · <b>Español</b>
</p>

![Comparación de dos versiones de Cedar](docs/images/compare-es.png)

La demo compara dos versiones de Cedar para Windows y muestra qué archivos quedan tras la desinstalación. Abre una fila para consultar las mediciones de cada prueba. En Studio puedes elegir qué cambios incluir en el paquete de instalación.

## Primer uso de Alpha 1

El MSI y los ejecutables no tienen firma Authenticode. Comprueba el [SHA-256 del instalador](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi.sha256) o verifica el ZIP con `SHA256SUMS`.

- **MSI** · Autoriza la instalación con permisos de administrador. Abre **Bloatmark** o **Bloatmark Studio** desde Inicio. Elige una carpeta con permisos de escritura para los proyectos y los archivos importados.
- **ZIP portátil** · Extrae todo el archivo en una carpeta con permisos de escritura. La demo funciona sin instalación, conexión a Internet ni privilegios de administrador.

| Archivo | Acción |
| --- | --- |
| **bloatmark.exe** | Abre la demo y elige Cedar 1.1.0. En la comparación pulsa **X** para invertir A y B |
| **bloatmark-studio.exe** | Abre un ejercicio de 14 entradas, revisa `app/preset.json` y guarda una copia |
| **START.es.html** | Consulta el informe, la tarjeta SVG, el catálogo y los perfiles de ejemplo |
| **bloatmark-community.exe** | Utilidades de consola para colaboradores y responsables del proyecto |

**Alt+L** permite elegir español, inglés o ruso. **Alt+T** cambia el tema. **Alt+M** abre el menú de herramientas. El escritorio utiliza Rust, Iced y tiny-skia en una disposición horizontal. La compilación con `--features gpu` admite aceleración DirectX 12.

| Cedar DEMO | 1.0.0 | 1.1.0 | Cambio |
| --- | ---: | ---: | ---: |
| Espacio asignado en disco | 100 MiB | 125 MiB | +25% |
| Memoria privada residente | 80 MiB | 88 MiB | +10% |
| Memoria privada comprometida | 120 MiB | 144 MiB | +20% |
| Entradas de inicio | 0 | 1 | +1 |
| Restos del programa | 0 MiB | 3 MiB | +3 MiB |
| Datos del usuario conservados | 2 MiB | 2 MiB | 0 |

La demo utiliza datos sintéticos. Al invertir las versiones, el cambio de espacio en disco es −20%. Las tres muestras de memoria residente de la segunda versión son 87, 88 y 89 MiB. El ejemplo carece de observaciones tras cerrar la ventana. Un guion indica que falta el dato.

## Compilación

Instala rustup, MSVC Build Tools y Windows SDK. La versión de Rust figura en `rust-toolchain.toml`. La primera compilación requiere acceso al registro de Cargo o una caché con las dependencias. Para generar el informe sin el escritorio ejecuta este comando.

```console
cargo run --locked --no-default-features -- demo --lang es --out out/demo
```

Abre `out/demo/index.html`. Elige una carpeta nueva en cada exportación. El plan de referencia contiene tres entradas. La compilación del paquete queda bloqueada porque la demo carece de archivos instalables. Por eso `plan lint` devuelve el código 6.

```console
cargo run --locked -- --lang es index open
cargo run --locked -- --lang es studio open out/demo/plan.json
cargo run --locked -- compare out/demo/v1.json out/demo/v2.json --json
cargo run --locked -- plan lint out/demo/plan.json --json
cargo run --release --locked -- lab self-profile --screen report --seconds 5 --lang es --out out/self
```

![Revisión del plan en Studio](docs/images/studio-es.png)

## Mediciones y paquetes

Ejecuta `bloatmark doctor --json` para comprobar los requisitos. Las mediciones reales requieren un [laboratorio Hyper-V aislado](docs/LAB.md). En esta versión alfa, el laboratorio solo ejecuta las pruebas incluidas de Cedar. Todavía no admite otras aplicaciones. La observación del proceso de Bloatmark produce su propio JSON y una captura de la ventana.

Consulta [Studio](docs/STUDIO.md) y [paquetes](docs/PACKAGING.md) para trabajar con archivos portátiles autorizados. Cada MSI necesita pruebas independientes de instalación, reparación, actualización y desinstalación. Revisa la [matriz de compatibilidad](docs/SUPPORT.md) y el [registro de pruebas](docs/WINDOWS-TESTS.md).

## Colaborar

![Bloatmark Navigator](community/levels/navigator.svg)

Puedes proponer una idea, traducir, aportar pruebas o enviar código Rust. El [sistema de reconocimiento](docs/RECOGNITION.md) incluye cinco niveles por PR aceptados, una insignia para ideas realizadas y doce categorías de contribución. Las tarjetas y las insignias están en inglés. Cada perfil incluye Markdown para GitHub. Los ejemplos son ficticios. El propietario decide cuándo publicar la galería real.

[Comandos](docs/DATA.md) · [Catálogo](docs/CATALOG-UI.md) · [Diseño](docs/DESIGN.md) · [Rendimiento](docs/PERFORMANCE.md) · [Seguridad](SECURITY.md)

El código fuente y los gráficos originales de Bloatmark se distribuyen bajo la licencia [MIT](LICENSE). Kelll31 creó el SVG del pez globo. Conserva los avisos de derechos de autor y de permiso en las copias. No presentes un fork como una versión oficial de Bloatmark.

Las fuentes mantienen su licencia OFL y los demás componentes de terceros conservan sus propias licencias. [Créditos de los gráficos y componentes de terceros](docs/LICENSING.md)

Antes de eliminar la carpeta portátil, conserva los planes, las evidencias, las bases de datos y el almacén de objetos que necesites. Las preferencias se guardan en `%LOCALAPPDATA%\Bloatmark`.
