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
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.zip"><img src="docs/readme/download-ru.svg" alt="Скачать Bloatmark для Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-ru.svg" alt="Методика измерений"></a>&nbsp;
  <a href="CONTRIBUTING.ru.md"><img src="docs/readme/contribute-ru.svg" alt="Как помочь проекту"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi"><b>Установщик для Windows x64 · Alpha 1 (MSI)</b></a> · <a href="docs/ALPHA1-MSI.md">Установка и удаление</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1"><img src="docs/readme/release.svg" alt="Описание выпуска v0.1.0-alpha.1"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Скачать контрольные суммы SHA-256"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-ru.svg" alt="Статус проекта"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="Лицензия MIT"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-ru.svg" alt="Скачивания ZIP для Windows x64 за все выпуски"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-ru.svg" alt="Звёзды на GitHub"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · Участники проекта"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Русский</b> · <a href="README.es.md">Español</a>
</p>

![Сравнение версий Cedar](docs/images/compare-ru.png)

Демо показывает, сколько ресурсов потребляют две версии Cedar для Windows и какие файлы остаются после удаления. Нажми на строку, чтобы увидеть отдельные замеры. В Studio можно выбрать, какие изменения включить в пакет.

## Первый запуск Alpha 1

У MSI и EXE нет подписи Authenticode. Перед запуском сверь [SHA-256 установщика](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi.sha256) или проверь ZIP по файлу `SHA256SUMS`.

- **MSI** · Подтверди установку с правами администратора. Открой **Bloatmark** или **Bloatmark Studio** через «Пуск». Для проектов и импортируемых файлов выбери папку с правом записи.
- **Портативная версия** · Распакуй ZIP целиком в папку с правом записи. Демо работает без установки, подключения к сети и прав администратора.

| Что открыть | Что попробовать |
| --- | --- |
| **bloatmark.exe** | Нажми «Открыть демо», выбери Cedar 1.1.0 и перейди в «Сравнение». Клавиша X меняет версии местами |
| **bloatmark-studio.exe** | Встроенный учебный план из 14 записей. Выбери `app/preset.json`, укажи решение и сохрани копию |
| **START.ru.html** | Отчёт, карточка для публикации, каталог и примеры наград. Открывается с диска |
| **bloatmark-community.exe** | Консольные инструменты для участников и сопровождающих проекта |

Приложение поддерживает русский, английский и испанский. Язык меняется в правом верхнем углу или по **Alt+L**. **Alt+T** переключает тему. В меню **Alt+M** есть настройки, методика и диагностика.

## Что показывают примеры

| Cedar DEMO | 1.0.0 | 1.1.0 | Изменение |
| --- | ---: | ---: | ---: |
| Занято на диске | 100 МиБ | 125 МиБ | +25% |
| Частная физическая память | 80 МиБ | 88 МиБ | +10% |
| Выделенная частная память | 120 МиБ | 144 МиБ | +20% |
| Записи автозагрузки | 0 | 1 | +1 |
| Остатки программы | 0 МиБ | 3 МиБ | +3 МиБ |
| Данные пользователя | 2 МиБ | 2 МиБ | 0 |

В DEMO используются синтетические данные. При смене базы сравнения диск даёт −20%. Три значения памяти для новой версии равны 87, 88 и 89 МиБ. После закрытия окна в примере нет замеров. На их месте стоит прочерк.

## Сборка из исходников

Понадобятся rustup, MSVC Build Tools и Windows SDK. Версия Rust закреплена в `rust-toolchain.toml`. Первая сборка требует доступа к реестру Cargo или заполненного кэша. Для автономного отчёта достаточно одной команды.

```console
cargo run --locked --no-default-features -- demo --lang ru --out out/demo
```

Открой `out/demo/index.html`. Для каждого экспорта выбирай новую папку. Исходный контрольный план содержит три записи. Встроенный пример Studio расширен до 14 записей для работы с фильтрами.

```console
cargo run --locked -- --lang ru index open
cargo run --locked -- --lang ru studio open out/demo/plan.json
cargo run --locked -- compare out/demo/v1.json out/demo/v2.json --json
cargo run --locked -- plan lint out/demo/plan.json --json
cargo run --release --locked -- lab self-profile --screen report --seconds 5 --lang ru --out out/self
```

В учебном плане сборка заблокирована, поэтому `plan lint` возвращает код 6. В демо нет исходных бинарных файлов. Самозамер сохраняет кадр окна и отдельный JSON с расходом ресурсов процесса Bloatmark.

![Редактор плана](docs/images/studio-ru.png)

Интерфейс написан на Rust с Iced. По умолчанию используется tiny-skia, для отдельной сборки с ускорением DirectX 12 есть `--features gpu`. Все экраны горизонтальные.

## Измерения и пакеты

1. Выполни `bloatmark doctor --json`. Для настоящих опытов нужен [изолированный стенд Hyper-V](docs/LAB.md). В этой альфе лаборатория запускает только встроенные сценарии Cedar. Проверять другие приложения пока нельзя.
2. Для разрешённых переносимых файлов доступны [Studio](docs/STUDIO.md), [экспорт WiX и локальная сборка MSI](docs/PACKAGING.md). Новый пакет требует отдельной проверки установки, ремонта, обновления и удаления в чистых гостевых системах.
3. [Матрица поддержки](docs/SUPPORT.md) и [отчёт о проверках](docs/WINDOWS-TESTS.md) перечисляют ограничения.

## Участие

![Bloatmark Navigator](community/levels/navigator.svg)

Можно предложить идею, помочь с переводом, описать ошибку или прислать исправление на Rust. [Награды](docs/RECOGNITION.md) включают пять уровней по принятым PR, отдельный значок за реализованную идею и 12 отметок по направлениям. Карточка и значки на английском. В личном профиле участника есть Markdown для GitHub. Локальная галерея содержит вымышленные профили. Публикацию реальных наград включает владелец проекта.

[Команды и форматы](docs/DATA.md) · [Каталог](docs/CATALOG-UI.md) · [Интерфейс](docs/DESIGN.md) · [Быстродействие](docs/PERFORMANCE.md) · [Безопасность](SECURITY.md)

Исходный код и оригинальная графика Bloatmark распространяются по лицензии [MIT](LICENSE). Автор SVG с фугу — Kelll31. При копировании сохраняй уведомление об авторских правах и текст разрешения. Не выдавай форк за официальный выпуск Bloatmark.

Для шрифтов действует OFL, для остальных сторонних компонентов — их собственные лицензии. [Графика и сторонние компоненты](docs/LICENSING.md)

Перед удалением сохрани рабочие планы, результаты, базы и папку объектов. Настройки находятся в `%LOCALAPPDATA%\Bloatmark`. Удаление переносимой папки не меняет список виртуальных машин.
