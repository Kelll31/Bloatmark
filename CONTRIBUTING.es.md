# Mejora Bloatmark

[English](CONTRIBUTING.md) · [Русский](CONTRIBUTING.ru.md) · [Proyecto](README.es.md) · [Convivencia](CODE_OF_CONDUCT.md)

Puedes empezar con una frase, una prueba o un problema reproducible. El primer PR integrado concede el nivel Explorer. También cuentan las traducciones y la documentación.

![Explorer](community/levels/explorer.svg)

## Elige una primera tarea

| Tiempo | Cambio | Cómo comprobarlo |
| --- | --- | --- |
| 5 min | [Propón una idea o informa de un error](https://github.com/Kelll31/Bloatmark/issues/new/choose) | Explica la tarea, los pasos y el resultado esperado. Puedes escribir en español |
| 10 min | Mejora una frase de la [interfaz](locales/es/) o una instrucción | Indica la clave, la frase nueva y la pantalla |
| 20 min | [Prueba una receta de Cedar](docs/LAB.md#contribute-a-recipe) | Define una señal objetiva y muestra la planificación sin instalación |
| 30 min | [Corrige una clasificación](docs/CORRECTIONS.md) | Usa un ejemplo ficticio, una prueba de regresión y los recuentos que cambiarán |
| Con laboratorio | [Repite una medición](docs/METHOD.md) | Incluye los ID públicos, perfil, huella del instalador, método, controles, intentos fallidos, rangos y medianas |
| Desarrollo | Mejora [Studio](docs/STUDIO.md), el [empaquetado](docs/PACKAGING.md), el recolector o la CLI | Cambia el código Rust, añade una prueba y describe el resultado visible |

### Tu primera edición

Busca `report_median_hint` en [el informe en español](locales/es/report.toml). Es la indicación que aparece debajo del título de la comparación. Cambia el texto que sigue al signo igual y ejecuta estos comandos desde la raíz del proyecto.

```console
cargo run --locked -p bloatmark-community -- translations
cargo run --locked -- demo --lang es --out out/wording
```

Abre `out/wording/index.html`. Comprueba la vista de 390 px y el tema oscuro. Conserva las unidades, las claves y los campos entre llaves. La raya indica un valor desconocido y el cero indica una medición. La [guía de traducción](docs/TRANSLATING.md) explica cómo generar una plantilla. También puedes sugerir una frase a través del formulario de traducción sin instalar Rust.

### Enviar una mejora

1. Crea una rama en tu copia del repositorio. Reúne en un mismo PR los cambios relacionados.
2. Describe el problema, la comprobación y lo que queda por verificar. Enlaza la propuesta pública. Si la idea era de otra persona y quiere que figure su nombre, escribe `Idea by @login`.
3. Envía solo texto. Elimina datos personales, rutas reales, credenciales, binarios, archivos comprimidos, trazas y registros. Utiliza datos ficticios. El [filtro de entrada](docs/INTAKE.md) detecta algunos casos. Revisa también el contenido a mano.
4. Responde a los comentarios en el mismo PR. Sigue la [política de seguridad](SECURITY.md) para tratar casos confidenciales.

Usamos Rust para código y pruebas, y TOML para recetas y mensajes. Las recetas describen entradas y señales observables. Evita comandos de shell y descargas. Los ensayos solo admiten los ejemplos Cedar integrados en una máquina virtual dedicada.

## Insignia para el perfil

| PR integrados | Nivel |
| ---: | --- |
| 1 | ![Explorer](community/levels/explorer.svg) |
| 3 | ![Diver](community/levels/diver.svg) |
| 10 | ![Navigator](community/levels/navigator.svg) |
| 25 | ![Captain](community/levels/captain.svg) |
| 50 | ![Admiral](community/levels/admiral.svg) |

Los nombres de niveles, insignias, tarjetas y bloques de Markdown para el perfil están solo en inglés. Cada tipo de aporte obtiene un sello vinculado al primer PR correspondiente. También se reconoce una idea aplicada sin que su autor escriba código. Las [reglas de reconocimiento](docs/RECOGNITION.md) explican cómo confirmar, corregir u ocultar un perfil.

```console
cargo run --locked -p bloatmark-community -- preview --out out/community
```

Abre `out/community/index.es.html`. Los ejemplos usan nombres ficticios y enlaces locales. Cuando el propietario publique el proyecto y active la galería, busca tu nombre en la rama `recognition`. Copia el Markdown de tu tarjeta, insignia o sello en el README de tu perfil de GitHub. La imagen se actualiza sin cambiar la dirección. Es un reconocimiento de Bloatmark, independiente de los logros internos de GitHub.

Consulta [los comandos de verificación](CONTRIBUTING.md#verify-code-changes). Las pruebas de instalación y reinicio requieren una máquina virtual aislada.

Al aportar código, aceptas distribuirlo bajo la misma licencia [MIT](LICENSE) que el código fuente de Bloatmark. Conserva los avisos de derechos de autor y de permiso. Las fuentes y otros componentes de terceros mantienen sus propias licencias.
