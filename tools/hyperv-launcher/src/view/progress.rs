//! Presentation only. The controller log and the status used to verify a run
//! stay untouched, even when the operator changes language during a run.
use super::{App, Stage};

fn product(name: &str) -> Option<&'static str> {
    match name {
        "cedar" => Some("Cedar"),
        "bloatmark" => Some("Bloatmark"),
        _ => None,
    }
}

impl App {
    pub(super) fn progress_detail(&self) -> String {
        let line = self.status.as_str();
        let detail = match line {
            "Reading prior evidence from the powered-off guests" => self.t(
                "Чтение прежних результатов с выключенных ВМ.",
                "Reading previous results from the powered-off VMs.",
                "Leyendo los resultados anteriores de las máquinas apagadas.",
            ),
            "Original evidence retained. Preparing fresh Windows disks" => self.t(
                "Сохранил прежние результаты. Готовлю чистые диски Windows.",
                "Previous results retained. Preparing fresh Windows disks.",
                "Resultados anteriores guardados. Preparando discos nuevos de Windows.",
            ),
            "Created private operator directory" => self.t(
                "Создана закрытая папка прогона.",
                "Private run folder created.",
                "Se creó la carpeta privada de la prueba.",
            ),
            "Verified local resources, four MSI files, payloads and tool digests" => self.t(
                "Проверены ресурсы, четыре MSI, их содержимое и хеши программ.",
                "Local resources, four MSIs, payloads and tool hashes verified.",
                "Se verificaron los recursos, los cuatro MSI, su contenido y las herramientas.",
            ),
            "Both powered-off hardware profiles are ready" => self.t(
                "Обе ВМ настроены и выключены.",
                "Both VMs are configured and powered off.",
                "Ambas máquinas están configuradas y apagadas.",
            ),
            "Hardware verified. Windows has not been deployed" => self.t(
                "Конфигурация ВМ проверена. Windows ещё не установлена.",
                "VM configuration verified. Windows has not been installed.",
                "Configuración verificada. Windows aún no se ha instalado.",
            ),
            "Verifying the complete Microsoft ISO before mounting it" => self.t(
                "Проверка ISO-образа Microsoft перед подключением.",
                "Verifying the Microsoft ISO before mounting it.",
                "Verificando la imagen ISO de Microsoft antes de montarla.",
            ),
            "Applying Windows to the new 100 GiB disk with DISM" => self.t(
                "DISM разворачивает Windows на динамическом диске до 100 ГиБ.",
                "DISM is applying Windows to a dynamic disk of up to 100 GiB.",
                "DISM está instalando Windows en un disco dinámico de hasta 100 GiB.",
            ),
            "Computing the disk digest before creating independent copies" => self.t(
                "Расчёт SHA-256 базового диска перед созданием отдельных дисков ВМ.",
                "Computing the base disk SHA-256 before creating separate VM disks.",
                "Calculando el SHA-256 del disco base antes de crear los discos de las máquinas.",
            ),
            "Waiting for DISM, verified UEFI setup and unmount on the original drive" => self.t(
                "Ожидание завершения DISM, проверки UEFI и отключения исходного диска.",
                "Waiting for DISM, UEFI checks and the original disk to unmount.",
                "Esperando a que finalicen DISM, la verificación UEFI y el desmontaje del disco.",
            ),
            "Original controller has stopped before first guest boot. Copying the detached parent" => {
                self.t(
                    "Копирование базового диска Windows и сверка SHA-256.",
                    "Copying the Windows base disk and comparing SHA-256.",
                    "Copiando el disco base de Windows y verificando SHA-256.",
                )
            }
            "Destination base SHA-256 verified. Both child disks will use the new drive" => self.t(
                "SHA-256 копии совпал. Оба диска ВМ будут на новом накопителе.",
                "Base copy SHA-256 verified. Both VM disks will use the new drive.",
                "SHA-256 de la copia verificado. Ambas máquinas usarán la nueva unidad.",
            ),
            "Both independent MSI verification matrices passed" if self.stage == Stage::Failed => {
                self.t(
                    "Контроллер сообщил об успехе, но подтвердить результат не удалось.",
                    "The controller reported success, but the result could not be verified.",
                    "El controlador indicó éxito, pero no se pudo confirmar el resultado.",
                )
            }
            "Both independent MSI verification matrices passed" => self.t(
                "Контроллер сообщил об успехе обоих прогонов MSI.",
                "The controller reported that both MSI runs passed.",
                "El controlador indicó que ambas pruebas MSI se superaron.",
            ),
            _ => return self.guest_event(line).unwrap_or_else(|| line.to_owned()),
        };
        detail.into()
    }

    fn guest_event(&self, line: &str) -> Option<String> {
        // Match complete event shapes only. A diagnostic with an extra suffix,
        // a new status or an unrecognised product must remain readable verbatim.
        if let Some(created) = line.strip_prefix("Created empty Bloatmark-") {
            let (name, rest) = created.split_once('-')?;
            let (suffix, id) = rest.strip_suffix(')')?.split_once(" (")?;
            if suffix.len() != 10 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            uuid::Uuid::try_parse(id).ok()?;
            let text = self.t(
                "Создана пустая ВМ",
                "Empty VM created",
                "Máquina vacía creada",
            );
            return Some(format!("{} · {text} · {id}", product(name)?));
        }
        if let Some(name) = line
            .strip_prefix("Checked ")
            .and_then(|s| s.strip_suffix(" hardware, no network, disk or media attached"))
        {
            let text = self.t(
                "ВМ проверена. Сеть, диски и носители отключены",
                "VM verified with no network, disks or media attached",
                "Máquina verificada sin red, discos ni medios conectados",
            );
            return Some(format!("{} · {text}", product(name)?));
        }
        if let Some(moved) = line.strip_prefix("Relocating empty ") {
            let (name, id) = moved.strip_suffix(" using Hyper-V")?.split_once(" VM ")?;
            uuid::Uuid::try_parse(id).ok()?;
            let text = self.t(
                "Перенос пустой ВМ",
                "Moving empty VM",
                "Traslado de máquina vacía",
            );
            return Some(format!("{} · {text} · {id}", product(name)?));
        }
        let (name, event) = line.split_once(' ')?;
        let app = product(name)?;
        if let Some(timed) = event.strip_prefix("after ") {
            let (seconds, state) = timed.split_once(" s: ")?;
            if !seconds.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let seconds = seconds.parse::<u64>().ok()?;
            let text = self.guest_state(state)?;
            // The controller records elapsed seconds only on transitions or
            // timeout. This is the timestamp of an event, never a live clock.
            let stamp = self.t("отметка", "logged at", "registro");
            let unit = self.t("с", "s", "s");
            return Some(format!("{app} · {text} · {stamp} +{seconds} {unit}"));
        }
        let text = match event {
            "configuration on target verified, VM remains off" => self.t(
                "Настройки после переноса проверены, ВМ выключена",
                "Configuration verified after the move, VM still off",
                "Configuración verificada tras el traslado, máquina apagada",
            ),
            "guest staged with an isolated disk" => self.t(
                "Подготовлена ВМ с отдельным диском",
                "VM prepared with a separate disk",
                "Máquina preparada con un disco independiente",
            ),
            "started, awaiting first interactive sign-in" => self.t(
                "ВМ запущена, ожидание первого входа в Windows",
                "VM started, waiting for the first Windows sign-in",
                "Máquina iniciada, esperando el primer inicio de sesión en Windows",
            ),
            "awaiting normal shutdown (25 minute limit)" => self.t(
                "Штатное выключение Windows · до 25 минут",
                "Waiting for Windows to shut down · up to 25 minutes",
                "Esperando el apagado de Windows · hasta 25 minutos",
            ),
            "evidence: passed" => self.t(
                "Результаты собраны, проверка пройдена",
                "Results collected, verification passed",
                "Resultados recopilados, prueba superada",
            ),
            "evidence: failed" => self.t(
                "Результаты собраны, проверка не пройдена",
                "Results collected, verification failed",
                "Resultados recopilados, prueba fallida",
            ),
            "evidence: incomplete" => self.t(
                "Получены неполные результаты",
                "Incomplete results collected",
                "Se recopilaron resultados parciales",
            ),
            "evidence: not_run" => self.t(
                "По данным отчёта проверка не запускалась",
                "The report indicates no checks ran",
                "El informe indica que no se ejecutaron pruebas",
            ),
            "evidence: reboot_required" => self.t(
                "По данным отчёта нужна перезагрузка Windows",
                "The report indicates Windows needs a restart",
                "El informe indica que hay que reiniciar Windows",
            ),
            _ => return None,
        };
        Some(format!("{app} · {text}"))
    }

    fn guest_state(&self, state: &str) -> Option<&'static str> {
        Some(match state {
            "starting" => self.t("Запуск ВМ", "Starting VM", "Iniciando la máquina"),
            "waiting for heartbeat" => self.t(
                "Ожидание сигнала от Windows",
                "Waiting for the Windows heartbeat",
                "Esperando la señal de Windows",
            ),
            "guest account pending" => self.t(
                "Ожидание доступа к учётной записи Windows",
                "Waiting for the Windows account to be available",
                "Esperando acceso a la cuenta de Windows",
            ),
            "guest transport pending" => self.t(
                "Ожидание связи с Windows",
                "Waiting for a connection to Windows",
                "Esperando conexión con Windows",
            ),
            "guest query pending" => self.t(
                "Ожидание ответа Windows на запрос",
                "Waiting for Windows to answer the query",
                "Esperando la respuesta de Windows a la consulta",
            ),
            "waiting for guest" => self.t(
                "Ожидание ответа ВМ",
                "Waiting for the VM to respond",
                "Esperando respuesta de la máquina",
            ),
            "preparing" => self.t(
                "Подготовка проверки в Windows",
                "Preparing checks in Windows",
                "Preparando las pruebas en Windows",
            ),
            "install" => self.t(
                "Чистая установка MSI",
                "Clean MSI installation",
                "Instalación limpia del MSI",
            ),
            "launch" => self.t(
                "Запуск без прав администратора",
                "Standard user launch",
                "Inicio sin privilegios de administrador",
            ),
            "upgrade" => self.t(
                "Восстановление и обновление",
                "Repair and upgrade",
                "Reparación y actualización",
            ),
            "relaunch" => self.t(
                "Запуск после обновления",
                "Launch after upgrade",
                "Inicio tras la actualización",
            ),
            "uninstall" => self.t(
                "Удаление MSI и проверка остатков",
                "MSI uninstall and cleanup check",
                "Desinstalación del MSI y revisión de residuos",
            ),
            "residue" => self.t(
                "Проверка сохранности проекта",
                "Checking the saved project",
                "Verificando la conservación del proyecto",
            ),
            "report" => self.t(
                "В Windows записан отчёт",
                "Report written in Windows",
                "Informe guardado en Windows",
            ),
            "complete" => self.t(
                "Сеанс завершён, сбор результатов",
                "Session ended, collecting results",
                "Sesión finalizada, recopilando resultados",
            ),
            "stopping" => self.t(
                "Завершение работы Windows",
                "Windows shutting down",
                "Apagando Windows",
            ),
            "off" => self.t(
                "ВМ выключена, сбор результатов",
                "VM off, collecting results",
                "Máquina apagada, recopilando resultados",
            ),
            "bootstrap failed" => self.t(
                "Ошибка запуска проверки в Windows",
                "Verification failed to start in Windows",
                "No se pudo iniciar la prueba en Windows",
            ),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lang;

    #[test]
    fn event_time_and_language_are_display_only() {
        let mut app = App::new(Lang::Ru);
        app.stage = Stage::Inspecting;
        let event = "cedar after 138 s: guest transport pending";
        app.status = event.into();
        assert_eq!(
            app.progress_detail(),
            "Cedar · Ожидание связи с Windows · отметка +138 с"
        );
        app.lang = Lang::Es;
        assert_eq!(
            app.progress_detail(),
            "Cedar · Esperando conexión con Windows · registro +138 s"
        );
        assert_eq!(app.status, event);
        assert_eq!(app.stage, Stage::Inspecting);
        assert!(!app.may_start());
    }

    #[test]
    fn known_events_fit_the_status_line_in_all_languages() {
        for lang in [Lang::Ru, Lang::En, Lang::Es] {
            let mut app = App::new(lang);
            for state in [
                "starting",
                "waiting for heartbeat",
                "waiting for guest",
                "guest account pending",
                "guest transport pending",
                "guest query pending",
                "preparing",
                "install",
                "launch",
                "upgrade",
                "relaunch",
                "uninstall",
                "residue",
                "report",
                "complete",
                "off",
                "bootstrap failed",
            ] {
                app.status = format!("bloatmark after 2700 s: {state}");
                let detail = app.progress_detail();
                assert!(
                    detail.starts_with("Bloatmark · ") && detail.contains("+2700 "),
                    "{detail}"
                );
                assert!(detail.chars().count() <= 81, "{detail}");
            }
            for event in [
                "Created empty Bloatmark-cedar-e51ab2c8a9 (00112233-4455-6677-8899-aabbccddeeff)",
                "Checked cedar hardware, no network, disk or media attached",
                "Relocating empty cedar VM 00112233-4455-6677-8899-aabbccddeeff using Hyper-V",
                "cedar started, awaiting first interactive sign-in",
                "cedar awaiting normal shutdown (25 minute limit)",
                "cedar evidence: passed",
                "cedar evidence: incomplete",
                "cedar evidence: failed",
                "cedar evidence: reboot_required",
            ] {
                app.status = event.into();
                let detail = app.progress_detail();
                assert!(
                    detail.starts_with("Cedar · ") && detail.chars().count() <= 81,
                    "{detail}"
                );
            }
        }
    }

    #[test]
    fn preserve_diagnostics_and_unknown_log_lines_verbatim() {
        let mut app = App::new(Lang::Ru);
        for event in [
            "FAILED: transfer failed",
            "cedar error: unknown guest response",
            "Waiting for DISM, unexpected error",
            "Original controller has stopped unexpectedly",
            "cedar after 7 s: complete with errors",
            "cedar after +2 s: launch",
            "bloatmark evidence: failed (123)",
            "other after 9 s: install",
        ] {
            app.status = event.into();
            assert_eq!(app.progress_detail(), event);
        }
    }

    #[test]
    fn setup_and_copy_events_use_the_selected_language() {
        let mut app = App::new(Lang::Ru);
        for event in [
            "Created private operator directory",
            "Verified local resources, four MSI files, payloads and tool digests",
            "Both powered-off hardware profiles are ready",
            "Hardware verified. Windows has not been deployed",
            "Verifying the complete Microsoft ISO before mounting it",
            "Applying Windows to the new 100 GiB disk with DISM",
            "Computing the disk digest before creating independent copies",
            "Waiting for DISM, verified UEFI setup and unmount on the original drive",
            "Original controller has stopped before first guest boot. Copying the detached parent",
            "Destination base SHA-256 verified. Both child disks will use the new drive",
        ] {
            app.status = event.into();
            let labels = [Lang::Ru, Lang::En, Lang::Es].map(|lang| {
                app.lang = lang;
                let detail = app.progress_detail();
                assert!(detail.chars().count() <= 81, "{detail}");
                detail
            });
            assert_ne!(labels[0], labels[1]);
            assert_ne!(labels[1], labels[2]);
        }
    }
}
