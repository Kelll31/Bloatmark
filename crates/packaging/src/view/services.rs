//! Services that a package installs, starts, stops or deletes.
use super::{
    contents::{Item, Value},
    files::component_facts,
    paths::Paths,
    read::{Cell, Package, Row},
};
use crate::names::fold;

pub(super) fn items(package: &Package, paths: &Paths) -> Vec<Item> {
    let services = package
        .rows("ServiceInstall")
        .map(|row| installed(row, paths));
    let controls = package.rows("ServiceControl");
    let controls = controls.map(|row| controlled(row, paths));
    paths.counted(services.chain(controls)).collect()
}

fn name(row: Row, paths: &Paths) -> String {
    let name = row.arc("Name").map(|name| paths.formatted(name));
    name.as_deref().unwrap_or_default().to_owned()
}

fn installed(row: Row, paths: &Paths) -> Item {
    let name = name(row, paths);
    let start = match row.int("StartType") {
        Some(0) => "start_boot",
        Some(1) => "start_system",
        Some(2) => "start_auto",
        Some(3) => "start_manual",
        Some(4) => "start_disabled",
        _ => "unknown",
    };
    let kind = row.bits("ServiceType");
    let mut types = vec![match kind & 0x3F {
        0x01 => "kernel_driver",
        0x02 => "file_system_driver",
        0x10 => "own_process",
        0x20 => "shared_process",
        _ => "unknown",
    }];
    if kind & 0x100 != 0 {
        types.push("interactive");
    }
    let control = row.bits("ErrorControl");
    let error = match control & 0xF {
        0 => "error_ignore",
        1 => "error_message",
        3 => "error_restart",
        _ => "unknown",
    };
    let vital = (control & 0x8000 != 0).then_some(Value::Code("yes"));
    let component = row.text("Component_");
    let text = |column| row.arc(column).map(|text| paths.formatted(text));
    let password = match row.cell("Password") {
        Cell::Secret(password) => Some(Value::Secret(password.clone())),
        Cell::Text(reference) => Some(Value::Text(reference.clone())),
        _ => None,
    };
    let source = ("ServiceInstall", row.text("ServiceInstall"));
    let item = Item::new("install", format!("{}\ninstall", fold(&name)), name, source)
        .maybe("display_name", text("DisplayName").as_ref())
        .maybe("program", paths.key_file(component).as_ref())
        .maybe("arguments", text("Arguments").as_ref())
        .fact("start", Value::Code(start))
        .fact("service_type", Value::Codes(types))
        .fact("on_error", Value::Code(error))
        .maybe("vital_service", vital)
        .maybe("account", text("StartName").as_ref())
        .maybe("password", password)
        .fact("depends_on", dependencies(row.text("Dependencies")))
        .fact("load_group", row.text("LoadOrderGroup"))
        .maybe("description", text("Description").as_ref());
    component_facts(item, paths, component)
}

fn dependencies(list: &str) -> String {
    let names = list.split("[~]").filter(|name| !name.is_empty());
    names.collect::<Vec<_>>().join(", ")
}

fn controlled(row: Row, paths: &Paths) -> Item {
    let name = name(row, paths);
    let events = row.bits("Event");
    let chosen = |codes: [(i32, &'static str); 3]| {
        let found = codes.into_iter().filter(|(bit, _)| events & bit != 0);
        Value::Codes(found.map(|(_, code)| code).collect())
    };
    let waits = match row.int("Wait") {
        Some(0) => Value::Code("no"),
        _ => Value::Code("yes"),
    };
    let arguments = row.arc("Arguments").map(|text| paths.formatted(text));
    let source = ("ServiceControl", row.text("ServiceControl"));
    let item = Item::new("control", format!("{}\ncontrol", fold(&name)), name, source)
        .fact(
            "on_install",
            chosen([(0x1, "start"), (0x2, "stop"), (0x8, "delete")]),
        )
        .fact(
            "on_uninstall",
            chosen([(0x10, "start"), (0x20, "stop"), (0x80, "delete")]),
        )
        .maybe("arguments", arguments.as_ref())
        .fact("waits", waits);
    component_facts(item, paths, row.text("Component_"))
}
