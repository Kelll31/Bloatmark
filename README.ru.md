<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/puff-on-dark.svg">
    <img src="assets/brand/puff-on-light.svg" alt="Bloatmark" width="320">
  </picture>
</h1>

<p align="center">
  <b>Насколько потяжелела новая версия?</b><br>
  Сравни расход памяти, место на диске и время запуска до и после обновления.
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.zip"><img src="docs/readme/download-ru.svg" alt="Скачать Bloatmark для Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-ru.svg" alt="Методика измерений"></a>&nbsp;
  <a href="CONTRIBUTING.ru.md"><img src="docs/readme/contribute-ru.svg" alt="Как помочь проекту"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi"><b>Установщик для Windows x64 · Alpha 2 (MSI)</b></a> · <a href="docs/ALPHA2-MSI.md">Установка и удаление</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2"><img src="docs/readme/release.svg" alt="Описание выпуска v0.1.0-alpha.2"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Скачать контрольные суммы SHA-256"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-ru.svg" alt="Статус проекта"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="Лицензия MIT"></a>
  <br><a href="https://rustyard.store/apps/bloatmark/"><img src="https://rustyard.store/badge.svg" width="139" height="24" alt="В каталоге Rustyard"></a>
  <a href="https://github.com/jaywcjlove/awesome-rust-apps#system-monitoring--management"><img src="https://awesome.re/mentioned-badge-flat.svg" width="132" height="24" alt="В списке Awesome Rust Apps"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · Участники проекта"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-ru.svg" alt="Скачивания ZIP для Windows x64 за все выпуски"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-ru.svg" alt="Звёзды на GitHub"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Русский</b> · <a href="README.es.md">Español</a>
</p>

![Сравнение 7-Zip 26.06 и 26.07 в Windows 11](docs/images/compare-ru.png)

## 7-Zip в Windows 11

Каждую версию установили из официального MSI x64 на трёх чистых виртуальных машинах. Затем в файловом менеджере 7-Zip открыли пустую папку. Установщик стал больше на **3 КиБ**. [Замеры и ограничения](docs/7ZIP.md).

| 7-Zip x64 | 26.06 | 26.07 | Изменение |
| --- | ---: | ---: | ---: |
| Установщик MSI | 1,911 МиБ | 1,914 МиБ | +3 КиБ |
| Занято на NTFS | 5,832 МиБ | 5,84 МиБ | +8 КиБ |
| Первый ответ окна | 3428 мс | 695 мс | −2733 мс |
| Частная физическая память | 2,195 МиБ | 2,16 МиБ | −36 КиБ |

Первый запуск 26.06 занял **0,71 с, 6,67 с и 3,43 с** на трёх ВМ. При таком разбросе одной медианы мало, чтобы судить об ускорении.

Запусти `bloatmark.exe` и нажми **«Сравнить 7-Zip»**. Выбери метрику, чтобы увидеть отдельные наблюдения. **X** или **Ч** меняет версии местами. В сравнении учтены первый запуск после чистой установки и 120 секунд работы в покое. Прочерк означает, что для показателя нет пригодных данных.

**Это сравнение уже есть в MSI и портативном ZIP по ссылкам выше.** Сеть для него не нужна. Его также можно [собрать из исходников](#сборка-из-исходников).

## Первый запуск Alpha 2

У MSI и EXE нет подписи Authenticode. Перед запуском сверь [SHA-256 установщика](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi.sha256) или проверь ZIP по файлу `SHA256SUMS`.

- **MSI** · Подтверди установку с правами администратора. Открой **Bloatmark** или **Bloatmark Studio** через «Пуск». Для проектов и импортируемых файлов выбери папку с правом записи.
- **Портативная версия** · Распакуй ZIP целиком в папку с правом записи. Демо работает без установки, подключения к сети и прав администратора.

| Что открыть | Что попробовать |
| --- | --- |
| **bloatmark.exe** | Нажми «Сравнить 7-Zip». Клавиша X меняет версии местами |
| **bloatmark-studio.exe** | Встроенный учебный план из 14 записей. Выбери `app/preset.json`, укажи решение и сохрани копию |
| **START.ru.html** | Отчёт, карточка для публикации, каталог и примеры наград. Открывается с диска |
| **bloatmark-community.exe** | Консольные инструменты для участников и сопровождающих проекта |

Приложение поддерживает русский, английский и испанский. Язык меняется в правом верхнем углу или по **Alt+L**. **Alt+T** переключает тему. В меню **Alt+M** есть настройки, методика и диагностика.

## Сборка из исходников

Понадобятся rustup, MSVC Build Tools и Windows SDK. Версия Rust закреплена в `rust-toolchain.toml`. Первая сборка требует доступа к реестру Cargo или заполненного кэша. Для автономного отчёта достаточно одной команды.

```console
cargo run --locked --no-default-features -- demo --lang ru --out out/demo
```

Открой `out/demo/index.html`. Для каждого экспорта выбирай новую папку. При просмотре Bloatmark не устанавливает 7-Zip и не запускает виртуальные машины. Эти команды открывают нативный интерфейс и собирают автономный сайт.

```console
cargo run --locked -- --lang ru index open
cargo run --locked -- --lang ru index build --out out/site
```

В [справке по CLI](docs/DATA.md) есть отдельное учебное задание с планом пакета и проверкой лимитов. Для замера самого Bloatmark выполни `cargo run --release --locked -- lab self-profile --screen report --seconds 5 --lang ru --out out/self`.

![Редактор плана](docs/images/studio-ru.png)

Интерфейс написан на Rust с Iced. По умолчанию используется tiny-skia, для отдельной сборки с ускорением DirectX 12 есть `--features gpu`. Все экраны горизонтальные.

## Измерения и пакеты

1. Выполни `bloatmark doctor --json`. Для новых замеров нужен [изолированный стенд Hyper-V](docs/LAB.md). Встроенная лаборатория работает по фиксированным тестовым сценариям. Данные 7-Zip собраны отдельно. Запуск произвольного установщика пока недоступен. Studio может [открыть и сравнить любые MSI](docs/STUDIO.md#open-and-compare-msi-packages) без установки.
2. Для разрешённых переносимых файлов доступны [Studio](docs/STUDIO.md), [экспорт WiX и локальная сборка MSI](docs/PACKAGING.md). Новый пакет требует отдельной проверки установки, ремонта, обновления и удаления в чистых гостевых системах.
3. [Матрица поддержки](docs/SUPPORT.md) и [отчёт о проверках](docs/WINDOWS-TESTS.md) перечисляют ограничения.

## Участие

![Bloatmark Navigator](community/levels/navigator.svg)

Можно предложить идею, помочь с переводом, описать ошибку или прислать исправление на Rust. [Награды](docs/RECOGNITION.md) включают пять уровней по принятым PR, отдельный значок за реализованную идею и 12 отметок по направлениям. Карточка и значки на английском. В личном профиле участника есть Markdown для GitHub. Локальная галерея содержит вымышленные профили. Публикацию реальных наград включает владелец проекта.

[Команды и форматы](docs/DATA.md) · [Каталог](docs/CATALOG-UI.md) · [Интерфейс](docs/DESIGN.md) · [Быстродействие](docs/PERFORMANCE.md) · [Безопасность](SECURITY.md)

Исходный код и оригинальная графика Bloatmark распространяются по лицензии [MIT](LICENSE). Автор SVG с фугу — Kelll31. При копировании сохраняй уведомление об авторских правах и текст разрешения. Не выдавай форк за официальный выпуск Bloatmark.

Для шрифтов действует OFL, для остальных сторонних компонентов — их собственные лицензии. [Графика и сторонние компоненты](docs/LICENSING.md)

Перед удалением сохрани рабочие планы, результаты, базы и папку объектов. Настройки и файлы, импортированные в Studio, находятся в `%LOCALAPPDATA%\Bloatmark`. Удаление переносимой папки не меняет список виртуальных машин.
