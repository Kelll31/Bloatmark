mod progress;

use super::{App, Issue, Lang, Message, Stage};
use bloatmark_studio::ui::{Kind, Tone, Ui};
use iced::{
    Center, Color, Element, Fill, Length,
    widget::{Space, checkbox, column, container, row, space, tooltip},
};
type View = Element<'static, Message>;

const LABELS: [[&str; 3]; 12] = [
    [
        "Чистая установка",
        "Clean installation",
        "Instalación limpia",
    ],
    [
        "Сверка файлов с MSI",
        "Installed file integrity",
        "Integridad de archivos",
    ],
    [
        "Ярлыки меню «Пуск»",
        "Start menu shortcuts",
        "Accesos del menú Inicio",
    ],
    [
        "Запуск без прав администратора",
        "Standard user launch",
        "Inicio sin privilegios",
    ],
    ["Сохранение проекта", "Save a project", "Guardar proyecto"],
    ["Восстановление файлов", "Repair files", "Reparar archivos"],
    ["Обновление версии", "Upgrade", "Actualizar versión"],
    [
        "Отказ в понижении версии",
        "Reject downgrade",
        "Bloqueo de versión anterior",
    ],
    [
        "Запуск после обновления",
        "Launch after upgrade",
        "Inicio tras actualización",
    ],
    [
        "Удаление через MSI",
        "Uninstall via MSI",
        "Desinstalar mediante MSI",
    ],
    [
        "Проверка остатков",
        "Check for leftovers",
        "Comprobar residuos",
    ],
    [
        "Сохранность проекта",
        "User project preserved",
        "Conservación del proyecto",
    ],
];

impl App {
    fn t(&self, ru: &'static str, en: &'static str, es: &'static str) -> &'static str {
        match self.lang {
            Lang::Ru => ru,
            Lang::En => en,
            Lang::Es => es,
        }
    }
    fn header(&self, u: Ui) -> View {
        let mut h = row![
            u.logo(),
            u.text("/").color(u.p.edge).size(19),
            u.bold("Hyper-V").size(14),
            u.text(self.t("Стенд MSI", "MSI lab", "Pruebas MSI"))
                .color(u.p.muted),
            space::horizontal()
        ]
        .align_y(Center)
        .spacing(13);
        let mut select = row![].align_y(Center).spacing(2);
        for lang in [Lang::Ru, Lang::En, Lang::Es] {
            let k = if lang == self.lang {
                Kind::Selected
            } else {
                Kind::Ghost
            };
            select = select.push(
                u.button(lang.code().to_ascii_uppercase(), k)
                    .padding([2, 10])
                    .height(27)
                    .on_press(Message::Lang(lang)),
            );
        }
        h = h.push(select);
        container(h)
            .height(52)
            .center_y(52)
            .width(Fill)
            .padding([0, 24])
            .into()
    }
    fn count(&self) -> usize {
        self.reports
            .iter()
            .flatten()
            .flat_map(|x| &x.checks)
            .filter(|c| c.status == "passed")
            .count()
    }
    fn result_cell(&self, u: Ui, product: usize, idx: usize) -> View {
        let c = self.reports[product]
            .as_ref()
            .and_then(|r| r.checks.get(idx));
        let (label, color) = match c.map(|x| x.status.as_str()) {
            Some("passed") => (self.t("Пройдено", "Passed", "Correcto"), u.p.sea),
            Some("failed") => (self.t("Ошибка", "Failed", "Error"), u.p.coral),
            Some("skipped") => (self.t("Пропуск", "Skipped", "Omitida"), u.p.muted),
            Some("reboot_required") => (
                self.t("Перезагрузка", "Restart required", "Reiniciar"),
                u.p.gold,
            ),
            _ => ("—", u.p.muted),
        };
        let code = c
            .and_then(|v| v.exit_code)
            .filter(|v| *v != 0)
            .map(|v| format!(" · {v}"))
            .unwrap_or_default();
        u.text(format!("{label}{code}"))
            .color(color)
            .size(12)
            .align_x(Center)
            .width(Length::FillPortion(3))
            .into()
    }
    fn matrix(&self, u: Ui) -> View {
        let p = u.p;
        let item = |name, version| {
            column![
                u.bold(name).size(13).width(Fill).align_x(Center),
                u.mono(version)
                    .size(11)
                    .color(p.muted)
                    .width(Fill)
                    .align_x(Center)
            ]
            .spacing(2)
            .width(Length::FillPortion(3))
        };
        let n = self.count();
        let head = row![
            u.heading(self.t("Проверки MSI", "MSI checks", "Pruebas MSI")),
            space::horizontal(),
            u.text(self.t("Пройдено", "Passed", "Superadas"))
                .size(12)
                .color(p.muted),
            u.mono(format!("{n} / 24"))
                .size(13)
                .color(if n == 24 { p.sea } else { p.text })
        ]
        .align_y(Center)
        .spacing(9);
        let columns = row![
            u.text(self.t("Действие", "Action", "Acción"))
                .color(p.muted)
                .size(12)
                .width(Length::FillPortion(6)),
            item("Cedar", "1.0.0 → 1.1.0"),
            item("Bloatmark", "0.1.0 → 0.1.1")
        ]
        .align_y(Center);
        let mut grid = column![
            container(head).center_y(38).width(Fill),
            container(columns)
                .center_y(48)
                .width(Fill)
                .padding([0, 10])
                .style(move |_| u.style(Tone::Raised))
        ];
        for (i, [ru, en, es]) in LABELS.into_iter().enumerate() {
            let line = row![
                row![
                    u.mono(format!("{:02}", i + 1))
                        .size(11)
                        .color(p.muted)
                        .width(24),
                    u.text(self.t(ru, en, es)).size(13)
                ]
                .width(Length::FillPortion(6))
                .align_y(Center),
                self.result_cell(u, 0, i),
                self.result_cell(u, 1, i)
            ]
            .align_y(Center);
            grid = grid
                .push(container(line).center_y(30).width(Fill).padding([0, 10]))
                .push(u.rule());
        }
        grid.width(Fill).into()
    }
    fn side(&self, u: Ui) -> View {
        let p = u.p;
        let pair = |key: &str, val: &str, color: Color| {
            container(
                row![
                    u.text(key).color(p.muted).size(12).width(Fill),
                    u.bold(val).color(color).size(12)
                ]
                .align_y(Center),
            )
            .center_y(28)
            .width(Fill)
        };
        let head = u.heading(self.t(
            "Две виртуальные машины",
            "Two virtual machines",
            "Dos máquinas virtuales",
        ));
        let disk = self
            .run
            .as_ref()
            .and_then(|r| r.root.to_str()?.get(..2))
            .unwrap_or("—");
        let details = column![
            pair(
                self.t("Выпуск", "Edition", "Edición"),
                "Windows 11 Enterprise Eval",
                p.text
            ),
            pair(
                self.t("Образ", "Image", "Imagen"),
                "26H2 · x64 · en-US",
                p.text
            ),
            pair(
                self.t("На одну ВМ", "Per VM", "Por máquina"),
                self.t(
                    "4 vCPU · 8 ГиБ ОЗУ",
                    "4 vCPU · 8 GiB RAM",
                    "4 vCPU · 8 GiB de RAM"
                ),
                p.text
            ),
            pair(
                self.t("VHDX на ВМ", "VHDX per VM", "VHDX por VM"),
                self.t(
                    "До 100 ГиБ · по мере записи",
                    "Up to 100 GiB · grows on write",
                    "Hasta 100 GiB · dinámico"
                ),
                p.text
            ),
            pair(
                self.t("Диск стенда", "Lab drive", "Disco de pruebas"),
                disk,
                p.blue
            ),
            pair(
                self.t("Консоль", "Console", "Consola"),
                "1920 × 1080 · 100%",
                p.text
            ),
            pair(
                self.t("Защита", "Security", "Seguridad"),
                "UEFI · vTPM · Secure Boot",
                p.text
            ),
            pair(
                self.t("Сеть", "Network", "Red"),
                self.t("Без сетевых карт", "No network adapters", "Sin adaptadores"),
                p.sea
            ),
            pair(
                self.t("Лимит на ВМ", "VM timeout", "Límite por VM"),
                self.t("45 мин", "45 min", "45 min"),
                p.text
            ),
        ];
        let intro=self.t(
            "Каждое приложение получит чистую Windows. Установщики запускаются только внутри ВМ.",
            "Each app gets a clean copy of Windows. Installers run only inside the VMs.",
            "Cada aplicación recibe un Windows limpio. Los instaladores se ejecutan solo en las máquinas virtuales.");
        let note=self.t(
            "Версия 0.1.1 собрана для проверки обновления. Обе ВМ и журналы останутся на диске после выключения.",
            "Version 0.1.1 is an upgrade fixture. Both VMs and their logs remain on disk after shutdown.",
            "La versión 0.1.1 sirve para probar la actualización. Ambas máquinas y sus registros se conservan tras el apagado.");
        let access = self.t(
            "Нужно 65 ГиБ на диске и 22 ГиБ свободной памяти.",
            "Requires 65 GiB of disk space and 22 GiB of free RAM.",
            "Se necesitan 65 GiB de disco y 22 GiB de RAM libres.",
        );
        let description = column![
            u.text(intro).size(13),
            u.text(note).size(13).color(p.muted),
            u.text(access).size(12).color(p.muted)
        ]
        .spacing(10);
        let panel = column![
            container(head).center_y(38),
            u.rule(),
            Space::new().height(4),
            details,
            Space::new().height(6),
            u.rule(),
            Space::new().height(13),
            description
        ];
        container(panel).width(336).into()
    }
    fn status(&self, u: Ui) -> View {
        let p = u.p;
        let (state, color) = match self.stage {
            Stage::Checking => (
                self.t(
                    "Сверяю SHA-256 образа, пакетов и программ…",
                    "Verifying ISO, package and tool hashes…",
                    "Verificando la imagen, los paquetes y las herramientas…",
                ),
                p.gold,
            ),
            Stage::Blocked => (
                self.t(
                    "Проверка файлов не пройдена",
                    "Preflight failed",
                    "Falló la comprobación",
                ),
                p.coral,
            ),
            Stage::Ready => (
                self.t(
                    "Образ и четыре MSI проверены",
                    "Image and four MSIs verified",
                    "Imagen y cuatro MSI verificados",
                ),
                p.sea,
            ),
            Stage::Inspecting => (
                self.t("Журнал прогона", "Run log", "Registro de pruebas"),
                p.blue,
            ),
            Stage::Running if self.status.is_empty() => (
                self.t(
                    "Ожидаю подтверждения UAC",
                    "Waiting for UAC approval",
                    "Esperando confirmación UAC",
                ),
                p.gold,
            ),
            Stage::Running => (self.t("Идёт прогон", "Running", "En curso"), p.gold),
            Stage::Passed => (
                self.t(
                    "Оба прогона завершены успешно",
                    "Both runs passed",
                    "Ambas pruebas superadas",
                ),
                p.sea,
            ),
            Stage::Failed => (
                self.t("Прогон не прошёл", "Run did not pass", "Prueba no superada"),
                p.coral,
            ),
        };
        let detail: String = match &self.error {
            Some(Issue::Layout) => self
                .t(
                    "Проверь расположение файлов в out\\hyperv",
                    "Check file locations in out\\hyperv",
                    "Revisa las rutas en out\\hyperv",
                )
                .into(),
            Some(Issue::Invalid) => self
                .t(
                    "Файлы отсутствуют или изменились",
                    "Files are missing or changed",
                    "Faltan archivos o han cambiado",
                )
                .into(),
            Some(Issue::Terms) => self
                .t(
                    "Не удалось проверить license.rtf",
                    "Could not verify license.rtf",
                    "No se pudo verificar license.rtf",
                )
                .into(),
            Some(Issue::Cancelled) => self
                .t(
                    "UAC отменён. ВМ не создавались.",
                    "UAC cancelled. No VMs created.",
                    "UAC cancelado. No se crearon máquinas.",
                )
                .into(),
            Some(Issue::Windows(err)) => err.clone(),
            None if self.stage == Stage::Ready => self
                .t(
                    "Для создания ВМ Windows запросит права администратора.",
                    "Windows will request administrator access to create the VMs.",
                    "Windows pedirá permiso de administrador para crear las máquinas.",
                )
                .into(),
            None if self.stage == Stage::Passed => self
                .t(
                    "Исходный диск не изменился. Оба отчёта проверены.",
                    "Base disk unchanged. Both reports verified.",
                    "Disco base intacto. Ambos informes verificados.",
                )
                .into(),
            None => self.progress_detail(),
        };
        let detail_color = if self.error.is_some() {
            p.coral
        } else {
            p.muted
        };
        let detail: View = if detail.chars().count() > 81 {
            let short = format!("{}…", detail.chars().take(78).collect::<String>());
            let full = container(u.text(detail).size(12))
                .max_width(540)
                .padding(10)
                .style(move |_| u.style(Tone::Raised));
            tooltip(
                u.text(short).size(12).color(detail_color),
                full,
                tooltip::Position::Top,
            )
            .into()
        } else {
            u.text(detail).size(12).color(detail_color).into()
        };
        row![u.bold(state).size(13).color(color), detail]
            .spacing(16)
            .align_y(Center)
            .width(Fill)
            .into()
    }
    fn actions(&self, u: Ui) -> View {
        let content: View = if matches!(
            self.stage,
            Stage::Passed | Stage::Running | Stage::Failed | Stage::Inspecting
        ) {
            let path = self
                .run
                .as_ref()
                .map(|r| r.root.display().to_string())
                .unwrap_or_default();
            row![
                u.mono(path).size(12).color(u.p.muted).width(Fill),
                if matches!(self.stage, Stage::Passed | Stage::Failed) {
                    View::from(
                        u.button(
                            self.t("Новый прогон", "New run", "Nueva prueba"),
                            Kind::Ghost,
                        )
                        .on_press(Message::Check),
                    )
                } else {
                    View::from(Space::new().width(1))
                },
                Space::new().width(12),
                u.button(
                    self.t("Открыть папку прогона", "Show run folder", "Abrir carpeta"),
                    Kind::Secondary
                )
                .on_press_maybe(
                    self.run
                        .as_ref()
                        .filter(|r| r.root.is_dir())
                        .map(|_| Message::Folder)
                )
            ]
            .align_y(Center)
            .into()
        } else {
            let check = checkbox(self.accepted)
                .size(17)
                .style(move |theme, stat| {
                    let mut style = checkbox::primary(theme, stat);
                    if matches!(stat, checkbox::Status::Active { is_checked: false }) {
                        style.border.color = u.p.control;
                    }
                    style
                })
                .text_size(13)
                .spacing(9)
                .text_shaping(iced::widget::text::Shaping::Advanced)
                .label(self.t(
                    "Принимаю условия Windows Evaluation для этих двух ВМ",
                    "I accept the Windows Evaluation terms for these two VMs",
                    "Acepto las condiciones de Windows Evaluation para estas dos máquinas",
                ))
                .on_toggle_maybe((self.stage == Stage::Ready).then_some(Message::Agree));
            let btn = if self.stage == Stage::Blocked {
                u.button(
                    self.t("Проверить снова", "Check again", "Volver a verificar"),
                    Kind::Secondary,
                )
                .on_press(Message::Check)
            } else {
                u.button(
                    self.t("Запустить проверку", "Start verification", "Iniciar prueba"),
                    Kind::Primary,
                )
                .on_press_maybe(self.may_start().then_some(Message::Start))
            };
            row![
                check,
                u.button(
                    self.t(
                        "Условия Microsoft",
                        "Microsoft terms",
                        "Condiciones de Microsoft"
                    ),
                    Kind::Link
                )
                .on_press(Message::Terms),
                space::horizontal(),
                btn
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        };
        container(column![self.status(u), content].spacing(12))
            .width(Fill)
            .padding([16, 24])
            .style(move |_| u.style(Tone::Raised))
            .into()
    }
    pub(super) fn view(&self) -> Element<'_, Message> {
        let u = self.ui();
        let body = container(row![self.matrix(u), self.side(u)].spacing(32))
            .padding([10, 24])
            .width(Fill);
        let pane = column![
            self.header(u),
            u.rule(),
            body,
            space::vertical(),
            u.rule(),
            self.actions(u)
        ]
        .max_width(1290)
        .height(self.size.height.min(740.));
        container(pane)
            .center(Fill)
            .style(move |_| u.style(Tone::Base))
            .into()
    }
}
