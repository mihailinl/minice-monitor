//! What Monitor says, in the system's language (glass `i18n`: English, or Russian when the system is Russian).
//!
//! - `tr("Open")`: a fixed string; the English text is the key.
//! - `trf("Rename “{name}”", &[("name", n)])`: a template with named slots (Russian word order differs).
//! - `trn("{n} item|{n} items", n)`: a count; the Russian entry has three forms, `"{n} объект|{n} объекта|{n} объектов"`.
//! - `trk!("Folder")`: marks a key kept in a `const` table and translated where it is shown (`tr(kind.label)`).
//!
//! (`tr`, not `t`: `t` is the tokens in most views.)
//!
//! The tests below read `src/` and fail when a key has no Russian entry, an entry is unused, or an English-looking
//! literal sits outside these calls (the allow-list says why each exception is not UI).
use minice_glass::i18n::{self, Lang};
use std::collections::HashMap;
use std::sync::OnceLock;

/// The language Monitor speaks. Test builds speak English unless a test scopes Russian (`i18n::scoped`), so their
/// assertions do not depend on the machine's locale.
pub fn lang() -> Lang {
    #[cfg(test)]
    {
        i18n::overridden().unwrap_or(Lang::En)
    }
    #[cfg(not(test))]
    {
        i18n::lang()
    }
}

/// The string `en` in the current language.
pub fn tr(en: &'static str) -> &'static str {
    lang().pick(en, ru)
}

/// A template in the current language with its `{name}` slots filled.
pub fn trf(en: &'static str, args: &[(&str, &str)]) -> String {
    i18n::fill(tr(en), args)
}

/// The plural form of `forms` for `n`, with `{n}` filled.
pub fn trn(forms: &'static str, n: u64) -> String {
    plural_form(forms, n).replace("{n}", &n.to_string())
}

/// The plural form of `forms` for `n` with its slots still open (to fill `{n}` with a grouped number).
pub fn plural_form(forms: &'static str, n: u64) -> &'static str {
    i18n::plural(lang(), n, tr(forms))
}

/// `trk!("Folder")`: a key in a `const` table (the literal itself, so it stays a constant), translated where it is
/// shown with [`tr`].
macro_rules! trk {
    ($en:literal) => {
        $en
    };
}
pub(crate) use trk;

pub use minice_glass::i18n::fill;

/// A formatted number with the language's decimal separator ("1.5" / "1,5").
pub fn decimal(formatted: String) -> String {
    i18n::decimal(lang(), formatted)
}

fn ru(en: &str) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| RU.iter().copied().collect()).get(en).copied()
}

/// English key → Russian.
const RU: &[(&str, &str)] = &[
    ("1 GB", "1 ГБ"),
    ("1 min", "1 мин"),
    ("1 min ago", "1 мин назад"),
    ("2 GB", "2 ГБ"),
    ("30 min", "30 мин"),
    ("30 min ago", "30 мин назад"),
    ("4 GB", "4 ГБ"),
    ("512 MB", "512 МБ"),
    ("5 min", "5 мин"),
    ("5 min ago", "5 мин назад"),
    ("Above normal", "Выше обычного"),
    ("All", "Все"),
    ("Always for this app", "Всегда"),
    ("Always shown", "Всегда видна"),
    ("another drop-in Monitor leaves alone: {files}", "чужой drop-in, Монитор его не трогает: {files}"),
    ("App", "Приложение"),
    ("Applied, and for every launch ({file}).", "Применено, и для каждого запуска ({file})."),
    ("Applied until the app closes.", "Применено до закрытия приложения."),
    ("Apply now", "Применить"),
    (
        "Apply now lasts until the app closes; Always also covers every later launch.",
        "«Применить» действует до закрытия приложения, «Всегда» — и для следующих запусков.",
    ),
    ("Apps", "Приложения"),
    ("App scope", "Область"),
    (
        "Apps that use {name} may stop working until it starts again.",
        "Приложения, которым нужна {name}, могут не работать, пока она снова не запустится.",
    ),
    (
        "A system service: its memory settings need administrator rights.",
        "Системная служба: для её настроек памяти нужны права администратора.",
    ),
    ("At login", "При входе"),
    ("Autostart", "Автозапуск"),
    ("Below normal", "Ниже обычного"),
    ("Blocked", "Заблокирована"),
    (
        "Board fans need its sensor driver (sensors-detect finds it).",
        "Вентиляторам платы нужен драйвер датчиков (его найдёт sensors-detect).",
    ),
    ("Cache", "Кэш"),
    ("Cancel", "Отмена"),
    ("Change (needs root): {command}", "Изменить (нужен root): {command}"),
    ("Close", "Закрыть"),
    ("Command line", "Команда"),
    ("Cooling", "Охлаждение"),
    ("Copy", "Копировать"),
    ("Copy unit name", "Копировать имя юнита"),
    ("Cores", "Ядра"),
    ("Could not create {file}: {error}", "Не удалось создать {file}: {error}"),
    ("Could not read its settings: {error}", "Не удалось прочитать настройки: {error}"),
    ("Could not remove {file}: {error}", "Не удалось удалить {file}: {error}"),
    ("Could not restart {name}: {error}", "Не удалось перезапустить {name}: {error}"),
    ("Could not start {name}: {error}", "Не удалось запустить {name}: {error}"),
    ("Could not stop {name}: {error}", "Не удалось остановить {name}: {error}"),
    ("Could not swap it out: {error}", "Не удалось выгрузить: {error}"),
    ("Could not turn off {name} at login: {error}", "Не удалось выключить запуск {name} при входе: {error}"),
    ("Could not turn on {name} at login: {error}", "Не удалось включить запуск {name} при входе: {error}"),
    ("Could not write {file}: {error}", "Не удалось записать {file}: {error}"),
    ("CPU", "ЦП"),
    ("CPU time", "Время ЦП"),
    ("{d} d {h} h", "{d} д {h} ч"),
    ("Desktop", "Рабочий стол"),
    ("Device priority (needs root): {command}", "Приоритет устройства (нужен root): {command}"),
    ("Disk", "Диск"),
    ("Disk read", "Чтение с диска"),
    ("Disk wait", "Ждёт диск"),
    ("Disk write", "Запись на диск"),
    ("Done", "Завершена"),
    ("Download", "Приём"),
    ("Ended (zombie)", "Завершён (зомби)"),
    ("End {name}?", "Завершить «{name}»?"),
    ("End task", "Завершить"),
    ("Environment: not readable (another user's process)", "Окружение: нет доступа (процесс другого пользователя)"),
    (
        "Environment ({n} variable)|Environment ({n} variables)",
        "Окружение ({n} переменная)|Окружение ({n} переменные)|Окружение ({n} переменных)",
    ),
    ("Executable", "Программа"),
    ("Failed", "Сбой"),
    ("Fan {n}", "Вентилятор {n}"),
    ("{file} was not written by Monitor: it is left as it is", "{file} записан не Монитором и оставлен как есть"),
    ("Force quit", "Убить"),
    ("Force quit {name}?", "Убить «{name}»?"),
    ("Force quit stops it at once. Unsaved work will be lost.", "«Убить» остановит его сразу. Несохранённые данные пропадут."),
    ("Free", "Свободно"),
    ("Frequency", "Частота"),
    ("GPU", "ГП"),
    ("GPU mem", "Память ГП"),
    ("GPU memory", "Память ГП"),
    ("Graphics", "Видеокарта"),
    ("{h} h {m} m", "{h} ч {m} мин"),
    ("High", "Высокий"),
    ("Higher needs administrator rights", "Выше — только с правами администратора"),
    ("History", "История"),
    (
        "It has no app scope of its own (it was not started as an app by the desktop).",
        "У него нет своей области (рабочий стол запустил его не как приложение).",
    ),
    (
        "It runs as another user: only an administrator can change its memory settings.",
        "Оно работает от другого пользователя: менять его память может только администратор.",
    ),
    (
        "It runs inside its terminal's scope: a setting would apply to the whole terminal. Start it as an app of its own to set it.",
        "Оно работает в области своего терминала: настройка затронула бы весь терминал. Запустите его как отдельное приложение.",
    ),
    ("Its processes are spread over several scopes.", "Его процессы разбросаны по нескольким областям."),
    (
        "It stops at once, without a chance to save. Unsaved work will be lost.",
        "Процесс остановится сразу, без сохранения. Несохранённые данные пропадут.",
    ),
    ("just now", "только что"),
    ("Keep in RAM (don't swap)", "Держать в ОЗУ (без подкачки)"),
    ("Limits", "Лимиты"),
    ("Liquid {t} °C", "Жидкость {t} °C"),
    ("Load", "Нагрузка"),
    ("Low", "Низкий"),
    ("Memory", "Память"),
    ("Memory & swap…", "Память и подкачка…"),
    ("{m} m", "{m} мин"),
    ("{m} m {s} s", "{m} мин {s} с"),
    ("Monitor", "Монитор"),
    ("Monitor, for every launch", "Монитор, для каждого запуска"),
    ("Monitor's setting removed.", "Настройка Монитора удалена."),
    ("Moved to swap.", "Выгружено в подкачку."),
    ("Name", "Имя"),
    ("{name} is still running", "«{name}» всё ещё работает"),
    ("{name} · Memory & swap", "{name} · Память и подкачка"),
    ("{name} stopped", "{name} не вращается"),
    ("Network", "Сеть"),
    ("{n} failed", "сбоев: {n}"),
    ("No fan sensors", "Нет датчиков вентиляторов"),
    ("{n} of {total} spinning", "Вращаются {n} из {total}"),
    (
        "None of its memory is moved to swap, so it never waits for it to come back.",
        "Его память не уходит в подкачку, и ему не приходится ждать её возвращения.",
    ),
    ("Normal", "Обычный"),
    ("No swap devices.", "Нет устройств подкачки."),
    ("Not a unit Monitor can set", "Монитор не может настроить этот юнит"),
    ("Not connected", "Не подключено"),
    ("nothing protected", "ничего не защищено"),
    ("Nothing (system defaults)", "Ничего (значения системы)"),
    ("Not readable", "Нет доступа"),
    ("now", "сейчас"),
    ("Now", "Сейчас"),
    ("Now {size} (set elsewhere).", "Сейчас {size} (задано в другом месте)."),
    ("{n} process|{n} processes", "{n} процесс|{n} процесса|{n} процессов"),
    (
        "{n} process · {total} in all|{n} processes · {total} in all",
        "{n} процесс · всего {total}|{n} процесса · всего {total}|{n} процессов · всего {total}",
    ),
    ("{n} RPM", "{n} об/мин"),
    ("{n} running", "работает: {n}"),
    ("{n} service|{n} services", "{n} служба|{n} службы|{n} служб"),
    ("{n} shown", "показано: {n}"),
    ("{n} W", "{n} Вт"),
    ("Off", "Выкл."),
    ("Open file location", "Показать в папке"),
    ("Open files", "Открытые файлы"),
    ("Overview", "Обзор"),
    (
        "Part of the desktop session, not an app: only apps started from the desktop get an app scope.",
        "Часть сеанса рабочего стола, а не приложение: своя область есть только у приложений, запущенных с рабочего стола.",
    ),
    ("Paused", "Пауза"),
    ("Priority", "Приоритет"),
    ("priority {n}", "приоритет {n}"),
    ("{private} private · {files} files · {shared} shared", "личная {private} · файлы {files} · общая {shared}"),
    ("Processes", "Процессы"),
    ("Processor", "Процессор"),
    ("Properties", "Свойства"),
    ("Protect memory", "Защитить память"),
    ("Pump", "Помпа"),
    ("Pump only", "Только помпа"),
    ("Pump stopped", "Помпа остановлена"),
    ("Radiator", "Радиатор"),
    ("{ram} in RAM · {swap} in swap", "{ram} в ОЗУ · {swap} в подкачке"),
    ("Read", "Чтение"),
    ("Reading…", "Чтение…"),
    ("Rename", "Переименовать"),
    ("Rename…", "Переименовать…"),
    (" (replaced since it started)", " (заменён после запуска)"),
    ("Reset", "Сбросить"),
    ("Restart", "Перезапустить"),
    ("Resume", "Продолжить"),
    ("Running", "Работает"),
    ("Search processes", "Поиск процессов"),
    ("Search services", "Поиск служб"),
    ("Services", "Службы"),
    ("Session", "Сеанс"),
    ("Set by", "Источник"),
    ("Shared", "Общая"),
    ("Shared memory", "Общая память"),
    ("Show as fan", "Показывать как вентилятор"),
    ("Show as pump", "Показывать как помпу"),
    ("Show empty headers", "Показывать пустые разъёмы"),
    ("Show process", "Показать процесс"),
    ("{size} protected", "защищено {size}"),
    ("Sleeping", "Ожидает"),
    ("{s} s", "{s} с"),
    ("Start", "Запустить"),
    ("Start at login", "Запускать при входе"),
    ("Started", "Запущен"),
    ("Starting", "Запускается"),
    ("Startup", "Запуск"),
    ("State", "Состояние"),
    ("Status", "Статус"),
    ("Stop", "Остановить"),
    ("Stop {name}?", "Остановить «{name}»?"),
    ("Stopped", "Остановлен"),
    ("Stopping", "Останавливается"),
    ("Suspend", "Приостановить"),
    ("Suspended", "Приостановлен"),
    ("Swap", "Подкачка"),
    ("Swap allowed", "Подкачка разрешена"),
    ("{swap} in swap", "{swap} в подкачке"),
    ("Swap not allowed", "Подкачка запрещена"),
    ("Swap out now", "Выгрузить сейчас"),
    ("{swap} swap", "подкачка {swap}"),
    ("systemctl could not run: {error}", "systemctl не запустился: {error}"),
    ("systemctl failed", "ошибка systemctl"),
    ("System swap", "Подкачка системы"),
    ("The app has ended", "Приложение завершилось"),
    ("The app has ended.", "Приложение завершилось."),
    (
        "The board's sensor driver is not loaded (sensors-detect finds it).",
        "Драйвер датчиков платы не загружен (его найдёт sensors-detect).",
    ),
    (
        "The liquid cooler's pump reads 0 RPM. The CPU will overheat without it: check the cooler.",
        "Помпа СЖО показывает 0 об/мин. Без неё процессор перегреется: проверьте охлаждение.",
    ),
    ("The sensor calls it “{label}”. An empty name goes back to that.", "Датчик называет его «{label}». Пустое имя вернёт это название."),
    ("The user manager has no unit directory in the home", "У менеджера пользователя нет папки юнитов в домашней папке"),
    ("The user service manager stopped answering ({error})", "Менеджер служб пользователя перестал отвечать ({error})"),
    ("The user service manager (systemd --user) is not reachable", "Менеджер служб пользователя (systemd --user) недоступен"),
    ("The user service manager (systemd --user) is not reachable.", "Менеджер служб пользователя (systemd --user) недоступен."),
    ("This run only", "Только этот запуск"),
    ("This window", "Это окно"),
    ("Threads", "Потоки"),
    ("{time} ago", "{time} назад"),
    ("Today", "Сегодня"),
    ("Top processes", "Самые активные"),
    ("Total", "Всего"),
    ("{unit}/s", "{unit}/с"),
    ("Unknown", "Неизвестно"),
    (
        "Unsaved work in its {n} process will be lost.|Unsaved work in its {n} processes will be lost.",
        "Несохранённые данные в его {n} процессе пропадут.|Несохранённые данные в его {n} процессах пропадут.|Несохранённые данные в его {n} процессах пропадут.",
    ),
    ("Unsaved work in it will be lost.", "Несохранённые данные в нём пропадут."),
    ("Upload", "Отдача"),
    ("Uptime", "Время работы"),
    ("Use as CPU fan", "Вентилятор ЦП"),
    ("Used", "Занято"),
    ("{used} of {total}", "{used} из {total}"),
    ("{used} of {total} GB", "{used} из {total} ГБ"),
    ("User", "Пользователь"),
    ("Very low", "Очень низкий"),
    ("VRAM", "Видеопамять"),
    ("Waiting for the disk", "Ждёт диск"),
    ("When memory runs short, other apps give up this much first.", "Когда памяти мало, другие приложения сначала отдадут столько."),
    ("When needed", "По запросу"),
    ("Write", "Запись"),
    ("Your user services (systemctl --user)", "Ваши службы (systemctl --user)"),
    ("Zombie", "Зомби"),
    ("{n} GHz", "{n} ГГц"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use minice_glass::i18n::audit;

    const FNS: &[&str] = &["tr", "trf", "trn", "trk!", "plural_form"];

    /// (file, literal) pairs that read as English but are not shown to people, or read the same in every language.
    const ALLOWED: &[(&str, &str)] = &[
        // names people know as they are: programs without a .desktop file, boards, GPU brands, network kinds
        ("src/data/apps.rs", "Plasma"),
        ("src/data/apps.rs", "PipeWire"),
        ("src/data/apps.rs", "PipeWire Pulse"),
        ("src/data/apps.rs", "WirePlumber"),
        ("src/data/apps.rs", "Xwayland"),
        ("src/data/apps.rs", "GNOME Shell"),
        ("src/data/apps.rs", "Claude Code"),
        ("src/data/fans.rs", "B850M Pro RS WiFi"),
        ("src/data/fans.rs", "B850M Pro RS"),
        ("src/data/gpu.rs", "AMD Radeon"),
        ("src/data/gpu.rs", "Intel Graphics"),
        ("src/data/gpu.rs", "Radeon"),
        ("src/data/gpu.rs", "GeForce"),
        ("src/data/gpu.rs", "Arc"),
        ("src/data/net.rs", "Ethernet"),
        ("src/data/net.rs", "Wi-Fi"),
        // what the kernel and files write, matched while reading: cpuinfo, hwmon, meminfo, status, .desktop keys
        ("src/data/cpu.rs", "Intel "),
        ("src/data/cpu.rs", "Processor"),
        ("src/data/cpu.rs", "model name"),
        ("src/data/cpu.rs", "Tctl"),
        ("src/data/cpu.rs", "Tdie"),
        ("src/data/cpu.rs", "Package id 0"),
        ("src/data/desktop.rs", "[Desktop Entry]"),
        ("src/data/desktop.rs", "Name"),
        ("src/data/desktop.rs", "Icon"),
        ("src/data/desktop.rs", "Exec"),
        ("src/data/desktop.rs", "TryExec"),
        ("src/data/desktop.rs", "StartupWMClass"),
        ("src/data/desktop.rs", "Categories"),
        ("src/data/desktop.rs", "TerminalEmulator"),
        ("src/data/desktop.rs", "Hidden"),
        ("src/data/desktop.rs", "Type"),
        ("src/data/desktop.rs", "Application"),
        ("src/data/desktop.rs", "Adwaita"),
        ("src/data/details.rs", "RssAnon"),
        ("src/data/details.rs", "RssFile"),
        ("src/data/details.rs", "RssShmem"),
        ("src/data/details.rs", "VmSwap"),
        ("src/data/details.rs", "Uid:"),
        ("src/data/mem.rs", "MemTotal"),
        ("src/data/mem.rs", "MemFree"),
        ("src/data/mem.rs", "Buffers"),
        ("src/data/mem.rs", "Cached"),
        ("src/data/mem.rs", "SwapTotal"),
        ("src/data/mem.rs", "SwapFree"),
        ("src/data/procs.rs", "VmSwap"),
        ("src/data/procs.rs", "KiB"),
        ("src/data/procs.rs", "MiB"),
        ("src/data/procs.rs", "GiB"),
        // process names that freeze the desktop when suspended
        ("src/data/kill.rs", "Xwayland"),
        ("src/data/kill.rs", "Xorg"),
        ("src/data/kill.rs", "Hyprland"),
        // D-Bus method and property names (notifications, FileManager1, systemd, Monitor's own Show)
        ("src/data/notify.rs", "Notify"),
        ("src/data/reveal.rs", "ShowItems"),
        ("src/data/services.rs", "Ping"),
        ("src/data/services.rs", "Get"),
        ("src/data/services.rs", "ListUnits"),
        ("src/data/services.rs", "ListUnitFiles"),
        ("src/data/services.rs", "MainPID"),
        ("src/data/services.rs", "MemoryCurrent"),
        ("src/data/services.rs", "StartUnit"),
        ("src/data/services.rs", "StopUnit"),
        ("src/data/services.rs", "RestartUnit"),
        ("src/data/services.rs", "EnableUnitFiles"),
        ("src/data/services.rs", "Reload"),
        ("src/data/services.rs", "DisableUnitFiles"),
        ("src/single.rs", "Show"),
        // systemd: unit properties, drop-in sections, the drop-in file's own text (read by people in a text editor and
        // by Monitor, which finds its files by the header), and root commands shown as they are typed
        ("src/data/swapctl.rs", "MemorySwapMax"),
        ("src/data/swapctl.rs", "MemoryLow"),
        ("src/data/swapctl.rs", "DropInPaths"),
        ("src/data/swapctl.rs", "ActiveState"),
        ("src/data/swapctl.rs", "UnitPath"),
        ("src/data/swapctl.rs", "Service"),
        ("src/data/swapctl.rs", "Scope"),
        ("src/data/swapctl.rs", "# Written by Minice Monitor (Memory & swap)."),
        (
            "src/data/swapctl.rs",
            "{HEADER}\n# {name}: every launch of {}. Monitor edits or removes only files that start with the line above.\n[{section}]\n",
        ),
        ("src/data/swapctl.rs", "sudo sysctl vm.swappiness=N"),
        // the --bench line on stdout, KWin's script
        ("src/main.rs", "tick {:>3}: {:>5.1} ms, self cpu {:>5.2} % of a core, {} processes in {} apps"),
        (
            "src/ui/activate.rs",
            "for (const w of workspace.windowList()) {{ if (w.pid === {pid} && w.normalWindow) {{ w.minimized = false; workspace.activeWindow = w; }} }}\n",
        ),
        // "Normal (nice 0)": nice is the Linux word, the same in Russian
        ("src/ui/dialog.rs", "{} (nice {})"),
        // the key name, as KDE shows it in Russian too
        ("src/ui/menu.rs", "Del"),
    ];

    /// Files whose literals are not UI: this table.
    const SKIPPED_FILES: &[&str] = &["src/lang.rs"];

    fn check() -> audit::Check<'static> {
        let sources = audit::rust_sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
        audit::Check { sources, fns: FNS, table: RU, allowed: ALLOWED, skipped: SKIPPED_FILES }
    }

    #[test]
    fn every_key_has_a_russian_entry() {
        let missing = check().missing_keys();
        assert!(missing.is_empty(), "keys without a Russian entry:\n{}", missing.join("\n"));
    }

    #[test]
    fn every_entry_is_used_and_once() {
        let unused = check().unused_entries();
        assert!(unused.is_empty(), "{}", unused.join("\n"));
    }

    #[test]
    fn entries_keep_their_slots_and_plural_forms() {
        let bad = check().bad_entries();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn no_english_literal_is_left_outside_the_table() {
        let left = check().stray_literals();
        assert!(left.is_empty(), "{} English literals outside tr()/trf()/trn()/trk!():\n{}", left.len(), left.join("\n"));
    }

    #[test]
    fn russian_is_spoken_when_scoped() {
        if let Some((en, ru_text)) = RU.iter().find(|(en, _)| !en.contains(['|', '{'])) {
            assert_eq!(i18n::scoped(Lang::Ru, || tr(en)), *ru_text);
            assert_eq!(tr(en), *en, "tests speak English by default");
        }
    }
}
