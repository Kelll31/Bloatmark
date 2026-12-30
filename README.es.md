# Bloatmark

[English](README.md) · [Русский](README.ru.md) · [Método](docs/METHOD.md) · [Estado](docs/STATUS.md) · [Contribuir](CONTRIBUTING.es.md)

Compara dos versiones de una aplicación de Windows. Consulta cuánto espacio ocupa cada una, cuánta memoria utiliza y qué queda después de desinstalarla. En Studio puedes revisar los cambios y decidir qué archivos incluir en un paquete de instalación.

[Descargar para Windows x64 · 0.1.0-alpha.1](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.zip) · [Notas de la versión](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1) · [SHA-256](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/SHA256SUMS)

![Comparación de dos versiones de Cedar](docs/images/compare-es.png)

## Primer uso

Esta versión alfa para Windows x64 es portátil. Los ejecutables no llevan firma Authenticode. Compara el SHA-256 del ZIP con el valor de `SHA256SUMS` y extrae el archivo en una carpeta con permiso de escritura. Puedes probar la demo sin conexión ni privilegios de administrador.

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
